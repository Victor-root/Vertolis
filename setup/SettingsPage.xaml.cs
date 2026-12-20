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
    private RowGroup group = new();

    /// <param name="useWindowsColor">Changes the colors of the window at once.</param>
    public SettingsPage(Action<bool> useWindowsColor)
    {
        InitializeComponent();
        Title.Text = Texts.Get("Settings");
        Failure.Title = Texts.Get("SettingsFailed");

        AddSection("SettingsLook");
        AddSwitch("", "FollowWindowsColor", "follow_windows_color", useWindowsColor);
        AddSwitch("\uE8EA", "PhoneFrame", "phone_frame");
        AddSwitch("\uE722", "PhoneCamera", "phone_camera");

        AddSection("SettingsApps");
        AddChoice("", "OpenIn", "open_in",
        [
            new Choice("phone", Texts.Get("OpenIn_phone")),
            new Choice("window", Texts.Get("OpenIn_window")),
        ]);
        AddChoice("", "WindowSize", "window_size", Format.WindowSizes());
        AddSwitch("", "FrameCounter", "frame_counter");
        AddSwitch("\uEA8F", "Notifications", "notifications");
        AddSwitch("\uE8C8", "SharedClipboard", "shared_clipboard");

        AddSection("SettingsMouse");
        AddSwitch("\uE962", "MouseAsPhoneButtons", "mouse_as_phone_buttons");
        AddSwitch("", "DragScrolls", "drag_scrolls");

        AddSection("SettingsAndroid");
        var idleTime = new ChoiceList(
            IdleMinutes.Select(minutes => new Choice(minutes, Minutes(minutes))), Saver("idle_minutes"));
        AddSwitch("", "KeepRunning", "keep_running", keep => idleTime.Control.IsEnabled = !keep);
        AddChoice("", "IdleTime", "idle_minutes", idleTime, Minutes);
        AddChoice(
            "",
            "Memory",
            "memory_mib",
            new ChoiceList(MemoryMib.Select(mib => new Choice(mib, Gigabytes(mib))), Saver("memory_mib")),
            Gigabytes);
        AddDownload("\uF2B7", "ArmApps", "translator", "arm_apps", DownloadQuestions.TranslatorOnAsync, DownloadQuestions.TranslatorOffAsync);
        AddDownload("\uE753", "MicroG", "microg", "microg", DownloadQuestions.MicroGOnAsync, null);
        AddSwitch("\uE72E", "Root", "root");

        AddSection("SettingsNetwork");
        AddChoice(
            "\uE774",
            "SharedNetwork",
            "shared_network",
            new ChoiceList(
                [
                    new Choice(false, Texts.Get("SharedNetwork_False")),
                    new Choice(true, Texts.Get("SharedNetwork_True")),
                ],
                ShareNetwork));

        AddSection("SettingsDevelopers");
        AddSwitch("\uE943", "Adb", "adb");
        var battery = new BatterySetting(Saver("simulated_battery"));
        updates.Add(settings => battery.Show(settings["simulated_battery"]));
        foreach (var row in battery.Rows)
        {
            group.Add(row);
        }
    }

    public async void Read()
    {
        try
        {
            var settings = await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "settings" });
            updates.ForEach(update => update(settings!));
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
        }
    }

    public void ShowVersion(string version) => Version.Text = "Vertolis " + version;

    private static string Minutes(JsonNode? minutes) => Texts.Get("Minutes", (int)minutes!);

    private static string Gigabytes(JsonNode? mib) => Texts.Get("Gigabytes", (int)mib! / MibPerGigabyte);

    private Action<JsonNode?> Saver(string name) => async value =>
    {
        try
        {
            await BackgroundProgram.ChangeSettingAsync(name, value);
            Failure.IsOpen = false;
        }
        catch (Exception e)
        {
            ShowFailure(e);
            Read();
        }
    };

    /// <summary>The devices of the network reach Android only through the firewall of Windows.</summary>
    private async void ShareNetwork(JsonNode? isShared)
    {
        try
        {
            if ((bool)isShared!)
            {
                await Firewall.OpenAsync();
            }
            Saver("shared_network")(isShared);
        }
        catch (Exception e)
        {
            ShowFailure(e);
            Read();
        }
    }

    private void ShowFailure(Exception e)
    {
        Failure.Message = e.Message;
        Failure.IsOpen = true;
    }

    private void AddSection(string name)
    {
        Rows.Children.Add(new TextBlock
        {
            Text = Texts.Get(name),
            Style = (Style)Application.Current.Resources["SectionTitleStyle"],
        });
        group = new RowGroup();
        Rows.Children.Add(group);
    }

    /// <param name="apply">What also follows the setting in this window.</param>
    private void AddSwitch(string glyph, string text, string name, Action<bool>? apply = null)
    {
        var save = Saver(name);
        var control = new Switch(isOn =>
        {
            apply?.Invoke(isOn);
            save(isOn);
        });
        updates.Add(settings =>
        {
            var isOn = (bool)settings[name]!;
            control.Show(isOn);
            apply?.Invoke(isOn);
        });
        group.Add(new SettingRow(glyph, text, control.Control));
    }

    private void AddDownload(
        string glyph,
        string text,
        string download,
        string name,
        Func<XamlRoot, Task<bool>> confirmOn,
        Func<XamlRoot, Task<bool>>? confirmOff)
    {
        var control = new DownloadSwitch(
            download, Texts.Get(text), confirmOn, confirmOff, isOn => Saver(name)(isOn), ShowFailure);
        updates.Add(settings => control.Show((bool)settings[name]!));
        group.Add(new SettingRow(glyph, text, control.Control));
    }

    private void AddChoice(string glyph, string text, string name, IEnumerable<Choice> choices) =>
        AddChoice(glyph, text, name, new ChoiceList(choices, Saver(name)));

    private void AddChoice(
        string glyph, string text, string name, ChoiceList control, Func<JsonNode?, string>? describe = null)
    {
        updates.Add(settings => control.Show(settings[name], describe));
        group.Add(new SettingRow(glyph, text, control.Control));
    }
}
