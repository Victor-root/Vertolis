using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace Vertolis.Setup;

/// <summary>Places its children one after the other, on as many rows as it takes.</summary>
internal sealed partial class WrapPanel : Panel
{
    public double Spacing { get; set; }

    protected override Size MeasureOverride(Size available)
    {
        foreach (var child in Children)
        {
            child.Measure(available);
        }
        return Place(available.Width, (_, _) => { });
    }

    protected override Size ArrangeOverride(Size final)
    {
        Place(final.Width, (child, position) => child.Arrange(new Rect(position, child.DesiredSize)));
        return final;
    }

    private Size Place(double width, Action<UIElement, Point> place)
    {
        double x = 0, y = 0, rowHeight = 0, widest = 0;
        foreach (var child in Children)
        {
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > width)
            {
                x = 0;
                y += rowHeight + Spacing;
                rowHeight = 0;
            }
            place(child, new Point(x, y));
            widest = Math.Max(widest, x + size.Width);
            x += size.Width + Spacing;
            rowHeight = Math.Max(rowHeight, size.Height);
        }
        return new Size(widest, y + rowHeight);
    }
}
