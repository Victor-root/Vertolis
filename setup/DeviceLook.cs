namespace Vertolis.Setup;

/// <summary>How the device of a format looks, in parts of the short side of its screen.</summary>
/// <param name="Camera">The size of the hole of the camera in the screen, none if zero.</param>
/// <param name="CameraTop">From the top of the screen to the camera.</param>
internal sealed record DeviceLook(
    double Bezel,
    double Radius,
    double Camera,
    double CameraTop,
    bool HasBezelCamera,
    bool HasKeys)
{
    private static readonly DeviceLook Phone = new(0.028, 0.1, 0.034, 0.028, false, true);
    private static readonly DeviceLook Foldable = new(0.022, 0.045, 0, 0, false, true);
    private static readonly DeviceLook Tablet = new(0.045, 0.03, 0, 0, true, false);
    private static readonly DeviceLook Tv = new(0.012, 0.008, 0, 0, false, false);

    public static DeviceLook Of(string format) => format switch
    {
        "foldable" => Foldable,
        "small_tablet" or "tablet" => Tablet,
        "tv" => Tv,
        _ => Phone,
    };
}
