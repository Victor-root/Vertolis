using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.Win32;
using Windows.Graphics;
using Windows.Storage.Streams;
using Windows.UI;

namespace Vertolis.Setup;

internal sealed partial class MainWindow : Window
{
    private const int WidthInPixels = 480;
    private const int HeightInPixels = 440;
    private const int DefaultDpi = 96;
    private const string Uninstallers = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\Vertolis.";

    private readonly Operation operation;
    /// <summary>Completed by the two buttons, with whether the user agrees.</summary>
    private TaskCompletionSource<bool>? choice;

    public MainWindow(Operation operation)
    {
        this.operation = operation;
        InitializeComponent();
        Title = Texts.Get(operation is Installation ? "InstallTitle" : "UninstallTitle");
        Header.Title = Title;
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(Header);
        Root.Loaded += (_, _) => ColorTitleButtons();
        Root.ActualThemeChanged += (_, _) => ColorTitleButtons();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Vertolis.ico"));
        Place();
    }

    public async void Start()
    {
        try
        {
            await (operation switch
            {
                Installation installation => InstallAsync(installation.File),
                Uninstallation uninstallation => UninstallAsync(uninstallation.Package),
                _ => throw new InvalidOperationException(),
            });
        }
        catch (Exception e)
        {
            ShowNotice(InfoBarSeverity.Error, Texts.Get("Failed"), e.Message);
            await AskAsync(null, "Close");
        }
        Close();
    }

    private async Task InstallAsync(string file)
    {
        AppName.Text = Path.GetFileName(file);
        ShowActivity("StartingAndroid");
        ShowButtons(null, "Cancel");

        await using var background = await Background.ConnectAsync();
        await background.SendAsync(new JsonObject { ["type"] = "install", ["path"] = file });
        var details = await ReadDetailsAsync(background);
        await ShowDetailsAsync(details);

        if (details.Problem is { } problem)
        {
            ShowNotice(InfoBarSeverity.Warning, Texts.Get("CannotInstall"), Texts.Get($"Problem_{problem}"));
            await background.SendAsync("cancel");
            await AskAsync(null, "Close");
            return;
        }
        var accept = details.InstalledVersion switch
        {
            null => "Install",
            var installed when installed == details.Version => "Reinstall",
            _ => "Update",
        };
        if (!await AskAsync(accept, "Cancel"))
        {
            await background.SendAsync("cancel");
            return;
        }

        Permissions.Visibility = Visibility.Collapsed;
        ShowActivity("Installing");
        ShowButtons(null, null);
        await background.SendAsync("install");
        await ReadResultAsync(background);

        Activity.Visibility = Visibility.Collapsed;
        ShowNotice(InfoBarSeverity.Success, Texts.Get("Installed"), Texts.Get("InStartMenu"));
        if (await AskAsync("Open", "Close"))
        {
            Background.Launch(details.Package);
        }
    }

    private async Task UninstallAsync(string package)
    {
        using (var entry = Registry.CurrentUser.OpenSubKey(Uninstallers + package))
        {
            AppName.Text = entry?.GetValue("DisplayName") as string ?? package;
            AppVersion.Text = Texts.Get("Version", entry?.GetValue("DisplayVersion") as string ?? "");
            if (entry?.GetValue("DisplayIcon") is string icon && File.Exists(icon))
            {
                await ShowIconAsync(IconFile.LargestPicture(await File.ReadAllBytesAsync(icon)));
            }
        }
        ShowNotice(InfoBarSeverity.Warning, Texts.Get("UninstallQuestion"), Texts.Get("DataIsLost"));
        if (!await AskAsync("Uninstall", "Cancel"))
        {
            return;
        }

        Notice.IsOpen = false;
        ShowActivity("Uninstalling");
        ShowButtons(null, null);
        await using var background = await Background.ConnectAsync();
        await background.SendAsync(new JsonObject { ["type"] = "uninstall", ["package"] = package });
        await ReadResultAsync(background);
    }

    private async Task<PackageDetails> ReadDetailsAsync(Background background)
    {
        while (true)
        {
            var reply = await background.ReceiveAsync();
            if (reply["progress"] is { } progress)
            {
                ShowActivity("ReadingFile");
                ActivityProgress.IsIndeterminate = false;
                ActivityProgress.Value = (double)progress;
            }
            else if (reply["package"] is { } package)
            {
                return PackageDetails.From(package);
            }
            else
            {
                ThrowIfError(reply);
            }
        }
    }

    private static async Task ReadResultAsync(Background background) =>
        ThrowIfError(await background.ReceiveAsync());

    private static void ThrowIfError(JsonObject reply)
    {
        if ((string?)reply["error"] is { } error)
        {
            throw new InvalidOperationException(error);
        }
    }

    private async Task ShowDetailsAsync(PackageDetails details)
    {
        Activity.Visibility = Visibility.Collapsed;
        AppName.Text = details.Label;
        AppVersion.Text = details.InstalledVersion switch
        {
            null => Texts.Get("Version", details.Version),
            var installed when installed == details.Version => Texts.Get("SameVersion", installed),
            var installed => Texts.Get("VersionChange", installed, details.Version),
        };

        await ShowIconAsync(details.Icon);

        if (details.Permissions.Count == 0 || details.Problem is not null)
        {
            return;
        }
        Permissions.Header = Texts.Get("Permissions", details.Permissions.Count);
        foreach (var permission in details.Permissions)
        {
            PermissionList.Children.Add(new TextBlock
            {
                Text = char.ToUpper(permission[0]) + permission[1..],
                TextWrapping = TextWrapping.Wrap,
            });
        }
        Permissions.Visibility = Visibility.Visible;
    }

    private async Task ShowIconAsync(byte[] png)
    {
        using var stream = new InMemoryRandomAccessStream();
        await stream.WriteAsync(png.AsBuffer());
        stream.Seek(0);
        var picture = new BitmapImage();
        await picture.SetSourceAsync(stream);
        Icon.Source = picture;
        IconPlaceholder.Visibility = Visibility.Collapsed;
    }

    private void ShowActivity(string text)
    {
        ActivityText.Text = Texts.Get(text);
        ActivityProgress.IsIndeterminate = true;
        Activity.Visibility = Visibility.Visible;
    }

    private void ShowNotice(InfoBarSeverity severity, string title, string message)
    {
        Activity.Visibility = Visibility.Collapsed;
        Notice.Severity = severity;
        Notice.Title = title;
        Notice.Message = message;
        Notice.IsOpen = true;
    }

    private Task<bool> AskAsync(string? accept, string dismiss)
    {
        ShowButtons(accept, dismiss);
        choice = new TaskCompletionSource<bool>();
        return choice.Task;
    }

    /// <summary>A missing text hides the first button and disables the second one.</summary>
    private void ShowButtons(string? accept, string? dismiss)
    {
        Accept.Visibility = accept is null ? Visibility.Collapsed : Visibility.Visible;
        Accept.Content = accept is null ? null : Texts.Get(accept);
        Dismiss.IsEnabled = dismiss is not null;
        Dismiss.Content = Texts.Get(dismiss ?? "Cancel");
        (accept is null ? Dismiss : Accept).Focus(FocusState.Programmatic);
    }

    private void OnAccept(object sender, RoutedEventArgs e) => choice?.TrySetResult(true);

    private void OnDismiss(object sender, RoutedEventArgs e)
    {
        // Before any question, there is only work that can be given up.
        if (choice?.TrySetResult(false) is not true)
        {
            Close();
        }
    }

    /// <summary>
    /// Windows gives these buttons the colors of its own title bars, which can have the accent color.
    /// </summary>
    private void ColorTitleButtons()
    {
        var text = Root.ActualTheme == ElementTheme.Dark ? Colors.White : Colors.Black;
        var bar = AppWindow.TitleBar;
        bar.ButtonBackgroundColor = Colors.Transparent;
        bar.ButtonInactiveBackgroundColor = Colors.Transparent;
        bar.ButtonHoverBackgroundColor = WithOpacity(text, 0x10);
        bar.ButtonPressedBackgroundColor = WithOpacity(text, 0x0A);
        bar.ButtonForegroundColor = text;
        bar.ButtonHoverForegroundColor = text;
        bar.ButtonPressedForegroundColor = WithOpacity(text, 0xA0);
        bar.ButtonInactiveForegroundColor = WithOpacity(text, 0x70);
    }

    private static Color WithOpacity(Color color, byte opacity) =>
        Color.FromArgb(opacity, color.R, color.G, color.B);

    private void Place()
    {
        var presenter = OverlappedPresenter.Create();
        presenter.IsResizable = false;
        presenter.IsMaximizable = false;
        AppWindow.SetPresenter(presenter);
        var scale = (double)Dpi.OfWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / DefaultDpi;
        var size = new SizeInt32((int)(WidthInPixels * scale), (int)(HeightInPixels * scale));
        AppWindow.ResizeClient(size);
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        AppWindow.Move(new PointInt32(
            area.X + (area.Width - AppWindow.Size.Width) / 2,
            area.Y + (area.Height - AppWindow.Size.Height) / 2));
    }
}
