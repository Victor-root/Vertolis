using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>The home of Vertolis: the whole phone, each installed app, the journal and the settings.</summary>
internal sealed partial class MainWindow : Window
{
    private const int WidthInPixels = 1200;
    private const int HeightInPixels = 860;
    private const int SmallestWidth = 760;
    private const int SmallestHeight = 520;
    private static readonly TimeSpan RefreshPause = TimeSpan.FromSeconds(1);

    private readonly AndroidPage android = new();
    private readonly AppPage appPage;
    private readonly InstallPage install = new();
    private readonly JournalPage journal = new();
    private readonly SettingsPage settings;
    private readonly DispatcherTimer refresh = new() { Interval = RefreshPause };
    private readonly Dictionary<string, AppItem> items = [];
    private Overview overview = new("", false, false, false, false, false, false, null, null, []);
    private bool isReading;

    public MainWindow()
    {
        InitializeComponent();
        WindowFrame.Apply(this, Root, Header, "Vertolis");
        WindowFrame.Center(this, WidthInPixels, HeightInPixels);
        WindowFrame.Limit(this, SmallestWidth, SmallestHeight);
        InstallItem.Content = Texts.Get("InstallApp");
        JournalItem.Content = Texts.Get("Journal");
        SettingsItem.Content = Texts.Get("Settings");
        settings = new SettingsPage(follow => Accent.Use(follow, Root));
        android.Host = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var position = AppWindow.Position;
        AppWindow.Changed += (window, change) =>
        {
            if (change.DidPositionChange)
            {
                var (previous, current) = (position, window.Position);
                position = current;
                User32.MoveOwnedWindows(android.Host, current.X - previous.X, current.Y - previous.Y);
            }
        };
        appPage = new AppPage(async () =>
        {
            Pages.SelectedItem = AndroidItem;
            await android.ReportPlaceAsync();
        });
        Pages.SelectedItem = AndroidItem;
        refresh.Tick += async (_, _) => await ReadAsync();
        VisibilityChanged += (_, args) =>
        {
            if (args.Visible)
            {
                refresh.Start();
            }
            else
            {
                refresh.Stop();
            }
        };
        Closed += (_, _) =>
        {
            refresh.Stop();
            journal.Pause();
        };
        _ = ReadAsync();
        refresh.Start();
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
            overview = await Overview.ReadAsync();
            await ShowAppsAsync();
            await android.ShowAsync(overview);
            settings.ShowVersion(overview.Version);
            if (Shown is { } app)
            {
                appPage.Show(app, overview);
            }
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

    private InstalledApp? Shown => Pages.SelectedItem is NavigationViewItem { Tag: string package }
        ? overview.Apps.FirstOrDefault(app => app.Package == package)
        : null;

    /// <summary>Only what changed, so that the selection and the keyboard stay where they are.</summary>
    private async Task ShowAppsAsync()
    {
        foreach (var gone in items.Keys.Except(overview.Apps.Select(app => app.Package)).ToList())
        {
            if (ReferenceEquals(Pages.SelectedItem, items[gone].Entry))
            {
                Pages.SelectedItem = AndroidItem;
            }
            Pages.MenuItems.Remove(items[gone].Entry);
            items.Remove(gone);
        }
        AppsHeader.Content = Texts.Get("AppCount", overview.Apps.Count);
        var first = Pages.MenuItems.IndexOf(AppsHeader) + 1;
        foreach (var (index, app) in overview.Apps.Index())
        {
            if (!items.TryGetValue(app.Package, out var item))
            {
                item = new AppItem(app.Package);
                items.Add(app.Package, item);
            }
            var place = first + index;
            if (!ReferenceEquals(Pages.MenuItems[place], item.Entry))
            {
                // Taking away the selected item would change the page.
                var isSelected = ReferenceEquals(Pages.SelectedItem, item.Entry);
                Pages.SelectionChanged -= OnPageSelected;
                Pages.MenuItems.Remove(item.Entry);
                Pages.MenuItems.Insert(place, item.Entry);
                if (isSelected)
                {
                    Pages.SelectedItem = item.Entry;
                }
                Pages.SelectionChanged += OnPageSelected;
            }
            await item.ShowAsync(app, overview.Front == app.Package);
        }
    }

    private void OnPageSelected(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        journal.Pause();
        if (ReferenceEquals(args.SelectedItem, SettingsItem))
        {
            Pages.Content = settings;
            settings.Read();
        }
        else if (ReferenceEquals(args.SelectedItem, JournalItem))
        {
            Pages.Content = journal;
            journal.Follow();
        }
        else if (ReferenceEquals(args.SelectedItem, InstallItem))
        {
            Pages.Content = install;
        }
        else if (Shown is { } app)
        {
            Pages.Content = appPage;
            appPage.Follow(app, overview);
        }
        else
        {
            Pages.Content = android;
            android.Read();
        }
    }
}
