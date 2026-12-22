using System.Text.Json.Nodes;

namespace Vertolis.Setup;

/// <summary>What the background program knows, without starting Android for it.</summary>
internal sealed record Overview(
    string Version,
    bool IsRunning,
    bool IsStarting,
    bool IsStopping,
    bool IsPhoneOpen,
    bool IsPhoneHere,
    bool IsPhoneTurned,
    string? Front,
    TimeSpan? Recording,
    IReadOnlyList<InstalledApp> Apps)
{
    public static async Task<Overview> ReadAsync()
    {
        var answer = await BackgroundProgram.AskAsync(new JsonObject { ["type"] = "overview" })
            ?? throw new InvalidDataException("empty answer");
        return new Overview(
            (string)answer["version"]!,
            (bool)answer["running"]!,
            (bool)answer["starting"]!,
            (bool)answer["stopping"]!,
            (bool)answer["phone"]!,
            (bool?)answer["home"] ?? false,
            (bool?)answer["turned"] ?? false,
            (string?)answer["front"],
            (long?)answer["recording"] is { } seconds ? TimeSpan.FromSeconds(seconds) : null,
            [.. answer["apps"]!.AsArray().Select(app => InstalledApp.From(app!))]);
    }
}

/// <param name="Updated">Changes with each update, as the icon does.</param>
/// <param name="WindowSize">None of its own if null.</param>
/// <param name="Details">Nothing until Android has told them.</param>
internal sealed record InstalledApp(
    string Package,
    string Label,
    string Version,
    long Updated,
    string Icon,
    string? WindowSize,
    bool HasShortcut,
    AppDetails? Details)
{
    public static InstalledApp From(JsonNode app) => new(
        (string)app["package"]!,
        (string)app["label"]!,
        (string)app["version"]!,
        (long)app["updated"]!,
        (string)app["icon"]!,
        (string?)app["window_size"],
        (bool)app["shortcut"]!,
        app["details"] is { } details ? AppDetails.From(details) : null);
}

/// <param name="HasHighResolution">Gets more pixels than its window has.</param>
/// <param name="IsTranslated">Runs through the ARM translator.</param>
internal sealed record AppDetails(
    long Installed,
    long Updated,
    long AppSize,
    long DataSize,
    long CacheSize,
    bool HasHighResolution,
    bool IsTranslated,
    IReadOnlyList<Permission> Permissions)
{
    public long TotalSize => AppSize + DataSize + CacheSize;

    public static AppDetails From(JsonNode details) => new(
        (long)details["installed"]!,
        (long)details["updated"]!,
        (long)details["app_size"]!,
        (long)details["data_size"]!,
        (long)details["cache_size"]!,
        (bool?)details["high_resolution"] ?? false,
        (bool?)details["translated"] ?? false,
        [.. details["permissions"]!.AsArray().Select(permission => Permission.From(permission!))]);

    /// <summary>The permissions are compared one by one, unlike what a record does with a list.</summary>
    public bool Equals(AppDetails? other) =>
        other is not null
        && (Installed, Updated, AppSize, DataSize, CacheSize, HasHighResolution, IsTranslated)
            == (other.Installed, other.Updated, other.AppSize, other.DataSize, other.CacheSize,
                other.HasHighResolution, other.IsTranslated)
        && Permissions.SequenceEqual(other.Permissions);

    public override int GetHashCode() => HashCode.Combine(Installed, Updated, TotalSize);
}

/// <param name="Label">Given by Android, except for the few permissions that it has no word for.</param>
internal sealed record Permission(string Name, string? Label, bool IsGranted)
{
    private const string AndroidPrefix = "android.permission";

    /// <summary>Pictures for the usual groups and permissions, by the end of their name.</summary>
    private static readonly Dictionary<string, string> Glyphs = new()
    {
        ["ACTIVITY_RECOGNITION"] = "",
        ["CALENDAR"] = "",
        ["CALL_LOG"] = "",
        ["CAMERA"] = "",
        ["CONTACTS"] = "",
        ["LOCATION"] = "",
        ["MANAGE_EXTERNAL_STORAGE"] = "",
        ["MICROPHONE"] = "",
        ["NEARBY_DEVICES"] = "",
        ["NOTIFICATIONS"] = "",
        ["PHONE"] = "",
        ["READ_MEDIA_AURAL"] = "",
        ["READ_MEDIA_VISUAL"] = "",
        ["REQUEST_INSTALL_PACKAGES"] = "",
        ["SENSORS"] = "",
        ["SMS"] = "",
        ["STORAGE"] = "",
        ["SYSTEM_ALERT_WINDOW"] = "",
    };

    private string ShortName => Name.StartsWith(AndroidPrefix, StringComparison.Ordinal) ? Name[(Name.LastIndexOf('.') + 1)..] : "";

    public string Glyph => Glyphs.GetValueOrDefault(ShortName, "");

    public string Title => Label is { Length: > 0 } label
        ? char.ToUpper(label[0]) + label[1..]
        : Texts.Get("Permission_" + ShortName);

    public static Permission From(JsonNode permission) => new(
        (string)permission["name"]!,
        (string?)permission["label"],
        (bool)permission["granted"]!);
}
