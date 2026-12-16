using System.Globalization;
using Microsoft.Windows.ApplicationModel.Resources;

namespace Vertolis.Setup;

/// <summary>What the user reads, from the files in Strings.</summary>
internal static class Texts
{
    private static readonly ResourceLoader Loader = new();

    public static string Get(string name) => Loader.GetString(name);

    public static string Get(string name, params object[] values) =>
        string.Format(CultureInfo.CurrentCulture, Get(name), values);
}
