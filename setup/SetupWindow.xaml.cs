using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;

namespace Vertolis.Setup;

/// <summary>A window of its own for what Windows asks: a file opened in the Explorer, or an uninstallation.</summary>
internal sealed partial class SetupWindow : Window
{
    private const int WidthInPixels = 480;
    private const int HeightInPixels = 440;

    /// <summary>Nothing else refers to a window that is open.</summary>
    private static readonly List<SetupWindow> Windows = [];

    public static void Open(Operation operation)
    {
        var window = new SetupWindow(operation);
        Windows.Add(window);
        window.Closed += (_, _) => Windows.Remove(window);
        window.Activate();
        window.View.Start(operation);
    }

    private SetupWindow(Operation operation)
    {
        InitializeComponent();
        WindowFrame.Apply(this, Root, Header, Texts.Get(operation is Installation ? "InstallTitle" : "UninstallTitle"));
        View.Finished += Close;
        Place();
    }

    private void Place()
    {
        var presenter = OverlappedPresenter.Create();
        presenter.IsResizable = false;
        presenter.IsMaximizable = false;
        AppWindow.SetPresenter(presenter);
        WindowFrame.Center(this, WidthInPixels, HeightInPixels);
    }
}
