using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Animation;

namespace Vertolis.Setup;

/// <summary>The whole phone: how it looks, its screen, and the button that opens it.</summary>
internal sealed partial class AndroidPage : Page
{
    /// <summary>Room around the phone, for its shadow and the edges of the page.</summary>
    private const double PreviewMargin = 24;
    private const double SmallestHeight = 360;
    private const double SmallSide = 280;
    private const double NarrowPage = 820;
    private const int MostIcons = 4;
    private const double IconSize = 44;
    private const string OtherWindowGlyph = "\uE8A7";
    private const string ReadyGlyph = "\uE8EA";
    private static readonly Duration Change = new(TimeSpan.FromMilliseconds(250));
    private static readonly TimeSpan ReportPause = TimeSpan.FromMilliseconds(20);

    private readonly Dictionary<string, Button> cards = [];
    private string shownIcons = "";
    private string? format;
    private bool isAsking;
    private bool isShown;
    /// <summary>The place of the screen that the background program knows, and the newest one.</summary>
    private JsonNode? reportedPlace;
    private JsonNode? place;
    private bool isReporting;
    private TaskCompletionSource shown = new();

    public AndroidPage()
    {
        InitializeComponent();
        Description.Text = Texts.Get("AndroidDescription");
        FormatTitle.Text = Texts.Get("ScreenFormat");
        Stop.Content = Texts.Get("StopAndroid");
        Failure.Title = Texts.Get("Failed");
        foreach (var (index, choice) in Format.All.Index())
        {
            AddCard(choice, index);
        }
        OpenInWindowText.Text = Texts.Get("OpenInWindow");
        ToolTipService.SetToolTip(OpenInWindow, Texts.Get("OpenInWindow"));
        ShowHere.Content = Texts.Get("ShowHere");
        SizeChanged += (_, args) => Arrange(args.NewSize.Width < NarrowPage);
        LayoutUpdated += (_, _) => ReportPlace();
        Scroller.SizeChanged += (_, _) => FitPhone();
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
    public nint Host { get; set; }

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
            Select((string)settings!["phone_format"]!);
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
    }

    public async Task ShowAsync(Overview overview)
    {
        Time.Text = Units.Now();
        Day.Text = Units.Today();
        var isHere = overview.IsPhoneOpen && overview.IsPhoneHere;
        var isElsewhere = overview.IsPhoneOpen && !isHere || !overview.IsPhoneOpen && overview.Front is not null;
        Stop.Visibility = overview.IsRunning ? Visibility.Visible : Visibility.Collapsed;
        Open.Visibility = isHere ? Visibility.Collapsed : Visibility.Visible;
        // Beside the main button, the picture alone says what it does.
        OpenInWindowText.Visibility = isHere ? Visibility.Visible : Visibility.Collapsed;
        var isChanging = overview.IsStarting || overview.IsStopping;
        var isBusy = isAsking || isChanging;
        Open.IsEnabled = OpenInWindow.IsEnabled = Stop.IsEnabled = ShowHere.IsEnabled = !isBusy;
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
        await ShowIconsAsync([.. overview.Apps.Take(MostIcons)]);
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
        place = isShown && Host != 0 && XamlRoot is { } root ? Place(root.RasterizationScale) : null;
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

    /// <summary>In pixels from the corner of the inside of the main window.</summary>
    private JsonObject Place(double scale)
    {
        JsonObject Pixels(FrameworkElement element)
        {
            var bounds = element.TransformToVisual(null)
                .TransformBounds(new Windows.Foundation.Rect(0, 0, element.ActualWidth, element.ActualHeight));
            return new JsonObject
            {
                ["x"] = (int)Math.Round(bounds.X * scale),
                ["y"] = (int)Math.Round(bounds.Y * scale),
                ["width"] = (int)Math.Round(bounds.Width * scale),
                ["height"] = (int)Math.Round(bounds.Height * scale),
            };
        }

        return new JsonObject
        {
            ["window"] = Host,
            ["screen"] = Pixels(Display),
            ["visible"] = Pixels(Scroller),
            ["radius"] = (int)Math.Round(Display.CornerRadius.TopLeft * scale),
        };
    }

    private async Task ShowIconsAsync(IReadOnlyList<InstalledApp> apps)
    {
        var wanted = string.Join(' ', apps.Select(app => $"{app.Package}/{app.Updated}"));
        if (wanted == shownIcons)
        {
            return;
        }
        shownIcons = wanted;
        Dock.Children.Clear();
        foreach (var app in apps)
        {
            Dock.Children.Add(new Image { Width = IconSize, Height = IconSize, Source = await IconFile.LoadAsync(app.Icon) });
        }
    }

    private void AddCard(Format choice, int index)
    {
        var row = index / 2;
        if (FormatCards.RowDefinitions.Count <= row)
        {
            FormatCards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        var card = new Button
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(14, 9, 14, 10),
            Content = new StackPanel
            {
                Children =
                {
                    new TextBlock { Text = choice.Title },
                    new TextBlock
                    {
                        Text = choice.Screen,
                        Style = (Style)Application.Current.Resources["HintStyle"],
                    },
                },
            },
        };
        card.Click += (_, _) => Choose(choice.Name);
        AutomationProperties.SetName(card, choice.Title);
        Grid.SetRow(card, row);
        Grid.SetColumn(card, index % 2);
        FormatCards.Children.Add(card);
        cards.Add(choice.Name, card);
    }

    private async void Choose(string name)
    {
        var previous = format;
        Select(name);
        try
        {
            await BackgroundProgram.ChangeSettingAsync("phone_format", name);
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
            Select(previous ?? name);
        }
    }

    private void Select(string name)
    {
        foreach (var (other, card) in cards)
        {
            var isChosen = other == name;
            // The same room inside, whatever the thickness of the border.
            card.BorderThickness = new Thickness(isChosen ? 2 : 1);
            card.Padding = isChosen ? new Thickness(13, 8, 13, 9) : new Thickness(14, 9, 14, 10);
            card.Style = (Style)Application.Current.Resources[isChosen ? "ChosenCardStyle" : "DefaultButtonStyle"];
            AutomationProperties.SetItemStatus(card, isChosen ? Texts.Get("Chosen") : "");
        }
        var isFirst = format is null;
        format = name;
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
        var largestWidth = Math.Max(SmallSide, Preview.ActualWidth - 2 * PreviewMargin);
        var largestHeight = Math.Max(SmallestHeight, Scroller.ActualHeight - Columns.Padding.Top - Columns.Padding.Bottom - 2 * PreviewMargin);
        var scale = Math.Min(largestWidth / choice.Width, largestHeight / choice.Height);
        var (width, height) = (choice.Width * scale, choice.Height * scale);
        Device.CornerRadius = new CornerRadius(choice.Name == "tv" ? 8 : width < height * 0.6 ? 34 : 20);
        Display.CornerRadius = new CornerRadius(choice.Name == "tv" ? 3 : width < height * 0.6 ? 27 : 14);
        Clock.Visibility = height < SmallSide - 40 ? Visibility.Collapsed : Visibility.Visible;
        if (atOnce)
        {
            (Device.Width, Device.Height) = (width, height);
            return;
        }
        var story = new Storyboard();
        Animate(story, "Width", Device.Width, width);
        Animate(story, "Height", Device.Height, height);
        story.Completed += (_, _) =>
        {
            story.Stop();
            (Device.Width, Device.Height) = (width, height);
        };
        story.Begin();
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
        Storyboard.SetTarget(animation, Device);
        Storyboard.SetTargetProperty(animation, property);
        story.Children.Add(animation);
    }

    /// <summary>One column when there is no room for two.</summary>
    private void Arrange(bool isNarrow)
    {
        Grid.SetColumn(Choices, isNarrow ? 0 : 1);
        Grid.SetColumnSpan(Choices, isNarrow ? 2 : 1);
        Grid.SetRow(Preview, isNarrow ? 1 : 0);
        Grid.SetColumnSpan(Preview, isNarrow ? 2 : 1);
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

    private async void Ask(JsonObject request)
    {
        isAsking = true;
        Open.IsEnabled = OpenInWindow.IsEnabled = Stop.IsEnabled = ShowHere.IsEnabled = false;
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
        Open.IsEnabled = OpenInWindow.IsEnabled = Stop.IsEnabled = ShowHere.IsEnabled = true;
    }

    private void ShowFailure(Exception e)
    {
        Failure.Message = e.Message;
        Failure.IsOpen = true;
    }
}
