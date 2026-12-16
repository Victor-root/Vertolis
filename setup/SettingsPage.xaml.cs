using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Vertolis.Setup;

/// <summary>The choices of the user. Each one is saved as soon as it is made.</summary>
internal sealed partial class SettingsPage : Page
{
    private const int MibPerGigabyte = 1024;
    private static readonly int[] IdleMinutes = [2, 5, 10, 30, 60];
    private static readonly int[] MemoryMib = [2048, 3072, 4096, 6144, 8192];

    /// <summary>Show the settings that were read, without saving them again.</summary>
    private readonly List<Action<JsonNode>> updates = [];
    private bool isShowing;

    public SettingsPage()
    {
        InitializeComponent();
        Title.Text = Texts.Get("Settings");
        Failure.Title = Texts.Get("SettingsFailed");

        AddSection("SettingsMouse");
        AddSwitch("", "RightClickGoesBack", "right_click_goes_back");
        AddSwitch("", "DragScrolls", "drag_scrolls");
        AddSection("SettingsAndroid");
        var keepRunning = AddSwitch("", "KeepRunning", "keep_running");
        var idleTime = AddChoice(
            "", "IdleTime", "idle_minutes", IdleMinutes, minutes => Texts.Get("Minutes", minutes));
        keepRunning.Toggled += (_, _) => idleTime.IsEnabled = !keepRunning.IsOn;
        AddChoice(
            "", "Memory", "memory_mib", MemoryMib, mib => Texts.Get("Gigabytes", mib / MibPerGigabyte));
    }

    public async void Read()
    {
        try
        {
            var settings = await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "settings" });
            isShowing = true;
            updates.ForEach(update => update(settings!));
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
        finally
        {
            isShowing = false;
        }
    }

    private async void Save(string name, JsonNode value)
    {
        if (isShowing)
        {
            return;
        }
        try
        {
            await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "change_settings", [name] = value });
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
    }

    private void ShowFailure(Exception e)
    {
        Failure.Message = e.Message;
        Failure.IsOpen = true;
    }

    private void AddSection(string name) => Rows.Children.Add(new TextBlock
    {
        Text = Texts.Get(name),
        Margin = new Thickness(0, Rows.Children.Count == 0 ? 0 : 20, 0, 4),
        Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
    });

    private ToggleSwitch AddSwitch(string glyph, string text, string name)
    {
        var control = new ToggleSwitch
        {
            MinWidth = 0,
            OnContent = "",
            OffContent = "",
            // The room that the control keeps for its text.
            Margin = new Thickness(0, 0, -12, 0),
        };
        control.Toggled += (_, _) => Save(name, control.IsOn);
        updates.Add(settings => control.IsOn = (bool)settings[name]!);
        Rows.Children.Add(new SettingRow(glyph, text, control));
        return control;
    }

    private ComboBox AddChoice(string glyph, string text, string name, int[] values, Func<int, string> describe)
    {
        // A value that was written by hand in the file stays available.
        List<int> offered = [.. values];
        var control = new ComboBox { MinWidth = 112 };
        offered.ForEach(value => control.Items.Add(describe(value)));
        control.SelectionChanged += (_, _) => Save(name, offered[control.SelectedIndex]);
        updates.Add(settings =>
        {
            var value = (int)settings[name]!;
            if (!offered.Contains(value))
            {
                offered.Add(value);
                control.Items.Add(describe(value));
            }
            control.SelectedIndex = offered.IndexOf(value);
        });
        Rows.Children.Add(new SettingRow(glyph, text, control));
        return control;
    }
}
