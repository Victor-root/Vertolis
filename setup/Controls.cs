using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>A switch that tells only what the user changes.</summary>
internal sealed class Switch
{
    private bool isShowing;

    public Switch(Action<bool> changed)
    {
        Control.Toggled += (_, _) =>
        {
            if (!isShowing)
            {
                changed(Control.IsOn);
            }
        };
    }

    public ToggleSwitch Control { get; } = new()
    {
        MinWidth = 0,
        OnContent = "",
        OffContent = "",
        // The room that the control keeps for its text.
        Margin = new Thickness(0, 0, -12, 0),
    };

    public void Show(bool isOn)
    {
        isShowing = true;
        Control.IsOn = isOn;
        isShowing = false;
    }
}

/// <summary>A list that tells only what the user chooses.</summary>
internal sealed class ChoiceList
{
    private readonly List<Choice> choices;
    private bool isShowing;

    public ChoiceList(IEnumerable<Choice> offered, Action<JsonNode?> changed)
    {
        choices = [.. offered];
        choices.ForEach(choice => Control.Items.Add(choice.Text));
        Control.SelectionChanged += (_, _) =>
        {
            if (!isShowing && Control.SelectedIndex >= 0)
            {
                changed(choices[Control.SelectedIndex].Value?.DeepClone());
            }
        };
    }

    public ComboBox Control { get; } = new() { MinWidth = 112 };

    /// <summary>A value that was written by hand in the file stays available.</summary>
    public void Show(JsonNode? value, Func<JsonNode?, string>? describe = null)
    {
        var index = choices.FindIndex(choice => JsonNode.DeepEquals(choice.Value, value));
        isShowing = true;
        if (index < 0)
        {
            index = choices.Count;
            var text = describe?.Invoke(value) ?? value?.ToString() ?? "";
            choices.Add(new Choice(value?.DeepClone(), text));
            Control.Items.Add(text);
        }
        Control.SelectedIndex = index;
        isShowing = false;
    }
}
