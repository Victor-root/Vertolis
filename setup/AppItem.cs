using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>An installed app in the list of the main window.</summary>
internal sealed class AppItem
{
    private readonly InfoBadge openBadge = new()
    {
        Width = 8,
        Height = 8,
        Style = (Style)Application.Current.Resources["AttentionDotInfoBadgeStyle"],
        Visibility = Visibility.Collapsed,
    };

    private long? iconOf;

    public AppItem(string package)
    {
        Entry = new NavigationViewItem { Tag = package, InfoBadge = openBadge };
    }

    public NavigationViewItem Entry { get; }

    public async Task ShowAsync(InstalledApp app, bool isOpen)
    {
        Entry.Content = app.Label;
        openBadge.Visibility = isOpen ? Visibility.Visible : Visibility.Collapsed;
        ToolTipService.SetToolTip(Entry, isOpen ? Texts.Get("AppIsOpen", app.Label) : app.Label);
        if (iconOf != app.Updated)
        {
            iconOf = app.Updated;
            Entry.Icon = new ImageIcon { Source = await IconFile.LoadAsync(app.Icon) };
        }
    }
}
