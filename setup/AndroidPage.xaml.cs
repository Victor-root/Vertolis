using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Animation;

namespace Vertolis.Setup;

/// <summary>The whole phone: how it looks, its screen, and the button that opens it.</summary>
internal sealed partial class AndroidPage : Page
{
    private const double LargestWidth = 400;
    private const double LargestHeight = 560;
    /// <summary>How much smaller than its real size a phone is drawn.</summary>
    private const double PreviewScale = 0.72;
    private const double SmallSide = 280;
    private const double NarrowPage = 820;
    private const int MostIcons = 4;
    private const double IconSize = 44;
    private static readonly Duration Change = new(TimeSpan.FromMilliseconds(250));

    private readonly Dictionary<string, Button> cards = [];
    private string shownIcons = "";
    private string? format;
    private bool isAsking;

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
        SizeChanged += (_, args) => Arrange(args.NewSize.Width < NarrowPage);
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
        Stop.Visibility = overview.IsRunning ? Visibility.Visible : Visibility.Collapsed;
        var isChanging = overview.IsStarting || overview.IsStopping;
        var isBusy = isAsking || isChanging;
        Open.IsEnabled = Stop.IsEnabled = !isBusy;
        Open.Content = Texts.Get(overview.IsPhoneOpen ? "ShowAndroid" : "OpenAndroid");
        Activity.IsActive = isChanging;
        Activity.Visibility = isChanging ? Visibility.Visible : Visibility.Collapsed;
        State.Text = Texts.Get(overview switch
        {
            { IsStarting: true } => "AndroidStarts",
            { IsStopping: true } => "AndroidStops",
            { IsPhoneOpen: true } => "AndroidIsOpen",
            { IsRunning: true } => "AndroidIsReady",
            _ => "AndroidIsOff",
        });
        await ShowIconsAsync([.. overview.Apps.Take(MostIcons)]);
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

    /// <summary>The drawing takes the shape of the screen, at most as large as its place.</summary>
    private void Resize(Format choice, bool atOnce)
    {
        var scale = Math.Min(PreviewScale, Math.Min(LargestWidth / choice.Width, LargestHeight / choice.Height));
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

    private void OnOpen(object sender, RoutedEventArgs e) => Ask("open_phone");

    private void OnStop(object sender, RoutedEventArgs e) => Ask("stop");

    private async void Ask(string request)
    {
        isAsking = true;
        Open.IsEnabled = Stop.IsEnabled = false;
        try
        {
            await BackgroundProgram.AskAsync(new JsonObject { ["type"] = request });
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
        isAsking = false;
        Open.IsEnabled = Stop.IsEnabled = true;
    }

    private void ShowFailure(Exception e)
    {
        Failure.Message = e.Message;
        Failure.IsOpen = true;
    }
}
