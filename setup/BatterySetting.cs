using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>What the battery of Android shows, for developers. Null in the settings for the real one.</summary>
internal sealed class BatterySetting
{
    private const int DefaultLevel = 50;
    private static readonly TimeSpan SavePause = TimeSpan.FromMilliseconds(300);

    private readonly Action<JsonNode?> save;
    private readonly Switch simulated;
    private readonly Switch plugged;
    private readonly Slider level = new()
    {
        Width = 200,
        Minimum = 0,
        Maximum = 100,
        StepFrequency = 1,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly TextBlock percentage = new()
    {
        MinWidth = 44,
        TextAlignment = TextAlignment.Right,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly DispatcherTimer pause = new() { Interval = SavePause };
    private bool isShowing;

    public BatterySetting(Action<JsonNode?> save)
    {
        this.save = save;
        simulated = new Switch(_ => Changed());
        plugged = new Switch(_ => Changed());
        level.ValueChanged += (_, _) =>
        {
            percentage.Text = Texts.Get("Percent", (int)level.Value);
            if (!isShowing)
            {
                // A slider moves through many values, only the last one is saved.
                pause.Stop();
                pause.Start();
            }
        };
        pause.Tick += (_, _) =>
        {
            pause.Stop();
            Changed();
        };
        var levelControl = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        levelControl.Children.Add(level);
        levelControl.Children.Add(percentage);
        Rows =
        [
            new SettingRow("", "SimulatedBattery", simulated.Control),
            new SettingRow("\uE855", Texts.Get("BatteryLevel"), null, levelControl),
            new SettingRow("", Texts.Get("BatteryPlugged"), null, plugged.Control),
        ];
        Show(null);
    }

    public IReadOnlyList<SettingRow> Rows { get; }

    public void Show(JsonNode? battery)
    {
        isShowing = true;
        simulated.Show(battery is not null);
        level.Value = (int?)battery?["level"] ?? DefaultLevel;
        plugged.Show((bool?)battery?["plugged"] ?? false);
        isShowing = false;
        Enable();
    }

    private void Changed()
    {
        Enable();
        save(simulated.Control.IsOn
            ? new JsonObject { ["level"] = (int)level.Value, ["plugged"] = plugged.Control.IsOn }
            : null);
    }

    private void Enable() => level.IsEnabled = plugged.Control.IsEnabled = simulated.Control.IsOn;
}
