using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>A setting on the settings page: what it is, what it changes, and the control for it.</summary>
internal sealed partial class SettingRow : UserControl
{
    public SettingRow(string glyph, string name, FrameworkElement control)
    {
        InitializeComponent();
        Icon.Glyph = glyph;
        Title.Text = Texts.Get(name);
        Hint.Text = Texts.Get(name + "Hint");
        Place.Content = control;
        AutomationProperties.SetName(control, Title.Text);
        AutomationProperties.SetHelpText(control, Hint.Text);
    }
}
