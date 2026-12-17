using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>Something to choose: what it is, what it changes, and the control for it.</summary>
internal sealed partial class SettingRow : UserControl
{
    private const double HeightWithoutHint = 52;

    public SettingRow(string glyph, string title, string? hint, FrameworkElement control)
    {
        InitializeComponent();
        Icon.Glyph = glyph;
        Title.Text = title;
        Hint.Text = hint ?? "";
        if (hint is null)
        {
            Hint.Visibility = Visibility.Collapsed;
            Root.MinHeight = HeightWithoutHint;
        }
        Place.Content = control;
        AutomationProperties.SetName(control, title);
        AutomationProperties.SetHelpText(control, Hint.Text);
    }

    /// <summary>With the texts that have this name, and the same one followed by Hint.</summary>
    public SettingRow(string glyph, string name, FrameworkElement control)
        : this(glyph, Texts.Get(name), Texts.Get(name + "Hint"), control)
    {
    }

    public bool HasLine
    {
        set => Root.BorderThickness = new Thickness(0, value ? 1 : 0, 0, 0);
    }
}
