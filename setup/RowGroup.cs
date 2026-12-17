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

    public int Count => rows.Children.Count;

    public void Add(SettingRow row)
    {
        row.HasLine = Count > 0;
        rows.Children.Add(row);
    }

    public void Clear() => rows.Children.Clear();
}
