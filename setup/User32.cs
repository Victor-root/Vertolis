using System.Runtime.InteropServices;

namespace Vertolis.Setup;

internal static partial class User32
{
    private const uint AnyProcess = uint.MaxValue;
    private const uint PreviousWindow = 3;
    private const uint OwnerWindow = 4;
    /// <summary>SWP_NOSIZE, SWP_NOZORDER and SWP_NOACTIVATE.</summary>
    private const uint MoveOnly = 0x0001 | 0x0004 | 0x0010;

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

    /// <summary>
    /// Moves along at once the windows that the background program lays over this one, such as the
    /// phone: they would follow it only after it, a moment later. Those of this program are left alone.
    /// </summary>
    public static void MoveOwnedWindows(nint owner, int byX, int byY)
    {
        if (byX == 0 && byY == 0)
        {
            return;
        }
        var moved = new List<nint>();
        // The windows that a window owns are right above it.
        var above = GetWindow(owner, PreviousWindow);
        for (; above != 0 && GetWindow(above, OwnerWindow) == owner; above = GetWindow(above, PreviousWindow))
        {
            GetWindowThreadProcessId(above, out var process);
            if (process != Environment.ProcessId && IsWindowVisible(above))
            {
                moved.Add(above);
            }
        }
        if (moved.Count == 0)
        {
            return;
        }
        var positions = BeginDeferWindowPos(moved.Count);
        foreach (var window in moved)
        {
            if (positions != 0 && GetWindowRect(window, out var place))
            {
                positions = DeferWindowPos(positions, window, 0, place.Left + byX, place.Top + byY, 0, 0, MoveOnly);
            }
        }
        if (positions != 0)
        {
            EndDeferWindowPos(positions);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rectangle
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [LibraryImport("user32.dll")]
    private static partial nint GetWindow(nint window, uint relation);

    [LibraryImport("user32.dll")]
    private static partial uint GetWindowThreadProcessId(nint window, out int process);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool IsWindowVisible(nint window);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetWindowRect(nint window, out Rectangle place);

    [LibraryImport("user32.dll")]
    private static partial nint BeginDeferWindowPos(int count);

    [LibraryImport("user32.dll")]
    private static partial nint DeferWindowPos(nint positions, nint window, nint after, int x, int y, int width, int height, uint flags);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool EndDeferWindowPos(nint positions);
}
