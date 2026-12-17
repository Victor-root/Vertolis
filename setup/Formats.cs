using System.Text.Json.Nodes;

namespace Vertolis.Setup;

/// <summary>A screen that Android can have.</summary>
/// <param name="Name">As the background program calls it.</param>
/// <param name="Width">As apps see it, like the height.</param>
internal sealed record Format(string Name, int Width, int Height)
{
    public static readonly IReadOnlyList<Format> All =
    [
        new("compact_phone", 360, 808),
        new("large_phone", 411, 915),
        new("foldable", 707, 823),
        new("small_tablet", 1007, 601),
        new("tablet", 1280, 800),
        new("tv", 1067, 600),
    ];

    public string Title => Texts.Get("Format_" + Name);

    /// <summary>A TV does not turn, as the background program knows too.</summary>
    public bool CanTurn => Name != "tv";

    /// <summary>Sideways, like a phone that the user turns.</summary>
    public Format Turned() => this with { Width = Height, Height = Width };

    public string Screen => Texts.Get("Screen_" + Name);

    /// <summary>The sizes that a window can open at, for a choice.</summary>
    public static IEnumerable<Choice> WindowSizes() =>
    [
        .. All.Select(format => new Choice(format.Name, Texts.Get("FormatWithSize", format.Title, Texts.Get("Inches_" + format.Name)))),
        new Choice("last", Texts.Get("LastSize")),
    ];
}

/// <summary>A value of a setting, with what the user reads.</summary>
internal sealed record Choice(JsonNode? Value, string Text);
