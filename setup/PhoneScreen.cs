using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.ApplicationModel.DataTransfer;
using Windows.Foundation;
using Windows.System;

namespace Vertolis.Setup;

/// <summary>
/// The phone in the page: the engine draws Android in a surface that this window shows as a part of
/// itself, so that the phone moves, resizes and animates with it. The mouse, the keys and the dropped
/// files go on to the background program and to the engine, as they would from a window of their own.
/// </summary>
internal sealed partial class PhoneScreen
{
    /// <summary>The surface shows Android in a square of this side, whatever the size of its pictures.</summary>
    private const double SurfaceSide = 1000;
    private const nuint SubclassId = 1;
    private const uint KeyDown = 0x0100;
    private const uint KeyUp = 0x0101;
    private const uint SystemKeyDown = 0x0104;
    private const uint SystemKeyUp = 0x0105;
    private const uint SetFocus = 0x0007;
    private const uint Activate = 0x0006;
    private const uint InputLanguageChanged = 0x0051;
    private const uint CopyData = 0x004A;
    private const uint App = 0x8000;
    // Understood by the background program, see its desktop.
    private const uint KeyboardChanged = App + 5;
    private const uint Character = App + 6;
    private const uint HomePointer = App + 8;
    private const uint HomeWheel = App + 9;
    private const nuint FilesDropped = 1;
    private const string BackgroundWindowClass = "VertolisDesktop";
    // As Windows counts them with the mouse.
    private const int LeftButton = 0x1;
    private const int RightButton = 0x2;
    private const int ShiftKey = 0x4;
    private const int ControlKey = 0x8;
    private const int MiddleButton = 0x10;
    private const int FirstExtraButton = 0x20;
    private const int SecondExtraButton = 0x40;
    /// <summary>ISwapChainPanelNative2, whose fifth function takes the handle of a composition surface.</summary>
    private static readonly Guid PanelWithHandle = new("88fd8248-10da-4810-bb4c-010dd27faea9");
    private const int SetSwapChainHandleSlot = 4;
    /// <summary>The phone fades out quickly before it changes, and back in more slowly once it has.</summary>
    private static readonly Duration FadeOut = new(TimeSpan.FromMilliseconds(150));
    private static readonly Duration FadeIn = new(TimeSpan.FromMilliseconds(250));
    /// <summary>Posted by the background program with the window of the engine, none to hide the phone, and a new surface if any.</summary>
    private static readonly uint PhoneMessage = RegisterWindowMessage("Vertolis.Phone");

    private readonly ContentControl phone;
    /// <summary>The black of a screen turned off, over Android, which fades in and out. Its corners are the ones of the screen.</summary>
    private readonly Border veil;
    /// <summary>Android, without the top and bottom corners of the screen.</summary>
    private readonly SwapChainPanel across;
    /// <summary>Android, without the left and right corners of the screen.</summary>
    private readonly SwapChainPanel down;
    private readonly ScaleTransform acrossScale = new();
    private readonly ScaleTransform downScale = new();
    /// <summary>The window of the engine, which takes the keys, while the phone shows.</summary>
    private nint engine;
    /// <summary>Owned by this program.</summary>
    private nint surfaceHandle;
    private bool isShown;
    private Storyboard? fade;
    /// <summary>Ends with the fade under way, or when another one replaces it.</summary>
    private TaskCompletionSource? faded;
    /// <summary>Ends when the phone starts to show again.</summary>
    private TaskCompletionSource showing = new();

    private PhoneScreen(ContentControl phone, Border veil, SwapChainPanel across, SwapChainPanel down)
    {
        this.phone = phone;
        this.veil = veil;
        this.across = across;
        this.down = down;
        across.RenderTransform = acrossScale;
        down.RenderTransform = downScale;
        phone.SizeChanged += (_, _) => Fit();
        veil.RegisterPropertyChangedCallback(Border.CornerRadiusProperty, (_, _) => Fit());
        phone.PointerPressed += OnPointer;
        phone.PointerMoved += OnPointer;
        phone.PointerReleased += OnPointer;
        phone.PointerCaptureLost += OnPointer;
        phone.PointerExited += (_, args) =>
        {
            if (phone.PointerCaptures is not { Count: > 0 })
            {
                Post(HomePointer, 0, 0);
            }
        };
        phone.PointerWheelChanged += OnWheel;
        phone.PreviewKeyDown += (_, args) => OnKey(args, isDown: true);
        phone.PreviewKeyUp += (_, args) => OnKey(args, isDown: false);
        phone.CharacterReceived += OnCharacter;
        phone.GotFocus += (_, _) => FollowKeyboard();
        // The keys still down when the phone loses the keys would stay down in Android.
        phone.LostFocus += (_, _) => PostToEngine(Activate, 0, 0);
        phone.DragOver += (_, args) =>
        {
            if (args.DataView.Contains(StandardDataFormats.StorageItems))
            {
                args.AcceptedOperation = DataPackageOperation.Copy;
            }
        };
        phone.Drop += OnDrop;
    }

    /// <summary>Shows the phone that the background program sends to the window.</summary>
    public static unsafe PhoneScreen Follow(nint window, ContentControl phone, Border veil, SwapChainPanel across, SwapChainPanel down)
    {
        var screen = new PhoneScreen(phone, veil, across, down);
        // The main window lives as long as the program, and the phone too.
        SetWindowSubclass(window, &Procedure, SubclassId, GCHandle.ToIntPtr(GCHandle.Alloc(screen)));
        return screen;
    }

    /// <summary>Fades the phone out before its place changes. The background program shows it again.</summary>
    public Task HideAsync() => FadeAsync(false);

    /// <summary>Until the phone starts to show again.</summary>
    public Task ShowingAsync() => isShown ? Task.CompletedTask : showing.Task;

    private Task FadeAsync(bool shown)
    {
        if (shown == isShown)
        {
            return faded?.Task ?? Task.CompletedTask;
        }
        isShown = shown;
        if (shown)
        {
            showing.TrySetResult();
        }
        else if (showing.Task.IsCompleted)
        {
            showing = new TaskCompletionSource();
        }
        // From where the previous fade has got to.
        var opacity = veil.Opacity;
        fade?.Stop();
        faded?.TrySetResult();
        veil.Opacity = opacity;
        phone.Visibility = Visibility.Visible;
        var animation = new DoubleAnimation
        {
            To = shown ? 0 : 1,
            Duration = shown ? FadeIn : FadeOut,
            EasingFunction = new CubicEase { EasingMode = shown ? EasingMode.EaseOut : EasingMode.EaseIn },
        };
        Storyboard.SetTarget(animation, veil);
        Storyboard.SetTargetProperty(animation, "Opacity");
        var story = new Storyboard();
        story.Children.Add(animation);
        var done = new TaskCompletionSource();
        story.Completed += (_, _) =>
        {
            if (!isShown)
            {
                phone.Visibility = Visibility.Collapsed;
            }
            done.TrySetResult();
        };
        (fade, faded) = (story, done);
        story.Begin();
        return done.Task;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static unsafe nint Procedure(nint window, uint message, nint wParam, nint lParam, nuint id, nint data)
    {
        var screen = (PhoneScreen)GCHandle.FromIntPtr(data).Target!;
        if (message == PhoneMessage)
        {
            screen.Show(wParam, lParam);
            return 0;
        }
        if (message == InputLanguageChanged)
        {
            screen.Post(KeyboardChanged, 0, lParam);
        }
        return DefSubclassProc(window, message, wParam, lParam);
    }

    private unsafe void Show(nint engine, nint newSurface)
    {
        if (newSurface != 0)
        {
            foreach (var surface in (ReadOnlySpan<SwapChainPanel>)[across, down])
            {
                nint unknown = ((WinRT.IWinRTObject)surface).NativeObject.ThisPtr;
                if (Marshal.QueryInterface(unknown, in PanelWithHandle, out var panel) == 0)
                {
                    var setHandle = (delegate* unmanaged[Stdcall]<nint, nint, int>)(*(nint**)panel)[SetSwapChainHandleSlot];
                    setHandle(panel, newSurface);
                    Marshal.Release(panel);
                }
            }
            if (surfaceHandle != 0)
            {
                CloseHandle(surfaceHandle);
            }
            surfaceHandle = newSurface;
        }
        this.engine = engine;
        _ = FadeAsync(engine != 0);
    }

    /// <summary>
    /// Scales Android to the screen, twice, each time without some of the corners that the rounded corners of
    /// the screen leave out. However these corners are cut, Windows shows Android in them through the backdrop
    /// of the window, where the device under the screen is transparent. The device shows there instead.
    /// </summary>
    private void Fit()
    {
        var (width, height) = (phone.ActualWidth, phone.ActualHeight);
        if (width == 0 || height == 0)
        {
            return;
        }
        // The largest square in a corner that its rounding leaves out.
        var corner = veil.CornerRadius.TopLeft * (1 - Math.Sqrt(0.5));
        var (left, top) = (corner * SurfaceSide / width, corner * SurfaceSide / height);
        foreach (var scale in (ReadOnlySpan<ScaleTransform>)[acrossScale, downScale])
        {
            (scale.ScaleX, scale.ScaleY) = (width / SurfaceSide, height / SurfaceSide);
        }
        across.Clip = new RectangleGeometry { Rect = new Rect(0, top, SurfaceSide, SurfaceSide - 2 * top) };
        down.Clip = new RectangleGeometry { Rect = new Rect(left, 0, SurfaceSide - 2 * left, SurfaceSide) };
        // Square corners need Android once.
        down.Visibility = corner > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>In pixels of the screen of the phone.</summary>
    private (short X, short Y) Place(PointerRoutedEventArgs args)
    {
        var position = args.GetCurrentPoint(phone).Position;
        var pixels = phone.XamlRoot?.RasterizationScale ?? 1;
        return ((short)Math.Floor(position.X * pixels), (short)Math.Floor(position.Y * pixels));
    }

    private static int Keys(PointerRoutedEventArgs args)
    {
        var properties = args.GetCurrentPoint(null).Properties;
        var keys = (properties.IsLeftButtonPressed ? LeftButton : 0)
            | (properties.IsRightButtonPressed ? RightButton : 0)
            | (properties.IsMiddleButtonPressed ? MiddleButton : 0)
            | (properties.IsXButton1Pressed ? FirstExtraButton : 0)
            | (properties.IsXButton2Pressed ? SecondExtraButton : 0);
        if (args.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift))
        {
            keys |= ShiftKey;
        }
        if (args.KeyModifiers.HasFlag(VirtualKeyModifiers.Control))
        {
            keys |= ControlKey;
        }
        return keys;
    }

    private void OnPointer(object sender, PointerRoutedEventArgs args)
    {
        var keys = Keys(args);
        if (keys != 0 && phone.FocusState == FocusState.Unfocused)
        {
            phone.Focus(FocusState.Pointer);
        }
        // Keeps the mouse during a drag that leaves the phone.
        if (keys != 0)
        {
            phone.CapturePointer(args.Pointer);
        }
        else
        {
            phone.ReleasePointerCapture(args.Pointer);
        }
        var (x, y) = Place(args);
        Post(HomePointer, keys, Pack(x, y, 1, 0));
        args.Handled = true;
    }

    private void OnWheel(object sender, PointerRoutedEventArgs args)
    {
        var point = args.GetCurrentPoint(phone).Properties;
        var delta = (short)point.MouseWheelDelta;
        var (x, y) = Place(args);
        var (horizontal, vertical) = point.IsHorizontalMouseWheel ? (delta, (short)0) : ((short)0, delta);
        Post(HomeWheel, Keys(args), Pack(x, y, horizontal, vertical));
        args.Handled = true;
    }

    private static nint Pack(short first, short second, short third, short fourth) =>
        (nint)((ulong)(ushort)first | (ulong)(ushort)second << 16 | (ulong)(ushort)third << 32 | (ulong)(ushort)fourth << 48);

    /// <summary>Passes the key on to the engine as Windows would have, from what is known of it.</summary>
    private void OnKey(KeyRoutedEventArgs args, bool isDown)
    {
        var status = args.KeyStatus;
        // Windows closes the main window.
        if (status.IsMenuKeyDown && args.Key == VirtualKey.F4)
        {
            return;
        }
        var lParam = (nint)((status.RepeatCount & 0xFFFF)
            | (status.ScanCode & 0xFF) << 16
            | (status.IsExtendedKey ? 1u << 24 : 0)
            | (status.IsMenuKeyDown ? 1u << 29 : 0)
            | (status.WasKeyDown ? 1u << 30 : 0)
            | (isDown ? 0 : 1u << 31));
        var isSystem = status.IsMenuKeyDown || args.Key == VirtualKey.Menu || args.Key == VirtualKey.F10;
        var message = (isDown, isSystem) switch
        {
            (true, false) => KeyDown,
            (true, true) => SystemKeyDown,
            (false, false) => KeyUp,
            (false, true) => SystemKeyUp,
        };
        PostToEngine(message, (nint)args.Key, lParam);
        args.Handled = true;
    }

    /// <summary>Only what no key typed, such as an emoji, goes on as a character.</summary>
    private void OnCharacter(UIElement sender, CharacterReceivedRoutedEventArgs args)
    {
        if (args.KeyStatus.ScanCode == 0)
        {
            Post(Character, 0, args.Character);
        }
        args.Handled = true;
    }

    /// <summary>Android follows the keyboard layout, and the locks, of the window that takes the keys.</summary>
    private void FollowKeyboard()
    {
        Post(KeyboardChanged, 0, GetKeyboardLayout(0));
        PostToEngine(SetFocus, 0, 0);
    }

    private async void OnDrop(object sender, DragEventArgs args)
    {
        if (!args.DataView.Contains(StandardDataFormats.StorageItems))
        {
            return;
        }
        var items = await args.DataView.GetStorageItemsAsync();
        var names = string.Join('\n', items.Select(item => item.Path).Where(path => path.Length > 0));
        if (names.Length > 0)
        {
            GiveFiles(names);
        }
    }

    /// <summary>The background program installs the apps, and gives Android the other files.</summary>
    private static unsafe void GiveFiles(string names)
    {
        var background = FindWindow(BackgroundWindowClass, null);
        if (background == 0)
        {
            return;
        }
        fixed (char* text = names)
        {
            var data = new CopyDataStruct { Kind = FilesDropped, Length = (uint)(names.Length * sizeof(char)), Data = (nint)text };
            SendMessage(background, CopyData, 0, (nint)(&data));
        }
    }

    /// <summary>To the background program, for the phone, which is its first display.</summary>
    private void Post(uint message, int keys, nint lParam)
    {
        if (engine == 0 && message is HomePointer or HomeWheel)
        {
            return;
        }
        var background = FindWindow(BackgroundWindowClass, null);
        if (background != 0)
        {
            PostMessage(background, message, (nint)(keys << 16), lParam);
        }
    }

    private void PostToEngine(uint message, nint wParam, nint lParam)
    {
        if (engine != 0)
        {
            PostMessage(engine, message, wParam, lParam);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CopyDataStruct
    {
        public nuint Kind;
        public uint Length;
        public nint Data;
    }

    [LibraryImport("comctl32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static unsafe partial bool SetWindowSubclass(
        nint window, delegate* unmanaged[Stdcall]<nint, uint, nint, nint, nuint, nint, nint> procedure, nuint id, nint data);

    [LibraryImport("comctl32.dll")]
    private static partial nint DefSubclassProc(nint window, uint message, nint wParam, nint lParam);

    [LibraryImport("user32.dll", EntryPoint = "RegisterWindowMessageW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial uint RegisterWindowMessage(string name);

    [LibraryImport("user32.dll", EntryPoint = "FindWindowW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial nint FindWindow(string className, string? title);

    [LibraryImport("user32.dll", EntryPoint = "PostMessageW")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool PostMessage(nint window, uint message, nint wParam, nint lParam);

    [LibraryImport("user32.dll", EntryPoint = "SendMessageW")]
    private static partial nint SendMessage(nint window, uint message, nint wParam, nint lParam);

    [LibraryImport("user32.dll")]
    private static partial nint GetKeyboardLayout(uint thread);

    [LibraryImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool CloseHandle(nint handle);
}
