using System.Runtime.CompilerServices;
using System.Text.Json;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Windows.Graphics;

namespace Vertolis.Setup;

/// <summary>Where the user left the main window, and whether it was maximized.</summary>
internal static class SavedPlacement
{
    private const uint Hidden = 0;
    private const uint Maximized = 3;
    /// <summary>A minimized window that was maximized before.</summary>
    private const uint RestoresToMaximized = 2;

    private static readonly string FilePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Vertolis", "main-window.json");

    public static void Save(Window window)
    {
        var placement = Empty();
        if (!User32.ReadPlacement(WinRT.Interop.WindowNative.GetWindowHandle(window), ref placement))
        {
            return;
        }
        var saved = new Saved(
            placement.Left,
            placement.Top,
            placement.Right,
            placement.Bottom,
            placement.Command == Maximized || (placement.Flags & RestoresToMaximized) != 0);
        try
        {
            File.WriteAllText(FilePath, JsonSerializer.Serialize(saved, Json.Default.Saved));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            // The window only opens at its usual place next time.
        }
    }

    /// <summary>Called before the window shows. It stays where it is if the monitor it was on is gone.</summary>
    public static void Restore(Window window)
    {
        if (Read() is not (var left, var top, var right, var bottom, var isMaximized))
        {
            return;
        }
        var place = new RectInt32(left, top, right - left, bottom - top);
        if (place is { Width: > 0, Height: > 0 } && DisplayArea.GetFromRect(place, DisplayAreaFallback.None) is not null)
        {
            var placement = Empty();
            placement.Command = Hidden;
            (placement.Left, placement.Top, placement.Right, placement.Bottom) = (left, top, right, bottom);
            User32.Place(WinRT.Interop.WindowNative.GetWindowHandle(window), placement);
        }
        if (isMaximized && window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.Maximize();
        }
    }

    private static Saved? Read()
    {
        try
        {
            return JsonSerializer.Deserialize(File.ReadAllText(FilePath), Json.Default.Saved);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return null;
        }
    }

    private static User32.Placement Empty() => new() { Length = Unsafe.SizeOf<User32.Placement>() };

    internal sealed record Saved(int Left, int Top, int Right, int Bottom, bool Maximized);
}
