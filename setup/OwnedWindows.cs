using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;

namespace Vertolis.Setup;

/// <summary>
/// Keeps the window that the background program lays over the main window, the phone, at its place
/// while the main window moves: it moves in the same instant, where Windows would move it a moment later.
/// While Windows animates the main window, as it maximizes, restores or minimizes it, the phone is a
/// live picture of itself drawn by Windows inside the main window, which then moves with it: the window
/// of the phone itself would only jump to its new place.
/// </summary>
internal sealed unsafe partial class OwnedWindows
{
    private const uint WindowPositionChanged = 0x0047;
    private const uint SystemCommand = 0x0112;
    private const nint Minimize = 0xF020;
    private const nint Maximize = 0xF030;
    private const nint Restore = 0xF120;
    private const nint CommandMask = 0xFFF0;
    private const uint PreviousWindow = 3;
    private const uint OwnerWindow = 4;
    private const int OwnerSlot = -8;
    /// <summary>SWP_NOSIZE, SWP_NOZORDER and SWP_NOACTIVATE.</summary>
    private const uint MoveOnly = 0x0001 | 0x0004 | 0x0010;
    private const nuint SubclassId = 1;
    private const int SimpleRegion = 2;
    private const int ComplexRegion = 3;
    /// <summary>SPI_GETANIMATION, whether Windows animates the windows as they maximize, restore or minimize.</summary>
    private const uint GetAnimation = 0x0048;
    /// <summary>Far from every screen, where Windows still draws it.</summary>
    private const int Away = -32000;
    /// <summary>Longer than the animations of Windows, counted from the last move of the main window.</summary>
    private static readonly TimeSpan AnimationLength = TimeSpan.FromMilliseconds(350);
    private const uint ThumbnailDestination = 0x1;
    private const uint ThumbnailSource = 0x2;
    private const uint ThumbnailOpacity = 0x4;
    private const uint ThumbnailVisible = 0x8;
    private const uint ThumbnailClientAreaOnly = 0x10;
    /// <summary>Read by the background program, which leaves the phone alone while it is set.</summary>
    private const string LentProperty = "Vertolis.PhoneLent";
    /// <summary>Sent by the background program once the phone, or a still picture of it, covers its place again.</summary>
    private static readonly uint TakenBack = RegisterWindowMessage("Vertolis.PhoneTakenBack");

    private readonly nint owner;
    private readonly Func<Rectangle?> place;
    private readonly Action placeAgain;
    private readonly DispatcherQueueTimer animationEnd;
    /// <summary>The window lent out, the phone or a still picture of it, remembered while it is away.</summary>
    private nint phone;
    /// <summary>
    /// The picture, in as many parts as the shape of the window, which Windows ignores in such pictures:
    /// the corners that it cuts would otherwise show.
    /// </summary>
    private readonly List<(nint Thumbnail, Bounds Source)> picture = [];
    /// <summary>The window that the picture shows, and the size of its inside then.</summary>
    private nint pictured;
    private (int Width, int Height) picturedSize;
    private bool isLent;

    private OwnedWindows(nint owner, Func<Rectangle?> place, Action placeAgain)
    {
        this.owner = owner;
        this.place = place;
        this.placeAgain = placeAgain;
        animationEnd = DispatcherQueue.GetForCurrentThread().CreateTimer();
        animationEnd.Interval = AnimationLength;
        animationEnd.IsRepeating = false;
        animationEnd.Tick += (_, _) => GiveBack();
    }

    /// <param name="place">Where the phone goes, from the corner of the inside of the window, in pixels.</param>
    /// <param name="placeAgain">Tells the background program the place of the phone again.</param>
    public static OwnedWindows Follow(nint owner, Func<Rectangle?> place, Action placeAgain)
    {
        var follower = new OwnedWindows(owner, place, placeAgain);
        // The main window lives as long as the program, and what follows it too.
        SetWindowSubclass(owner, &Procedure, SubclassId, GCHandle.ToIntPtr(GCHandle.Alloc(follower)));
        return follower;
    }

    /// <summary>The page laid the phone out anew.</summary>
    public void PlaceChanged()
    {
        if (picture.Count > 0)
        {
            ShowPicture();
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static nint Procedure(nint window, uint message, nint wParam, nint lParam, nuint id, nint data)
    {
        var follower = (OwnedWindows)GCHandle.FromIntPtr(data).Target!;
        if (message == SystemCommand && (wParam & CommandMask) is Minimize or Maximize or Restore)
        {
            follower.Lend();
        }
        else if (message == WindowPositionChanged)
        {
            follower.Moved();
        }
        else if (message == TakenBack)
        {
            follower.HidePicture();
        }
        return DefSubclassProc(window, message, wParam, lParam);
    }

    private void Moved()
    {
        if (!isLent)
        {
            Move();
            return;
        }
        animationEnd.Stop();
        animationEnd.Start();
    }

    /// <summary>The windows of this program are left alone.</summary>
    private void Move()
    {
        if (place() is not { } at)
        {
            return;
        }
        var corner = default(Point);
        ClientToScreen(owner, ref corner);
        var (x, y) = (corner.X + at.X, corner.Y + at.Y);
        foreach (var window in ForeignOwnedWindows())
        {
            if (GetWindowRect(window, out var bounds) && (bounds.Left != x || bounds.Top != y))
            {
                SetWindowPos(window, 0, x, y, 0, 0, MoveOnly);
            }
        }
    }

    /// <summary>The windows that a window owns are right above it.</summary>
    private IEnumerable<nint> ForeignOwnedWindows()
    {
        for (var above = GetWindow(owner, PreviousWindow); above != 0 && GetWindow(above, OwnerWindow) == owner; above = GetWindow(above, PreviousWindow))
        {
            GetWindowThreadProcessId(above, out var process);
            if (process != Environment.ProcessId && IsWindowVisible(above))
            {
                yield return above;
            }
        }
    }

    /// <summary>
    /// The phone leaves the screen, still drawn by Windows, and its picture takes its place in the main
    /// window, out of the hands of the owner, which would hide it as it minimizes.
    /// </summary>
    private void Lend()
    {
        var animation = new Animation { Size = (uint)sizeof(Animation) };
        if (!SystemParametersInfo(GetAnimation, animation.Size, ref animation, 0) || animation.IsOn == 0 || place() is null)
        {
            return;
        }
        // Away, it is still lent: the window was minimized before Windows gave it back.
        phone = ForeignOwnedWindows().FirstOrDefault(IsAway(phone) ? phone : 0);
        if (phone == 0)
        {
            return;
        }
        // The background program may lay a still picture of the phone over its place, in a window of its own.
        if (pictured != phone)
        {
            ForgetPicture();
        }
        if (picture.Count == 0 && !TakePicture())
        {
            return;
        }
        if (!isLent)
        {
            SetProp(owner, LentProperty, 1);
            isLent = true;
        }
        ShowPicture();
        SetWindowLongPtr(phone, OwnerSlot, 0);
        SetWindowPos(phone, 0, Away, Away, 0, 0, MoveOnly);
        animationEnd.Stop();
        animationEnd.Start();
    }

    private static bool IsAway(nint window) =>
        window != 0 && IsWindowVisible(window) && GetWindow(window, OwnerWindow) == 0
            && GetWindowRect(window, out var bounds) && bounds.Left == Away;

    /// <summary>One part for each rectangle of the shape of the phone, or the whole window.</summary>
    private bool TakePicture()
    {
        if (!GetClientRect(phone, out var inside) || inside.Right == 0 || inside.Bottom == 0)
        {
            return false;
        }
        foreach (var source in Shape(phone) ?? [inside])
        {
            if (DwmRegisterThumbnail(owner, phone, out var thumbnail) != 0)
            {
                ForgetPicture();
                return false;
            }
            picture.Add((thumbnail, source));
        }
        pictured = phone;
        picturedSize = (inside.Right, inside.Bottom);
        return true;
    }

    /// <summary>The rectangles of the shape given to the window, if any.</summary>
    private static Bounds[]? Shape(nint window)
    {
        var shape = CreateRectRgn(0, 0, 0, 0);
        try
        {
            if (GetWindowRgn(window, shape) is not (SimpleRegion or ComplexRegion))
            {
                return null;
            }
            var length = GetRegionData(shape, 0, null);
            var data = new byte[length];
            fixed (byte* start = data)
            {
                if (GetRegionData(shape, length, start) != length)
                {
                    return null;
                }
                var header = (RegionHeader*)start;
                return new ReadOnlySpan<Bounds>(start + header->Size, (int)header->Count).ToArray();
            }
        }
        finally
        {
            DeleteObject(shape);
        }
    }

    /// <summary>Each part stretched as the whole, their edges rounded alike so that they meet.</summary>
    private void ShowPicture()
    {
        if (place() is not { } at)
        {
            return;
        }
        var (width, height) = picturedSize;
        int Across(int x) => at.X + (int)Math.Round((double)x * at.Width / width);
        int Down(int y) => at.Y + (int)Math.Round((double)y * at.Height / height);
        foreach (var (thumbnail, source) in picture)
        {
            var properties = new ThumbnailProperties
            {
                Flags = ThumbnailDestination | ThumbnailSource | ThumbnailOpacity | ThumbnailVisible | ThumbnailClientAreaOnly,
                Destination = new Bounds { Left = Across(source.Left), Top = Down(source.Top), Right = Across(source.Right), Bottom = Down(source.Bottom) },
                Source = source,
                Opacity = byte.MaxValue,
                IsVisible = 1,
                IsClientAreaOnly = 1,
            };
            DwmUpdateThumbnailProperties(thumbnail, ref properties);
        }
    }

    /// <summary>
    /// The background program lays the phone over its place again, unless the window is minimized. The
    /// picture stays under it until then.
    /// </summary>
    private void GiveBack()
    {
        if (!isLent)
        {
            return;
        }
        RemoveProp(owner, LentProperty);
        isLent = false;
        placeAgain();
    }

    /// <summary>Once the phone is over its place again, unless the page lent it out again since.</summary>
    private void HidePicture()
    {
        if (!isLent)
        {
            ForgetPicture();
        }
    }

    private void ForgetPicture()
    {
        foreach (var (thumbnail, _) in picture)
        {
            DwmUnregisterThumbnail(thumbnail);
        }
        picture.Clear();
        pictured = 0;
    }

    /// <summary>In pixels.</summary>
    public readonly record struct Rectangle(int X, int Y, int Width, int Height);

    [StructLayout(LayoutKind.Sequential)]
    private struct Point
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Bounds
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    /// <summary>RGNDATAHEADER, followed by the rectangles.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct RegionHeader
    {
        public uint Size;
        public uint Kind;
        public uint Count;
        public uint Length;
        public Bounds Bounds;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Animation
    {
        public uint Size;
        public int IsOn;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ThumbnailProperties
    {
        public uint Flags;
        public Bounds Destination;
        public Bounds Source;
        public byte Opacity;
        public int IsVisible;
        public int IsClientAreaOnly;
    }

    [LibraryImport("comctl32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowSubclass(
        nint window, delegate* unmanaged[Stdcall]<nint, uint, nint, nint, nuint, nint, nint> procedure, nuint id, nint data);

    [LibraryImport("comctl32.dll")]
    private static partial nint DefSubclassProc(nint window, uint message, nint wParam, nint lParam);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool ClientToScreen(nint window, ref Point point);

    [LibraryImport("user32.dll")]
    private static partial nint GetWindow(nint window, uint relation);

    [LibraryImport("user32.dll")]
    private static partial uint GetWindowThreadProcessId(nint window, out int process);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool IsWindowVisible(nint window);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetWindowRect(nint window, out Bounds bounds);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowPos(nint window, nint after, int x, int y, int width, int height, uint flags);

    [LibraryImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
    private static partial nint SetWindowLongPtr(nint window, int slot, nint value);

    [LibraryImport("user32.dll", EntryPoint = "SystemParametersInfoW")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SystemParametersInfo(uint action, uint parameter, ref Animation value, uint change);

    [LibraryImport("user32.dll", EntryPoint = "SetPropW", StringMarshalling = StringMarshalling.Utf16)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetProp(nint window, string name, nint value);

    [LibraryImport("user32.dll", EntryPoint = "RemovePropW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial nint RemoveProp(nint window, string name);

    [LibraryImport("user32.dll", EntryPoint = "RegisterWindowMessageW", StringMarshalling = StringMarshalling.Utf16)]
    private static partial uint RegisterWindowMessage(string name);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetClientRect(nint window, out Bounds bounds);

    [LibraryImport("user32.dll")]
    private static partial int GetWindowRgn(nint window, nint region);

    [LibraryImport("gdi32.dll")]
    private static partial nint CreateRectRgn(int left, int top, int right, int bottom);

    [LibraryImport("gdi32.dll")]
    private static partial uint GetRegionData(nint region, uint length, byte* data);

    [LibraryImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool DeleteObject(nint handle);

    [LibraryImport("dwmapi.dll")]
    private static partial int DwmRegisterThumbnail(nint destination, nint source, out nint thumbnail);

    [LibraryImport("dwmapi.dll")]
    private static partial int DwmUnregisterThumbnail(nint thumbnail);

    [LibraryImport("dwmapi.dll")]
    private static partial int DwmUpdateThumbnailProperties(nint thumbnail, ref ThumbnailProperties properties);
}
