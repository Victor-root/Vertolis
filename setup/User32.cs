using System.Runtime.InteropServices;

namespace Vertolis.Setup;

internal static partial class User32
{
    private const uint AnyProcess = uint.MaxValue;

    [LibraryImport("user32.dll", EntryPoint = "GetDpiForWindow")]
    public static partial uint DpiOfWindow(nint window);

    /// <summary>The user is busy with this program, so what they ask for may come in front of it.</summary>
    public static void LetOthersComeInFront() => AllowSetForegroundWindow(AnyProcess);

    [LibraryImport("user32.dll", EntryPoint = "SetForegroundWindow")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static partial bool ComeInFront(nint window);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool AllowSetForegroundWindow(uint process);
}
