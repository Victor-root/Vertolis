using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>Rows that belong together, in one card with a thin line between them.</summary>
internal sealed partial class RowGroup : Grid
{
    private readonly StackPanel rows = new();

    public RowGroup()
    {
        Style = (Style)Application.Current.Resources["CardStyle"];
        Children.Add(rows);
    }

    public void Add(SettingRow row)
    {
        row.HasLine = rows.Children.Count > 0;
        rows.Children.Add(row);
    }
}
