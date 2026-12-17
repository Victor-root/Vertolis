using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Vertolis.Setup;

/// <summary>
/// Keeps the window that the background program lays over the main window, the phone, at its place
/// while the main window moves: it moves in the same instant, where Windows would move it a moment later.
/// </summary>
internal sealed unsafe partial class OwnedWindows
{
    private const uint WindowPositionChanged = 0x0047;
    private const uint PreviousWindow = 3;
    private const uint OwnerWindow = 4;
    /// <summary>SWP_NOSIZE, SWP_NOZORDER and SWP_NOACTIVATE.</summary>
    private const uint MoveOnly = 0x0001 | 0x0004 | 0x0010;
    private const nuint SubclassId = 1;

    private readonly nint owner;
    private readonly Func<(int X, int Y)?> place;

    private OwnedWindows(nint owner, Func<(int X, int Y)?> place)
    {
        this.owner = owner;
        this.place = place;
    }

    /// <param name="place">Where the owned windows go, from the corner of the inside of the window, in pixels.</param>
    public static void Follow(nint owner, Func<(int X, int Y)?> place)
    {
        // The main window lives as long as the program, and what follows it too.
        var follower = GCHandle.ToIntPtr(GCHandle.Alloc(new OwnedWindows(owner, place)));
        SetWindowSubclass(owner, &Procedure, SubclassId, follower);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static nint Procedure(nint window, uint message, nint wParam, nint lParam, nuint id, nint data)
    {
        if (message == WindowPositionChanged)
        {
            ((OwnedWindows)GCHandle.FromIntPtr(data).Target!).Move();
        }
        return DefSubclassProc(window, message, wParam, lParam);
    }

    /// <summary>The windows of this program are left alone.</summary>
    private void Move()
    {
        if (place() is not { } at)
        {
            return;
        }
        var corner = default(Point);
        ClientToScreen(owner, ref corner);
        var (x, y) = (corner.X + at.X, corner.Y + at.Y);
        // The windows that a window owns are right above it.
        for (var above = GetWindow(owner, PreviousWindow); above != 0 && GetWindow(above, OwnerWindow) == owner; above = GetWindow(above, PreviousWindow))
        {
            GetWindowThreadProcessId(above, out var process);
            if (process != Environment.ProcessId && IsWindowVisible(above) && GetWindowRect(above, out var bounds)
                && (bounds.Left != x || bounds.Top != y))
            {
                SetWindowPos(above, 0, x, y, 0, 0, MoveOnly);
            }
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Point
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Bounds
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [LibraryImport("comctl32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowSubclass(
        nint window, delegate* unmanaged[Stdcall]<nint, uint, nint, nint, nuint, nint, nint> procedure, nuint id, nint data);

    [LibraryImport("comctl32.dll")]
    private static partial nint DefSubclassProc(nint window, uint message, nint wParam, nint lParam);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool ClientToScreen(nint window, ref Point point);

    [LibraryImport("user32.dll")]
    private static partial nint GetWindow(nint window, uint relation);

    [LibraryImport("user32.dll")]
    private static partial uint GetWindowThreadProcessId(nint window, out int process);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool IsWindowVisible(nint window);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetWindowRect(nint window, out Bounds bounds);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowPos(nint window, nint after, int x, int y, int width, int height, uint flags);
}
