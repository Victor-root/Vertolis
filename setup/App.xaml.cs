using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;

namespace Vertolis.Setup;

public partial class App : Application
{
    private const string MainWindowKey = "main";
    private const string UninstallOption = "--uninstall";

    private MainWindow? window;

    public App() => InitializeComponent();

    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
        Accent.Use(SavedSettings.FollowsWindowsColor());
        var arguments = Environment.GetCommandLineArgs()[1..];
        Operation? operation = arguments switch
        {
            [UninstallOption, var package] => new Uninstallation(package),
            [var file] => new Installation(Path.GetFullPath(file)),
            _ => null,
        };
        if (operation is null)
        {
            await OpenMainWindowAsync();
        }
        else
        {
            SetupWindow.Open(operation);
        }
    }

    /// <summary>There is only one, which comes back to the front.</summary>
    private async Task OpenMainWindowAsync()
    {
        var first = AppInstance.FindOrRegisterForKey(MainWindowKey);
        if (!first.IsCurrent)
        {
            User32.LetOthersComeInFront();
            await first.RedirectActivationToAsync(AppInstance.GetCurrent().GetActivatedEventArgs());
            Exit();
            return;
        }
        window = new MainWindow();
        first.Activated += (_, _) => window.DispatcherQueue.TryEnqueue(() => WindowFrame.BringToFront(window));
        window.Activate();
    }
}
