using System.Runtime.InteropServices;

namespace Vertolis.Setup;

internal static partial class Dpi
{
    [LibraryImport("user32.dll", EntryPoint = "GetDpiForWindow")]
    public static partial uint OfWindow(nint window);
}
