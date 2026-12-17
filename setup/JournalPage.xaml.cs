using System.Collections.ObjectModel;
using System.Diagnostics;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;

namespace Vertolis.Setup;

/// <summary>What Vertolis, its engine and Android say, by tag, to be copied exactly as it is shown.</summary>
internal sealed partial class JournalPage : Page
{
    private const int MostLines = 2000;
    private static readonly TimeSpan RefreshPause = TimeSpan.FromSeconds(1);
    private static readonly TimeSpan CopiedPause = TimeSpan.FromSeconds(2);

    private readonly ObservableCollection<JournalLine> lines = [];
    private readonly Dictionary<string, ToggleButton> tags = [];
    private readonly DispatcherTimer refresh = new() { Interval = RefreshPause };
    private long last;
    private bool isReading;
    /// <summary>Set when the filters change during a reading, whose answer is then of no use.</summary>
    private bool isOutdated;

    public JournalPage()
    {
        InitializeComponent();
        Search.PlaceholderText = Texts.Get("JournalSearch");
        Detailed.OnContent = Detailed.OffContent = Texts.Get("JournalDetailed");
        ToolTipService.SetToolTip(Detailed, Texts.Get("JournalDetailedHint"));
        Copy.Content = Texts.Get("JournalCopy");
        Forget.Content = Texts.Get("JournalForget");
        ToolTipService.SetToolTip(Folder, Texts.Get("JournalFolder"));
        Empty.Text = Texts.Get("JournalEmpty");
        Lines.ItemsSource = lines;
        refresh.Tick += async (_, _) => await ReadAsync();
        // The colors of the lines belong to the theme that they were made in.
        ActualThemeChanged += async (_, _) => await RestartAsync();
    }

    public async void Follow()
    {
        await ReadAsync();
        refresh.Start();
    }

    public void Pause() => refresh.Stop();

    private async Task RestartAsync()
    {
        last = 0;
        lines.Clear();
        isOutdated = isReading;
        await ReadAsync();
    }

    private async Task ReadAsync()
    {
        if (isReading)
        {
            return;
        }
        isReading = true;
        try
        {
            JsonNode answer;
            do
            {
                isOutdated = false;
                answer = await BackgroundProgram.AskAsync(Wanted("journal", last))
                    ?? throw new InvalidDataException("empty answer");
            }
            while (isOutdated);
            Show(answer);
        }
        catch (Exception e) when (e is IOException or TimeoutException or InvalidOperationException)
        {
            // The background program may be ending, the next reading starts it again.
        }
        finally
        {
            isReading = false;
        }
    }

    private void Show(JsonNode answer)
    {
        ShowTags(answer["tags"]!.AsArray());
        var detailed = (bool)answer["detailed"]!;
        if (Detailed.IsOn != detailed)
        {
            Detailed.Toggled -= OnDetailedToggled;
            Detailed.IsOn = detailed;
            Detailed.Toggled += OnDetailedToggled;
        }
        // Smaller after a restart of the background program, which then starts a new journal.
        var newest = (long)answer["last"]!;
        if (newest < last)
        {
            lines.Clear();
            last = 0;
            return;
        }
        last = newest;
        var isFirst = lines.Count == 0;
        foreach (var line in answer["lines"]!.AsArray())
        {
            lines.Add(JournalLine.From(line!));
        }
        while (lines.Count > MostLines)
        {
            lines.RemoveAt(0);
        }
        if (isFirst && lines.Count > 0)
        {
            Lines.ScrollIntoView(lines[^1]);
        }
        Empty.Visibility = lines.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        Copy.IsEnabled = lines.Count > 0;
    }

    private void ShowTags(JsonArray counts)
    {
        foreach (var count in counts)
        {
            var name = (string)count!["name"]!;
            if (!tags.TryGetValue(name, out var button))
            {
                button = new ToggleButton { CornerRadius = new CornerRadius(16), Padding = new Thickness(12, 4, 12, 5) };
                button.Click += async (_, _) => await RestartAsync();
                tags.Add(name, button);
                var place = tags.Keys.Count(other => string.CompareOrdinal(other, name) < 0);
                Tags.Children.Insert(place, button);
            }
            button.Content = $"{name}  {(int)count["lines"]!}";
        }
    }

    private JsonObject Wanted(string type, long after) => new()
    {
        ["type"] = type,
        ["tags"] = new JsonArray([.. tags
            .Where(tag => tag.Value.IsChecked == true)
            .Select(tag => JsonValue.Create(tag.Key))]),
        ["holding"] = Search.Text,
        ["after"] = after,
        ["most"] = MostLines,
    };

    private async void OnSearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args) =>
        await RestartAsync();

    private async void OnDetailedToggled(object sender, RoutedEventArgs e) =>
        await TryAsync(() => BackgroundProgram.ChangeSettingAsync("detailed_journal", Detailed.IsOn));

    private async void OnCopy(object sender, RoutedEventArgs e) => await TryAsync(async () =>
    {
        var text = (string?)await BackgroundProgram.AskAsync(Wanted("journal_text", 0)) ?? "";
        var package = new DataPackage();
        package.SetText(text);
        Clipboard.SetContent(package);
        // Keeps the text once this window is closed.
        Clipboard.Flush();
        Copy.Content = Texts.Get("JournalCopied");
        await Task.Delay(CopiedPause);
        Copy.Content = Texts.Get("JournalCopy");
    });

    private async void OnForget(object sender, RoutedEventArgs e) => await TryAsync(async () =>
    {
        await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "forget_journal" });
        tags.Clear();
        Tags.Children.Clear();
        await RestartAsync();
    });

    private async Task TryAsync(Func<Task> action)
    {
        try
        {
            await action();
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            Failure.Title = Texts.Get("Failed");
            Failure.Message = e.Message;
            Failure.IsOpen = true;
        }
    }

    private void OnFolder(object sender, RoutedEventArgs e)
    {
        var data = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        using var _ = Process.Start("explorer.exe", ["/select,", Path.Combine(data, "Vertolis", "journal.log")]);
    }
}

internal sealed partial record JournalLine(string At, string Level, string Tag, string Message)
{
    public Brush LevelBrush => (Brush)Application.Current.Resources[Level switch
    {
        "error" => "SystemFillColorCriticalBrush",
        "warn" => "SystemFillColorCautionBrush",
        "info" => "TextFillColorSecondaryBrush",
        _ => "TextFillColorTertiaryBrush",
    }];

    public static JournalLine From(JsonNode line) => new(
        (string)line["at"]!,
        (string)line["level"]!,
        (string)line["tag"]!,
        (string)line["message"]!);
}
