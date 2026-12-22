using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>Everything about an installed app, and everything that can be done with it.</summary>
internal sealed partial class AppPage : Page
{
    private const double NarrowPage = 760;
    private const double RoomAboveActions = 18;

    private readonly ChoiceList windowSize;
    private readonly Switch highResolution;
    private readonly Switch shortcut;
    private InstalledApp? shown;
    /// <summary>What is shown may not be true any more, even if nothing seems to have changed.</summary>
    private bool isDoubtful;
    private string? iconOf;
    private bool opensInPhone = true;
    private bool isRunning;
    private readonly Func<Task> showHome;

    /// <param name="showHome">Shows the page of the phone, where the app then opens.</param>
    public AppPage(Func<Task> showHome)
    {
        InitializeComponent();
        this.showHome = showHome;
        Open.Content = Texts.Get("Open");
        OpenInPhone.Text = Texts.Get("InPhone");
        OpenInWindow.Text = Texts.Get("InWindow");
        AutomationProperties.SetName(OpenElsewhere, Texts.Get("ChooseWhere"));
        ToolTipService.SetToolTip(OpenElsewhere, Texts.Get("ChooseWhere"));
        Uninstall.Content = Texts.Get("Uninstall");
        SpaceTitle.Text = Texts.Get("SpaceUsed");
        NoDetails.Text = Texts.Get("NoDetails");
        DisplayTitle.Text = Texts.Get("Display");
        PermissionsTitle.Text = Texts.Get("AppPermissions");
        ForceStopText.Text = Texts.Get("ForceStop");
        ClearCacheText.Text = Texts.Get("ClearCache");
        ClearDataText.Text = Texts.Get("ClearData");

        windowSize = new ChoiceList(
            [
                new Choice(null, Texts.Get("UsualSize")),
                new Choice("like_phone", Texts.Get("LikePhone")),
                .. Format.WindowSizes(),
            ],
            size => ChangeApp("window_size", size));
        highResolution = new Switch(wanted =>
            Run("use_high_resolution", null, new JsonObject { ["wanted"] = wanted }));
        shortcut = new Switch(wanted => ChangeApp("shortcut", wanted));
        var display = new RowGroup();
        display.Add(new SettingRow("", "AppWindowSize", windowSize.Control));
        display.Add(new SettingRow("", "HighResolution", highResolution.Control));
        display.Add(new SettingRow("", "Shortcut", shortcut.Control));
        DisplayRows.Children.Add(display);

        SizeChanged += (_, args) =>
        {
            var isNarrow = args.NewSize.Width < NarrowPage;
            Heading.RowSpacing = isNarrow ? RoomAboveActions : 0;
            Grid.SetRow(Actions, isNarrow ? 1 : 0);
            Grid.SetColumn(Actions, isNarrow ? 0 : 2);
            Grid.SetColumnSpan(Actions, isNarrow ? 3 : 1);
            Grid.SetRow(Management, isNarrow ? 2 : 1);
            Grid.SetColumn(Management, isNarrow ? 0 : 1);
            Grid.SetColumnSpan(Management, isNarrow ? 3 : 2);
        };
    }

    /// <summary>Called once when the user opens the page of an app.</summary>
    public async void Follow(InstalledApp app, Overview overview)
    {
        shown = null;
        Notice.IsOpen = false;
        Scroller.ChangeView(null, 0, null, true);
        Show(app, overview);
        try
        {
            var settings = await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "settings" });
            opensInPhone = (string?)settings!["open_in"] == "phone";
            var (usual, other) = opensInPhone ? (OpenInPhone, OpenInWindow) : (OpenInWindow, OpenInPhone);
            usual.KeyboardAcceleratorTextOverride = Texts.Get("Usual");
            other.KeyboardAcceleratorTextOverride = "";
            // Starting Android only for fresh numbers would not be worth it.
            if (overview.IsRunning)
            {
                await AskAsync("refresh");
            }
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
    }

    public async void Show(InstalledApp app, Overview overview)
    {
        isRunning = overview.IsRunning;
        ForceStop.IsEnabled = isRunning;
        if (app == shown && !isDoubtful)
        {
            return;
        }
        var previous = isDoubtful ? null : shown;
        isDoubtful = false;
        shown = app;
        AppName.Text = app.Label;
        Version.Text = Texts.Get("Version", app.Version);
        PackageName.Text = app.Package;
        windowSize.Show(app.WindowSize);
        highResolution.Show(app.Details is { HasHighResolution: true });
        shortcut.Show(app.HasShortcut);
        NoDetails.Visibility = app.Details is null ? Visibility.Visible : Visibility.Collapsed;
        Space.Visibility = app.Details is null ? Visibility.Collapsed : Visibility.Visible;
        if (app.Details is { } details)
        {
            ShowSpace(details);
        }
        if (previous?.Package != app.Package
            || !(previous.Details?.Permissions ?? []).SequenceEqual(app.Details?.Permissions ?? []))
        {
            ShowPermissions(app.Details?.Permissions ?? []);
        }
        var wantedIcon = $"{app.Package}/{app.Updated}";
        if (iconOf != wantedIcon)
        {
            iconOf = wantedIcon;
            Icon.Source = await IconFile.LoadAsync(app.Icon);
        }
    }

    private void ShowSpace(AppDetails details)
    {
        Total.Text = Units.Size(details.TotalSize);
        Dates.Text = Texts.Get("AppDates", Units.Date(details.Installed), Units.Date(details.Updated));
        AppSize.Text = Texts.Get("AppPart", Units.Size(details.AppSize));
        DataSize.Text = Texts.Get("DataPart", Units.Size(details.DataSize));
        CacheSize.Text = Texts.Get("CachePart", Units.Size(details.CacheSize));
        AppPart.Width = Share(details.AppSize);
        DataPart.Width = Share(details.DataSize);
        CachePart.Width = Share(details.CacheSize);
    }

    private static GridLength Share(long size) => new(Math.Max(size, 1), GridUnitType.Star);

    private void ShowPermissions(IReadOnlyList<Permission> permissions)
    {
        PermissionSection.Visibility = permissions.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        PermissionRows.Children.Clear();
        var rows = new RowGroup();
        foreach (var permission in permissions)
        {
            var control = new Switch(granted => Run("allow", null, new JsonObject
            {
                ["permission"] = permission.Name,
                ["granted"] = granted,
            }));
            control.Show(permission.IsGranted);
            rows.Add(new SettingRow(permission.Glyph, permission.Title, null, control.Control));
        }
        PermissionRows.Children.Add(rows);
    }

    private void OnOpen(object sender, RoutedEventArgs e) => Launch(opensInPhone);

    private void OnOpenInPhone(object sender, RoutedEventArgs e) => Launch(true);

    private void OnOpenInWindow(object sender, RoutedEventArgs e) => Launch(false);

    private async void Launch(bool inPhone)
    {
        if (inPhone)
        {
            await showHome();
        }
        Run("launch", null, new JsonObject { ["place"] = inPhone ? "phone" : "window" });
    }

    private void OnForceStop(object sender, RoutedEventArgs e) => Run("force_stop", "IsStopped");

    private void OnClearCache(object sender, RoutedEventArgs e) => Run("clear_cache", "CacheIsEmpty");

    private async void OnClearData(object sender, RoutedEventArgs e)
    {
        if (await ConfirmAsync("ClearDataQuestion", "ClearDataWarning", "ClearData"))
        {
            Run("clear_data", "DataIsGone");
        }
    }

    private async void OnUninstall(object sender, RoutedEventArgs e)
    {
        if (await ConfirmAsync("UninstallAppQuestion", "DataIsLost", "Uninstall"))
        {
            Run("uninstall", null);
        }
    }

    private async Task<bool> ConfirmAsync(string question, string warning, string accept)
    {
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            Title = Texts.Get(question, shown!.Label),
            Content = Texts.Get(warning),
            PrimaryButtonText = Texts.Get(accept),
            CloseButtonText = Texts.Get("Cancel"),
            DefaultButton = ContentDialogButton.Close,
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    private async void ChangeApp(string name, JsonNode? value)
    {
        try
        {
            await AskAsync("change_app", new JsonObject { ["change"] = new JsonObject { [name] = value } });
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
    }

    /// <summary>Does something in Android, which may have to start first.</summary>
    private async void Run(string request, string? result, JsonObject? more = null)
    {
        Notice.IsOpen = false;
        SetBusy(true);
        var package = shown!.Package;
        try
        {
            await AskAsync(request, more);
            if (result is not null && shown?.Package == package)
            {
                Notice.Severity = InfoBarSeverity.Success;
                Notice.Title = "";
                Notice.Message = Texts.Get(result);
                Notice.IsOpen = true;
            }
        }
        catch (Exception e)
        {
            ShowFailure(e);
            isDoubtful = true;
        }
        SetBusy(false);
    }

    private void SetBusy(bool isBusy)
    {
        Activity.Visibility = isBusy ? Visibility.Visible : Visibility.Collapsed;
        Open.IsEnabled = OpenElsewhere.IsEnabled = Uninstall.IsEnabled = !isBusy;
        ClearCache.IsEnabled = ClearData.IsEnabled = PermissionSection.IsHitTestVisible = !isBusy;
        ForceStop.IsEnabled = !isBusy && isRunning;
        highResolution.Control.IsEnabled = !isBusy;
    }

    private Task AskAsync(string type, JsonObject? more = null)
    {
        var request = more ?? [];
        request["type"] = type;
        request["package"] = shown!.Package;
        return BackgroundProgram.AskAsync(request);
    }

    private void ShowFailure(Exception e)
    {
        Notice.Severity = InfoBarSeverity.Error;
        Notice.Title = Texts.Get("Failed");
        Notice.Message = e.Message;
        Notice.IsOpen = true;
    }
}
