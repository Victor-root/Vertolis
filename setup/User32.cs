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

    /// <param name="placement">Its first field must hold its size.</param>
    [LibraryImport("user32.dll", EntryPoint = "GetWindowPlacement")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static partial bool ReadPlacement(nint window, ref Placement placement);

    [LibraryImport("user32.dll", EntryPoint = "SetWindowPlacement")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static partial bool Place(nint window, in Placement placement);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool AllowSetForegroundWindow(uint process);

    /// <summary><c>WINDOWPLACEMENT</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    public struct Placement
    {
        public int Length;
        public uint Flags;
        public uint Command;
        public int MinimizedX, MinimizedY;
        public int MaximizedX, MaximizedY;
        /// <summary>Where the window is when it is neither minimized nor maximized.</summary>
        public int Left, Top, Right, Bottom;
    }
}
