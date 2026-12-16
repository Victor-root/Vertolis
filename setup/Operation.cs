using System.Text.Json.Nodes;

namespace Vertolis.Setup;

/// <summary>What the window is open for.</summary>
internal abstract record Operation;

internal sealed record Installation(string File) : Operation;

internal sealed record Uninstallation(string Package) : Operation;

/// <summary>What Android found in a file.</summary>
internal sealed record PackageDetails(
    string Package,
    string Label,
    string Version,
    string? InstalledVersion,
    IReadOnlyList<string> Permissions,
    string? Problem,
    byte[] Icon)
{
    public static PackageDetails From(JsonNode details) => new(
        (string)details["package"]!,
        (string)details["label"]!,
        (string)details["version"]!,
        (string?)details["installed_version"],
        [.. details["permissions"]!.AsArray().Select(permission => (string)permission!)],
        (string?)details["problem"],
        // The last picture is the largest one.
        Convert.FromBase64String((string)details["icons"]!.AsArray()[^1]!));
}
