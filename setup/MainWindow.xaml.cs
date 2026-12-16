using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>The window of Vertolis itself: its settings and its journal.</summary>
internal sealed partial class MainWindow : Window
{
    private const int WidthInPixels = 1160;
    private const int HeightInPixels = 760;

    private readonly SettingsPage settings = new();
    private readonly JournalPage journal = new();

    public MainWindow()
    {
        InitializeComponent();
        WindowFrame.Apply(this, Root, Header, "Vertolis");
        WindowFrame.Center(this, WidthInPixels, HeightInPixels);
        SettingsItem.Content = Texts.Get("Settings");
        JournalItem.Content = Texts.Get("Journal");
        Pages.SelectedItem = SettingsItem;
        Closed += (_, _) => journal.Pause();
    }

    private void OnPageSelected(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (ReferenceEquals(args.SelectedItem, JournalItem))
        {
            Pages.Content = journal;
            journal.Follow();
        }
        else
        {
            journal.Pause();
            Pages.Content = settings;
            settings.Read();
        }
    }
}
