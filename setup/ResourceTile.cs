using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;

namespace Vertolis.Setup;

/// <summary>One resource with its last minute drawn beside it, as the task manager of Windows does.</summary>
internal sealed class ResourceTile
{
    /// <summary>One value each second.</summary>
    private const int Seconds = 60;
    private const double GraphWidth = 64;
    private const double GraphHeight = 46;
    private const byte FillOpacity = 0x40;

    private readonly Queue<double> values = new();
    private readonly Polygon area = new();
    private readonly Polyline line = new() { StrokeThickness = 1 };
    private readonly TextBlock value = new()
    {
        Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
        TextTrimming = TextTrimming.CharacterEllipsis,
    };
    private readonly TextBlock detail = new()
    {
        Style = (Style)Application.Current.Resources["HintStyle"],
        TextWrapping = TextWrapping.NoWrap,
        TextTrimming = TextTrimming.CharacterEllipsis,
    };
    /// <summary>The top of the graph, or the least that it shows when it follows the largest value.</summary>
    private readonly double top;
    private readonly bool isFixed;

    /// <param name="isFixed">Whether the top stays, or rises with the largest value of the minute.</param>
    public ResourceTile(string title, Color color, double top, bool isFixed)
    {
        this.top = top;
        this.isFixed = isFixed;
        area.Fill = new SolidColorBrush(Color.FromArgb(FillOpacity, color.R, color.G, color.B));
        line.Stroke = new SolidColorBrush(color);
        var graph = new Canvas { Width = GraphWidth, Height = GraphHeight, Children = { area, line } };
        var frame = new Border
        {
            BorderBrush = new SolidColorBrush(color),
            BorderThickness = new Thickness(1),
            VerticalAlignment = VerticalAlignment.Center,
            Child = graph,
        };
        var texts = new StackPanel
        {
            VerticalAlignment = VerticalAlignment.Center,
            Spacing = 1,
            Children = { new TextBlock { Text = title }, value, detail },
        };
        Grid.SetColumn(texts, 1);
        Control = new Grid
        {
            Padding = new Thickness(12, 10, 12, 10),
            ColumnSpacing = 12,
            Style = (Style)Application.Current.Resources["CardStyle"],
            ColumnDefinitions = { new ColumnDefinition { Width = GridLength.Auto }, new ColumnDefinition() },
            Children = { frame, texts },
        };
        graph.Clip = new RectangleGeometry { Rect = new Rect(0, 0, GraphWidth, GraphHeight) };
    }

    public Grid Control { get; }

    public void Show(double amount, string text, string details)
    {
        values.Enqueue(amount);
        while (values.Count > Seconds)
        {
            values.Dequeue();
        }
        value.Text = text;
        detail.Text = details;
        Draw();
    }

    /// <summary>A minute without values, after Android stopped.</summary>
    public void Clear()
    {
        values.Clear();
        Draw();
    }

    private void Draw()
    {
        // A few bytes would otherwise fill the graph, as the task manager of Windows avoids too.
        var highest = isFixed ? top : Math.Max(values.DefaultIfEmpty().Max(), top);
        var step = GraphWidth / (Seconds - 1);
        // The newest value is on the right, as time goes from left to right.
        var start = (Seconds - values.Count) * step;
        var points = new PointCollection();
        foreach (var (index, amount) in values.Index())
        {
            points.Add(new Point(start + index * step, GraphHeight - Math.Min(amount / highest, 1) * GraphHeight));
        }
        line.Points = points;
        var outline = new PointCollection();
        if (points.Count > 0)
        {
            outline.Add(new Point(points[0].X, GraphHeight));
            foreach (var point in points)
            {
                outline.Add(point);
            }
            outline.Add(new Point(points[^1].X, GraphHeight));
        }
        area.Points = outline;
    }
}
