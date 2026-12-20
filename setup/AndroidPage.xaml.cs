using System.Globalization;
using System.Numerics;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Streams;
using Windows.UI;
using Microsoft.UI.Xaml.Media.Animation;

namespace Vertolis.Setup;

/// <summary>The whole phone: how it looks, its screen, and the button that opens it.</summary>
internal sealed partial class AndroidPage : Page
{
    /// <summary>Room around the phone, for its shadow and the edges of the page.</summary>
    private const double PreviewMargin = 24;
    private const double SmallestHeight = 360;
    private const double SmallSide = 280;
    private const double MinimumBezel = 5;
    private const double RimThickness = 1.5;
    private const double BezelCameraSize = 7;
    /// <summary>How far the keys stick out of the frame.</summary>
    private const double KeyDepth = 3;
    private const double PowerKeyPlace = 0.2;
    private const double PowerKeyLength = 0.08;
    private const double VolumeKeyPlace = 0.31;
    private const double VolumeKeyLength = 0.14;
    private const double NarrowPage = 820;
    /// <summary>The height of the buttons under the phone, and the room above them.</summary>
    private const double ControlsHeight = 50;
    private const double ControlsGap = 18;
    /// <summary>The logo of the screen while Android is off, in parts of the shorter side of the screen.</summary>
    private const double LogoShare = 0.24;
    private const double SmallestLogo = 48;
    private const double LargestLogo = 96;
    /// <summary>The logo and its text sit a little above the middle, where the eye expects the middle.</summary>
    private const double AsleepRaise = 0.08;
    private const string OtherWindowGlyph = "\uE8A7";
    private const string ReadyGlyph = "\uE8EA";
    private const string RecordGlyph = "\uE7C8";
    private const string StopGlyph = "\uE71A";
    private static readonly Duration Change = new(TimeSpan.FromMilliseconds(250));
    /// <summary>A device that takes another shape fades out, its screen already turned off, and the new one in.</summary>
    private static readonly Duration DeviceOut = new(TimeSpan.FromMilliseconds(120));
    private static readonly Duration DeviceIn = new(TimeSpan.FromMilliseconds(200));
    /// <summary>A shorter change needs no sign that Android works.</summary>
    private static readonly TimeSpan RingDelay = TimeSpan.FromMilliseconds(500);
    private static readonly TimeSpan ReportPause = TimeSpan.FromMilliseconds(20);
    /// <summary>Above the page, for the shadow of the drawn frame.</summary>
    private static readonly Vector3 Lifted = new(0, 0, 48);
    private const string FramesFolder = "ms-appx:///Assets/Frames/";
    private readonly Dictionary<string, BitmapImage> frames = [];
    /// <summary>The picture over the screen, if any, which Android draws too.</summary>
    private string? cover;
    /// <summary>Android draws the rounded corners of the drawn device, of the color of its edge.</summary>
    private bool hasDrawnCorners;
    private bool isRecording;
    private bool isTurned;
    /// <summary>The size that the screen takes, and its change under way if any.</summary>
    private (double Width, double Height) screenSize;
    private Storyboard? resizing;
    private readonly Brush frameColor;

    private readonly Dictionary<string, FormatCard> cards = [];
    private string? format;
    private bool isAsking;
    private bool isShown;
    private bool hasFrame = true;
    private bool hasCamera;
    /// <summary>The screen then shows Android, or what it does, instead of a picture.</summary>
    private bool isAndroidOn;
    /// <summary>Whether the phone shows in this page, as the last overview said.</summary>
    private bool isPhoneHere;

    /// <summary>The place of the screen that the background program knows, and the newest one.</summary>
    private JsonNode? reportedPlace;
    private JsonNode? place;
    private bool isReporting;
    private bool isMeasuring;
    private const double FullPercent = 100;
    /// <summary>The least that the graphs of rates show, in bytes per second.</summary>
    private const double DiskScale = 1 << 20;
    private const double NetworkScale = 64 << 10;
    private readonly ResourceTile processor = new(Texts.Get("Processor"), Color.FromArgb(0xFF, 0x1D, 0x8F, 0xD8), FullPercent, true);
    private readonly ResourceTile memory = new(Texts.Get("MemoryUse"), Color.FromArgb(0xFF, 0x09, 0x5B, 0xDE), FullPercent, true);
    private readonly ResourceTile disk = new(Texts.Get("Disk"), Color.FromArgb(0xFF, 0x4D, 0xA6, 0x0C), DiskScale, false);
    private readonly ResourceTile network = new(Texts.Get("Network"), Color.FromArgb(0xFF, 0xBF, 0x17, 0x4F), NetworkScale, false);
    private TaskCompletionSource shown = new();

    public AndroidPage()
    {
        InitializeComponent();
        Description.Text = Texts.Get("AndroidDescription");
        FormatTitle.Text = Texts.Get("ScreenFormat");
        Stop.Content = Texts.Get("StopAndroid");
        Restart.Content = Texts.Get("RestartAndroid");
        Failure.Title = Texts.Get("Failed");
        foreach (var (index, choice) in Format.All.Index())
        {
            AddCard(choice, index);
        }
        ResourcesTitle.Text = Texts.Get("ResourcesTitle");
        foreach (var (index, tile) in new[] { processor, memory, disk, network }.Index())
        {
            Grid.SetRow(tile.Control, index / 2);
            Grid.SetColumn(tile.Control, index % 2);
            ResourceTiles.Children.Add(tile.Control);
        }
        frameColor = Device.Background;
        OpenInWindowText.Text = Texts.Get("OpenInWindow");
        ToolTipService.SetToolTip(OpenInWindow, Texts.Get("OpenInWindow"));
        ShowHere.Content = Texts.Get("ShowHere");
        AsleepTitle.Text = Texts.Get("AndroidOffTitle");
        AsleepHint.Text = Texts.Get("AndroidOffHint");
        AutomationProperties.SetName(Phone, Texts.Get("PhoneScreen"));
        Controls.Height = ControlsHeight;
        ControlsRow.Margin = new Thickness(0, ControlsGap, 0, 0);
        foreach (var button in ControlButtons.Children.OfType<Button>())
        {
            Describe(button, Texts.Get("Button_" + button.Tag));
        }
        SizeChanged += (_, _) => Arrange();
        LayoutUpdated += (_, _) => ReportPlace();
        Scroller.SizeChanged += (_, _) => FitPhone();
        Preview.SizeChanged += (_, _) => FitPhone();
        Loaded += (_, _) =>
        {
            isShown = true;
            FitPhone();
            ReportPlace();
            shown.TrySetResult();
        };
        Unloaded += (_, _) =>
        {
            isShown = false;
            shown = new TaskCompletionSource();
            ReportPlace();
        };
    }

    /// <summary>The main window, as Windows knows it.</summary>
    private nint host;
    private PhoneScreen? phoneScreen;

    /// <summary>The page shows the phone in the main window.</summary>
    public void ShowIn(nint window)
    {
        host = window;
        phoneScreen = PhoneScreen.Follow(window, Phone, PhoneVeil, PhoneSurface);
    }

    /// <summary>Until the background program knows where the screen is, so that Android opens there.</summary>
    public async Task ReportPlaceAsync()
    {
        await shown.Task;
        UpdateLayout();
        ReportPlace();
        while (isReporting || !JsonNode.DeepEquals(place, reportedPlace))
        {
            await Task.Delay(ReportPause);
        }
    }

    public async void Read()
    {
        try
        {
            var settings = await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "settings" });
            hasFrame = (bool?)settings!["phone_frame"] ?? true;
            hasCamera = (bool?)settings["phone_camera"] ?? false;
            Select((string)settings["phone_format"]!);
            FitPhone();
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
    }

    public void Show(Overview overview)
    {
        var isHere = overview.IsPhoneOpen && overview.IsPhoneHere;
        isPhoneHere = isHere;
        var isElsewhere = overview.IsPhoneOpen && !isHere || !overview.IsPhoneOpen && overview.Front is not null;
        Stop.Visibility = Restart.Visibility = overview.IsRunning ? Visibility.Visible : Visibility.Collapsed;
        Open.Visibility = isHere ? Visibility.Collapsed : Visibility.Visible;
        // Beside the main button, the picture alone says what it does.
        OpenInWindowText.Visibility = isHere ? Visibility.Visible : Visibility.Collapsed;
        var isChanging = overview.IsStarting || overview.IsStopping;
        var isBusy = isAsking || isChanging;
        Open.IsEnabled = OpenInWindow.IsEnabled = Stop.IsEnabled = Restart.IsEnabled = ShowHere.IsEnabled = !isBusy;
        var canTurn = format is { } name && Format.All.First(choice => choice.Name == name).CanTurn;
        foreach (var button in ControlButtons.Children.OfType<Button>())
        {
            button.IsEnabled = isHere && !isChanging && (button != Turn || canTurn);
        }
        ShowRecording(overview.Recording);
        ShowTurned(overview.IsPhoneTurned);
        Open.Content = Texts.Get(overview.IsRunning ? "ShowHere" : "OpenAndroid");
        Activity.IsActive = isChanging;
        Activity.Visibility = isChanging ? Visibility.Visible : Visibility.Collapsed;
        State.Text = Texts.Get(overview switch
        {
            { IsStarting: true } => "AndroidStarts",
            { IsStopping: true } => "AndroidStops",
            _ when isHere => "AndroidIsHere",
            { IsPhoneOpen: true } => "AndroidIsOpen",
            _ when isElsewhere => "AppIsInWindow",
            { IsRunning: true } => "AndroidIsReady",
            _ => "AndroidIsOff",
        });
        ShowNotice(overview.IsStarting, overview.IsRunning && !isHere && !overview.IsStopping, isElsewhere);
        ShowScreen(overview.IsRunning || overview.IsStarting);
        ShowResources(overview.IsRunning && !overview.IsStopping);
    }

    /// <summary>What Android costs to the computer, measured each time that the page is refreshed.</summary>
    private async void ShowResources(bool isRunning)
    {
        if (!isRunning)
        {
            ResourcesSection.Visibility = Visibility.Collapsed;
            foreach (var tile in new[] { processor, memory, disk, network })
            {
                tile.Clear();
            }
            return;
        }
        // Android answers late while it is busy, and a measure should not wait for another.
        if (isMeasuring || !isShown)
        {
            return;
        }
        isMeasuring = true;
        try
        {
            if (await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "resources" }) is JsonObject measure
                && measure["rates"] is JsonObject rates)
            {
                Show(measure, rates);
                ResourcesSection.Visibility = Visibility.Visible;
            }
        }
        catch (Exception e) when (e is IOException or TimeoutException or InvalidOperationException)
        {
            // Android may be stopping, the next measure tells.
        }
        isMeasuring = false;
    }

    private void Show(JsonObject measure, JsonObject rates)
    {
        var share = (double)rates["processor"]!;
        processor.Show(share, Units.Percent(share), Texts.Get("OfComputer"));
        var used = (long)measure["memory"]!;
        var total = (long)measure["computer_memory"]!;
        var memoryShare = total > 0 ? FullPercent * used / total : 0;
        memory.Show(memoryShare, Units.Size(used), Texts.Get("ShareOfComputer", Units.Percent(memoryShare)));
        var (read, written) = ((double)rates["disk_read"]!, (double)rates["disk_written"]!);
        disk.Show(read + written, Units.Rate(read + written), Texts.Get("Storage", Units.Size((long)measure["storage"]!)));
        var (received, sent) = ((double)rates["network_received"]!, (double)rates["network_sent"]!);
        network.Show(received + sent, Units.Rate(received + sent), Texts.Get("ReceivedSent", Units.Rate(received), Units.Rate(sent)));
    }

    /// <summary>The screen of Vertolis while Android is off, which fades into a dark screen behind Android.</summary>
    private void ShowScreen(bool isOn)
    {
        if (isOn == isAndroidOn)
        {
            return;
        }
        // The phone will not show again.
        PhoneRing.IsActive &= isOn;
        isAndroidOn = isOn;
        _ = FadeAsync(Asleep, !isOn, Change);
    }

    /// <summary>Over the screen, what Android does while it is not shown here.</summary>
    private void ShowNotice(bool isStarting, bool isRunning, bool isElsewhere)
    {
        Notice.Visibility = isStarting || isRunning ? Visibility.Visible : Visibility.Collapsed;
        NoticeRing.IsActive = isStarting;
        NoticeRing.Visibility = isStarting ? Visibility.Visible : Visibility.Collapsed;
        NoticeIcon.Visibility = ShowHere.Visibility = isStarting ? Visibility.Collapsed : Visibility.Visible;
        NoticeIcon.Glyph = isElsewhere ? OtherWindowGlyph : ReadyGlyph;
        NoticeText.Text = Texts.Get(isStarting ? "AndroidStarts" : isElsewhere ? "AndroidIsElsewhere" : "AndroidIsOn");
    }

    /// <summary>Sends the newest place, one after the other so that none overtakes another.</summary>
    private async void ReportPlace()
    {
        place = isShown && host != 0 && XamlRoot is { } root ? Place(root.RasterizationScale) : null;
        if (isReporting)
        {
            return;
        }
        isReporting = true;
        while (!JsonNode.DeepEquals(place, reportedPlace))
        {
            var sent = place?.DeepClone();
            try
            {
                await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "home", ["place"] = sent?.DeepClone() });
            }
            catch (Exception e) when (e is IOException or TimeoutException or InvalidOperationException)
            {
                // The background program may be ending. It knows no place when it starts again.
                reportedPlace = null;
                break;
            }
            reportedPlace = sent;
        }
        isReporting = false;
    }

    /// <summary>The size of the screen in pixels, and what Android draws over it.</summary>
    private JsonObject Place(double scale)
    {
        var radius = (int)Math.Round(Display.CornerRadius.TopLeft * scale);
        return new JsonObject
        {
            ["window"] = host,
            ["screen"] = new JsonObject
            {
                ["width"] = (int)Math.Round(Display.ActualWidth * scale),
                ["height"] = (int)Math.Round(Display.ActualHeight * scale),
            },
            // The largest squares in the corners that their rounding leaves out.
            ["corners"] = (int)Math.Floor(Display.CornerRadius.TopLeft * scale * (1 - Math.Sqrt(0.5))),
            ["cover"] = (cover, hasDrawnCorners) switch
            {
                ({ } picture, _) => new JsonObject { ["picture"] = picture },
                (null, true) => new JsonObject { ["radius"] = radius, ["color"] = Argb(((SolidColorBrush)frameColor).Color) },
                _ => null,
            },
        };
    }

    private void AddCard(Format choice, int index)
    {
        var row = index / 2;
        if (FormatCards.RowDefinitions.Count <= row)
        {
            FormatCards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        var card = new FormatCard(choice, () => Choose(choice.Name));
        Grid.SetRow(card.Control, row);
        Grid.SetColumn(card.Control, index % 2);
        FormatCards.Children.Add(card.Control);
        cards.Add(choice.Name, card);
    }

    private async void Choose(string name)
    {
        var previous = format;
        if (name == previous)
        {
            return;
        }
        try
        {
            // The phone fades out before its place takes the new shape, and back in once Android has too.
            await Task.WhenAll(VeilPhoneAsync(true), HideDeviceAsync());
            Select(name);
            _ = FadeDeviceAsync(true);
            WaitForPhone();
            await BackgroundProgram.ChangeSettingAsync("phone_format", name);
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
            Select(previous ?? name);
            _ = FadeDeviceAsync(true);
            await VeilPhoneAsync(false);
        }
    }

    /// <summary>Turns a ring in the middle of the screen if Android takes a while to show the phone again.</summary>
    private async void WaitForPhone()
    {
        if (phoneScreen is not { } screen || !isPhoneHere)
        {
            return;
        }
        var showing = screen.ShowingAsync();
        if (await Task.WhenAny(showing, Task.Delay(RingDelay)) != showing)
        {
            PhoneRing.IsActive = true;
            await showing;
            PhoneRing.IsActive = false;
        }
    }

    /// <summary>Once its screen has turned off.</summary>
    private async Task HideDeviceAsync()
    {
        if (phoneScreen is { } screen)
        {
            await screen.HideAsync();
        }
        await FadeDeviceAsync(false);
    }

    /// <summary>Only the device that shows the phone here changes in sight.</summary>
    private Task FadeDeviceAsync(bool shown)
    {
        if (!isPhoneHere)
        {
            Body.Opacity = 1;
            return Task.CompletedTask;
        }
        return FadeAsync(Body, shown, shown ? DeviceIn : DeviceOut);
    }

    private static Task FadeAsync(UIElement element, bool shown, Duration duration)
    {
        var animation = new DoubleAnimation
        {
            To = shown ? 1 : 0,
            Duration = duration,
            EasingFunction = new CubicEase { EasingMode = shown ? EasingMode.EaseOut : EasingMode.EaseIn },
        };
        Storyboard.SetTarget(animation, element);
        Storyboard.SetTargetProperty(animation, "Opacity");
        var story = new Storyboard();
        story.Children.Add(animation);
        var done = new TaskCompletionSource();
        story.Completed += (_, _) => done.TrySetResult();
        story.Begin();
        return done.Task;
    }

    /// <summary>Only a phone that shows in this page needs a veil, without which it changes all the same.</summary>
    private async Task VeilPhoneAsync(bool on)
    {
        if (!isPhoneHere)
        {
            return;
        }
        if (on && phoneScreen is { } screen)
        {
            await screen.HideAsync();
        }
        // Away from the window, whose fades go on meanwhile.
        await Task.Run(async () =>
        {
            try
            {
                await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "veil_phone", ["on"] = on });
            }
            catch (Exception e) when (e is IOException or TimeoutException or InvalidOperationException)
            {
                // The background program may be ending, and the phone with it.
            }
        });
    }

    private void Select(string name)
    {
        foreach (var (other, card) in cards)
        {
            card.IsChosen = other == name;
        }
        var isFirst = format is null;
        format = name;
        Arrange();
        Resize(Format.All.First(choice => choice.Name == name), isFirst);
    }

    /// <summary>The size of the page decides the size of the phone.</summary>
    private void FitPhone()
    {
        if (format is { } name)
        {
            Resize(Format.All.First(choice => choice.Name == name), atOnce: true);
        }
    }

    /// <summary>The drawing takes the shape of the screen, as large as its place allows.</summary>
    private void Resize(Format choice, bool atOnce)
    {
        // Until the page has its size, the phone keeps its own.
        if (Scroller.ActualHeight == 0)
        {
            return;
        }
        var look = DeviceLook.Of(choice.Name);
        var turned = isTurned && choice.CanTurn;
        if (hasFrame && look.Official is { } official)
        {
            ShowOfficial(turned ? official.Turned() : official, atOnce);
            return;
        }
        if (turned)
        {
            choice = choice.Turned();
        }
        FrameImage.Visibility = Visibility.Collapsed;
        // Without the device, the screen has square corners, and the camera alone if any.
        cover = hasFrame || !hasCamera ? null : (turned ? look.Official?.Turned() : look.Official)?.Lens;
        ShowCover();
        Device.HorizontalAlignment = HorizontalAlignment.Center;
        Device.VerticalAlignment = VerticalAlignment.Center;
        Device.Margin = new Thickness(0);
        Device.Background = frameColor;
        Device.Translation = Lifted;
        Device.BorderThickness = new Thickness(hasFrame ? RimThickness : 0);
        var (largestWidth, largestHeight) = RoomForPhone();
        // The frame takes a part of the room, which depends on the size of the screen.
        var roughScale = Math.Min(largestWidth / choice.Width, largestHeight / choice.Height);
        var frame = hasFrame ? 2 * (look.Bezel * Math.Min(choice.Width, choice.Height) * roughScale + RimThickness) : 0;
        var scale = Math.Min((largestWidth - frame) / choice.Width, (largestHeight - frame) / choice.Height);
        var (width, height) = (choice.Width * scale, choice.Height * scale);
        var side = Math.Min(width, height);
        var bezel = hasFrame ? Math.Max(MinimumBezel, look.Bezel * side) : 0;
        var radius = hasFrame ? look.Radius * side : 0;
        hasDrawnCorners = radius > 0;
        Device.Padding = new Thickness(bezel);
        Device.CornerRadius = new CornerRadius(radius + bezel + Device.BorderThickness.Left);
        Display.CornerRadius = Asleep.CornerRadius = new CornerRadius(radius);

        // The drawing has its camera and its keys only upright.
        var bezelCamera = Math.Min(BezelCameraSize, bezel * 0.45);
        (BezelCamera.Width, BezelCamera.Height) = (bezelCamera, bezelCamera);
        BezelCamera.Margin = new Thickness(0, (bezel - bezelCamera) / 2 + RimThickness, 0, 0);
        BezelCamera.Visibility = hasCamera && hasFrame && look.HasBezelCamera && !turned ? Visibility.Visible : Visibility.Collapsed;
        PlaceKey(PowerKey, hasFrame && look.HasKeys && !turned, height + 2 * bezel, PowerKeyPlace, PowerKeyLength);
        PlaceKey(VolumeKey, hasFrame && look.HasKeys && !turned, height + 2 * bezel, VolumeKeyPlace, VolumeKeyLength);

        ResizeScreen(width, height, atOnce);
    }

    /// <summary>
    /// The screen of Android takes its place in the picture of the device, and another picture lies over
    /// it for its rounded corners and its camera, as in Android Studio.
    /// </summary>
    private void ShowOfficial(OfficialFrame official, bool atOnce)
    {
        var (largestWidth, largestHeight) = RoomForPhone();
        var scale = Math.Min(largestWidth / official.Size.Width, largestHeight / official.Size.Height);
        FrameImage.Source = Picture(official.Picture);
        (FrameImage.Width, FrameImage.Height) = (official.Size.Width * scale, official.Size.Height * scale);
        FrameImage.Visibility = Visibility.Visible;
        cover = official.Cover(hasCamera);
        hasDrawnCorners = false;
        ShowCover();
        // The pictures draw the frame, its keys and the camera.
        Device.HorizontalAlignment = HorizontalAlignment.Left;
        Device.VerticalAlignment = VerticalAlignment.Top;
        Device.Margin = new Thickness(official.Screen.X * scale, official.Screen.Y * scale, 0, 0);
        Device.Padding = new Thickness(0);
        Device.BorderThickness = new Thickness(0);
        Device.Background = null;
        Device.Translation = default;
        PowerKey.Visibility = VolumeKey.Visibility = BezelCamera.Visibility = Visibility.Collapsed;
        var radius = official.Radius * scale;
        Device.CornerRadius = Display.CornerRadius = Asleep.CornerRadius = new CornerRadius(radius);
        var (width, height) = (official.Screen.Width * scale, official.Screen.Height * scale);
        ResizeScreen(width, height, atOnce);
    }

    private void ShowCover()
    {
        ScreenCover.Source = cover is null ? null : Picture(cover);
        ScreenCover.Visibility = cover is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private static long Argb(Color color) => (long)color.A << 24 | (long)color.R << 16 | (long)color.G << 8 | color.B;

    /// <summary>The phone is as large as the page allows, with its buttons under it.</summary>
    private (double Width, double Height) RoomForPhone() => (
        Math.Max(SmallSide, Preview.ActualWidth - 2 * PreviewMargin),
        Math.Max(SmallestHeight, Scroller.ActualHeight - Columns.Padding.Top - Columns.Padding.Bottom
            - 2 * PreviewMargin - ControlsGap - ControlsHeight));

    private BitmapImage Picture(string name)
    {
        if (!frames.TryGetValue(name, out var picture))
        {
            picture = new BitmapImage(new Uri(FramesFolder + name));
            frames.Add(name, picture);
        }
        return picture;
    }

    private void ResizeScreen(double width, double height, bool atOnce)
    {
        AsleepLogo.Width = AsleepLogo.Height = Math.Clamp(LogoShare * Math.Min(width, height), SmallestLogo, LargestLogo);
        AsleepContent.MaxWidth = width;
        AsleepContent.Margin = new Thickness(0, 0, 0, AsleepRaise * height);
        if (resizing is not null && screenSize == (width, height))
        {
            return;
        }
        // A size measured once the page has taken the new shape replaces the one under way.
        resizing?.Stop();
        resizing = null;
        screenSize = (width, height);
        // While Android shows in it, the screen takes its new size at once, as Android does.
        if (atOnce || isAndroidOn)
        {
            (Display.Width, Display.Height) = (width, height);
            return;
        }
        var story = new Storyboard();
        Animate(story, "Width", Display.Width, width);
        Animate(story, "Height", Display.Height, height);
        story.Completed += (_, _) =>
        {
            if (resizing == story)
            {
                story.Stop();
                resizing = null;
                (Display.Width, Display.Height) = (width, height);
            }
        };
        resizing = story;
        story.Begin();
    }

    /// <param name="place">From the top of the frame, in parts of its height, like the length.</param>
    private static void PlaceKey(Border key, bool isShown, double frameHeight, double place, double length)
    {
        key.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;
        key.Width = KeyDepth;
        key.Height = length * frameHeight;
        key.Margin = new Thickness(0, place * frameHeight, -KeyDepth, 0);
    }

    private void Animate(Storyboard story, string property, double from, double to)
    {
        var animation = new DoubleAnimation
        {
            From = from,
            To = to,
            Duration = Change,
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut },
            EnableDependentAnimation = true,
        };
        Storyboard.SetTarget(animation, Display);
        Storyboard.SetTargetProperty(animation, property);
        story.Children.Add(animation);
    }

    /// <summary>
    /// One column when there is no room for two, the phone under the choices. A screen wider than tall
    /// has the whole width, above them.
    /// </summary>
    private void Arrange()
    {
        var isWide = ShownFormat() is { } shown && shown.Width > shown.Height;
        var isOneColumn = isWide || ActualWidth < NarrowPage;
        Grid.SetColumn(Choices, isOneColumn ? 0 : 1);
        Grid.SetColumnSpan(Choices, isOneColumn ? 2 : 1);
        Grid.SetRow(Choices, isWide ? 1 : 0);
        Grid.SetRow(Preview, isOneColumn && !isWide ? 1 : 0);
        Grid.SetColumnSpan(Preview, isOneColumn ? 2 : 1);
    }

    /// <summary>The format as the phone shows it, turned or not.</summary>
    private Format? ShownFormat()
    {
        var chosen = Format.All.FirstOrDefault(choice => choice.Name == format);
        return chosen is not null && isTurned && chosen.CanTurn ? chosen.Turned() : chosen;
    }

    private void OnOpen(object sender, RoutedEventArgs e) => OpenPhone(atHome: true);

    private void OnShowHere(object sender, RoutedEventArgs e) => OpenPhone(atHome: true);

    private void OnOpenInWindow(object sender, RoutedEventArgs e) => OpenPhone(atHome: false);

    private async void OpenPhone(bool atHome)
    {
        await ReportPlaceAsync();
        Ask(new JsonObject { ["type"] = "open_phone", ["at_home"] = atHome });
    }

    private void OnStop(object sender, RoutedEventArgs e) => Ask(new JsonObject { ["type"] = "stop" });

    private void OnRestart(object sender, RoutedEventArgs e) => Ask(new JsonObject { ["type"] = "restart" });

    private async void OnTurn(object sender, RoutedEventArgs e)
    {
        Turn.IsEnabled = false;
        try
        {
            await Task.WhenAll(VeilPhoneAsync(true), HideDeviceAsync());
            ShowTurned((bool)(await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "turn_phone" }))!);
            _ = FadeDeviceAsync(true);
            WaitForPhone();
        }
        catch (Exception failure)
        {
            ShowFailure(failure);
            _ = FadeDeviceAsync(true);
            await VeilPhoneAsync(false);
        }
        Turn.IsEnabled = true;
    }

    private void ShowTurned(bool turned)
    {
        if (turned != isTurned)
        {
            isTurned = turned;
            Arrange();
            FitPhone();
        }
    }

    private async void OnScreenshot(object sender, RoutedEventArgs e)
    {
        Screenshot.IsEnabled = false;
        try
        {
            var path = await AskForFileAsync("screenshot");
            var package = new DataPackage();
            package.SetBitmap(RandomAccessStreamReference.CreateFromFile(await StorageFile.GetFileFromPathAsync(path)));
            Clipboard.SetContent(package);
            SavedNotice.Show(path, Texts.Get("ScreenshotSaved"), Texts.Get("ScreenshotSavedDetails"), isPicture: true);
        }
        catch (Exception failure)
        {
            ShowFailure(failure);
        }
        Screenshot.IsEnabled = true;
    }

    private async void OnRecord(object sender, RoutedEventArgs e)
    {
        Record.IsEnabled = false;
        try
        {
            if (isRecording)
            {
                ShowRecording(null);
                var path = await AskForFileAsync("stop_recording");
                SavedNotice.Show(path, Texts.Get("VideoSaved"), Texts.Get("VideoSavedDetails"), isPicture: false);
            }
            else
            {
                await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "start_recording" });
                ShowRecording(TimeSpan.Zero);
            }
        }
        catch (Exception failure)
        {
            ShowFailure(failure);
        }
        Record.IsEnabled = true;
    }

    /// <summary>Returns the path of the file that the background program made.</summary>
    private static async Task<string> AskForFileAsync(string type) =>
        (string)(await BackgroundProgram.AskAsync(new JsonObject { ["type"] = type }))!["path"]!;

    /// <summary>The button turns into a stop button while the phone is recorded, and the time shows beside it.</summary>
    private void ShowRecording(TimeSpan? time)
    {
        isRecording = time is not null;
        RecordIcon.Glyph = isRecording ? StopGlyph : RecordGlyph;
        Describe(Record, Texts.Get(isRecording ? "StopRecording" : "Button_record"));
        RecordTime.Visibility = isRecording ? Visibility.Visible : Visibility.Collapsed;
        RecordTimeText.Text = time is { } shown
            ? string.Create(CultureInfo.InvariantCulture, $"{(int)shown.TotalMinutes}:{shown.Seconds:00}")
            : "";
    }

    /// <summary>A button that shows only a picture says its name on demand.</summary>
    private static void Describe(Button button, string name)
    {
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
    }

    private async void OnPress(object sender, RoutedEventArgs e)
    {
        try
        {
            await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "press", ["button"] = (string)((FrameworkElement)sender).Tag });
        }
        catch (Exception failure)
        {
            ShowFailure(failure);
        }
    }

    private async void Ask(JsonObject request)
    {
        isAsking = true;
        Open.IsEnabled = OpenInWindow.IsEnabled = Stop.IsEnabled = Restart.IsEnabled = ShowHere.IsEnabled = false;
        try
        {
            await BackgroundProgram.AskAsync(request);
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
        isAsking = false;
        Open.IsEnabled = OpenInWindow.IsEnabled = Stop.IsEnabled = Restart.IsEnabled = ShowHere.IsEnabled = true;
    }

    private void ShowFailure(Exception e)
    {
        Failure.Message = e.Message;
        Failure.IsOpen = true;
    }
}
