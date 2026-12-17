using Windows.Globalization.DateTimeFormatting;
using Windows.Globalization.NumberFormatting;

namespace Vertolis.Setup;

/// <summary>Sizes and dates as the user writes them.</summary>
internal static class Units
{
    private const double Kilobyte = 1 << 10;
    private const double Megabyte = 1 << 20;
    private const double Gigabyte = 1 << 30;

    private static readonly DateTimeFormatter ShortDate = new("shortdate");
    private static readonly DateTimeFormatter LongDate = new("dayofweek day month");
    private static readonly DateTimeFormatter ShortTime = new("shorttime");
    private static readonly DecimalFormatter Whole = new() { FractionDigits = 0, NumberRounder = new IncrementNumberRounder() };
    private static readonly DecimalFormatter Tenths = new()
    {
        FractionDigits = 1,
        NumberRounder = new IncrementNumberRounder { Increment = 0.1 },
    };

    public static string Size(long bytes) => bytes switch
    {
        >= (long)Gigabyte => Texts.Get("Gigabytes", Tenths.Format(bytes / Gigabyte)),
        >= (long)Megabyte * 10 => Texts.Get("Megabytes", Whole.Format(bytes / Megabyte)),
        >= (long)Megabyte => Texts.Get("Megabytes", Tenths.Format(bytes / Megabyte)),
        _ => Texts.Get("Kilobytes", Whole.Format(bytes / Kilobyte)),
    };

    public static string Rate(double bytesPerSecond) => Texts.Get("PerSecond", Size((long)bytesPerSecond));

    /// <summary>With a tenth below ten, where it still says something.</summary>
    public static string Percent(double percent) =>
        Texts.Get("Percent", percent < 10 ? Tenths.Format(percent) : Whole.Format(percent));

    /// <summary>Android counts in milliseconds since 1970.</summary>
    public static string Date(long milliseconds) =>
        ShortDate.Format(DateTimeOffset.FromUnixTimeMilliseconds(milliseconds).ToLocalTime());

    public static string Today() => LongDate.Format(DateTimeOffset.Now);

    public static string Now() => ShortTime.Format(DateTimeOffset.Now);
}
