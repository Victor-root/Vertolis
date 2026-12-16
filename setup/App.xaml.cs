using Microsoft.UI.Xaml;

namespace Vertolis.Setup;

public partial class App : Application
{
    private const string UninstallOption = "--uninstall";

    private Window? window;

    public App() => InitializeComponent();

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        var arguments = Environment.GetCommandLineArgs()[1..];
        Operation? operation = arguments switch
        {
            [UninstallOption, var package] => new Uninstallation(package),
            [var file] => new Installation(Path.GetFullPath(file)),
            _ => null,
        };
        if (operation is null)
        {
            window = new MainWindow();
            window.Activate();
        }
        else
        {
            var setup = new SetupWindow(operation);
            window = setup;
            setup.Activate();
            setup.Start();
        }
    }
}
