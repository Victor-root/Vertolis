using Microsoft.UI.Xaml;
using Windows.UI;
using Windows.UI.ViewManagement;

namespace Vertolis.Setup;

/// <summary>The color of the buttons: the green of Vertolis, or the one that the user chose in Windows.</summary>
internal static class Accent
{
    private static readonly UISettings Windows = new();

    /// <summary>Each shade with the name that the controls know it by.</summary>
    private static readonly (string Name, UIColorType Type, Color Green)[] Shades =
    [
        ("SystemAccentColor", UIColorType.Accent, Rgb(0x12915F)),
        ("SystemAccentColorLight1", UIColorType.AccentLight1, Rgb(0x3FC58B)),
        ("SystemAccentColorLight2", UIColorType.AccentLight2, Rgb(0x6FE3A4)),
        ("SystemAccentColorLight3", UIColorType.AccentLight3, Rgb(0xA2F2C6)),
        ("SystemAccentColorDark1", UIColorType.AccentDark1, Rgb(0x0A7A50)),
        ("SystemAccentColorDark2", UIColorType.AccentDark2, Rgb(0x086442)),
        ("SystemAccentColorDark3", UIColorType.AccentDark3, Rgb(0x05482F)),
    ];

    private static bool? followsWindows;

    /// <summary>Must be called before the first window opens, and then with the content of a window.</summary>
    public static void Use(bool followWindows, FrameworkElement? root = null)
    {
        if (followsWindows == followWindows)
        {
            return;
        }
        followsWindows = followWindows;
        foreach (var (name, type, green) in Shades)
        {
            Application.Current.Resources[name] = followWindows ? Windows.GetColorValue(type) : green;
        }
        if (root is not null)
        {
            // The controls look for their colors again only when their theme changes.
            root.RequestedTheme = root.ActualTheme == ElementTheme.Dark ? ElementTheme.Light : ElementTheme.Dark;
            root.RequestedTheme = ElementTheme.Default;
        }
    }

    private static Color Rgb(int color) => Color.FromArgb(0xFF, (byte)(color >> 16), (byte)(color >> 8), (byte)color);
}
