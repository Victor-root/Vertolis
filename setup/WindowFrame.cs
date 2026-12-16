using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Graphics;
using Windows.UI;

namespace Vertolis.Setup;

/// <summary>What all the windows have in common: title bar, icon and place.</summary>
internal static class WindowFrame
{
    private const int DefaultDpi = 96;

    public static void Apply(Window window, FrameworkElement root, TitleBar header, string title)
    {
        window.Title = title;
        header.Title = title;
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(header);
        root.Loaded += (_, _) => ColorTitleButtons(window, root);
        root.ActualThemeChanged += (_, _) => ColorTitleButtons(window, root);
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Vertolis.ico"));
    }

    /// <summary>The size is the one at a scale of 100 %.</summary>
    public static void Center(Window window, int width, int height)
    {
        var scale = (double)Dpi.OfWindow(WinRT.Interop.WindowNative.GetWindowHandle(window)) / DefaultDpi;
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        window.AppWindow.ResizeClient(new SizeInt32(
            Math.Min((int)(width * scale), area.Width),
            Math.Min((int)(height * scale), area.Height)));
        window.AppWindow.Move(new PointInt32(
            area.X + (area.Width - window.AppWindow.Size.Width) / 2,
            area.Y + (area.Height - window.AppWindow.Size.Height) / 2));
    }

    /// <summary>
    /// Windows gives these buttons the colors of its own title bars, which can have the accent color.
    /// </summary>
    private static void ColorTitleButtons(Window window, FrameworkElement root)
    {
        var text = root.ActualTheme == ElementTheme.Dark ? Colors.White : Colors.Black;
        var bar = window.AppWindow.TitleBar;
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
}
