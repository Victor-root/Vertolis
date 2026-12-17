using System.Text.Json;
using System.Text.Json.Nodes;

namespace Vertolis.Setup;

/// <summary>What must be known before any window opens, too early to ask the background program.</summary>
internal static class SavedSettings
{
    public static bool FollowsWindowsColor()
    {
        var data = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        try
        {
            var settings = JsonNode.Parse(File.ReadAllText(Path.Combine(data, "Vertolis", "settings.json")));
            return (bool?)settings?["follow_windows_color"] ?? false;
        }
        catch (Exception e) when (e is IOException or JsonException or InvalidOperationException)
        {
            return false;
        }
    }
}
