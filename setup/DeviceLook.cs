using Windows.Foundation;

namespace Vertolis.Setup;

/// <summary>How the device of a format looks, in parts of the short side of its screen.</summary>
/// <param name="Official">The picture of the real device, when one has exactly the shape of the screen.</param>
internal sealed record DeviceLook(
    double Bezel,
    double Radius,
    bool HasBezelCamera,
    bool HasKeys,
    OfficialFrame? Official = null)
{
    private static readonly DeviceLook Phone = new(0.028, 0.1, false, true);
    private static readonly DeviceLook Foldable = new(0.022, 0.045, false, true);
    private static readonly DeviceLook Tablet = new(0.045, 0.03, true, false);
    private static readonly DeviceLook Tv = new(0.012, 0.008, false, false);

    public static DeviceLook Of(string format) => format switch
    {
        "compact_phone" => Phone with { Official = OfficialFrame.Phone },
        "large_phone" => Phone with { Official = OfficialFrame.LargePhone },
        "foldable" => Foldable,
        "small_tablet" => Tablet,
        "tablet" => Tablet with { Official = OfficialFrame.Tablet },
        "tv" => Tv with { Official = OfficialFrame.Tv },
        _ => Phone,
    };
}

/// <summary>A device as Android Studio draws it, see Assets/Frames/NOTICE.txt. In pixels of its picture.</summary>
/// <param name="Name">Of its pictures: the device, black where the screen is, and what lies over the screen.</param>
/// <param name="Radius">Of the corners that cut the screen, as Android Studio cuts it under the picture that lies over it.</param>
/// <param name="HasCover">Whether a picture lies over the screen, for its rounded corners.</param>
/// <param name="HasCamera">Whether the camera shows through the screen, in a second picture.</param>
internal sealed record OfficialFrame(string Name, Size Size, Rect Screen, double Radius, bool HasCover, bool HasCamera)
{
    public static readonly OfficialFrame Phone = new("phone", new Size(1205, 2535), new Rect(59, 55, 1080, 2424), 87, true, true);

    public static readonly OfficialFrame LargePhone = new(
        "large_phone", new Size(1472, 3111), new Rect(60, 55, 1344, 2992), 108, true, true);

    public static readonly OfficialFrame Tablet = new("tablet", new Size(2798, 1837), new Rect(119, 117, 2560, 1600), 0, true, false);

    public static readonly OfficialFrame Tv = new("tv", new Size(1955, 1177), new Rect(19, 16, 1920, 1080), 0, false, false);

    public string Picture => "frame_" + Name + ".png";

    /// <summary>Turned to the left, as the pictures whose names end with "_turned".</summary>
    public OfficialFrame Turned() => this with
    {
        Name = Name + "_turned",
        Size = new Size(Size.Height, Size.Width),
        Screen = new Rect(Screen.Y, Size.Width - Screen.X - Screen.Width, Screen.Height, Screen.Width),
    };

    /// <summary>None if nothing lies over the screen.</summary>
    public string? Cover(bool withCamera) => HasCover ? "screen_" + Name + (withCamera && HasCamera ? "_camera.png" : ".png") : null;

    /// <summary>The camera alone, for the screen without the device, if it has one.</summary>
    public string? Lens => HasCamera ? "screen_" + Name + "_lens.png" : null;
}
