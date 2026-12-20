using System.ComponentModel;
using System.Diagnostics;

namespace Vertolis.Setup;

/// <summary>Windows lets the devices of the network through to Vertolis only with the consent of an administrator.</summary>
internal static class Firewall
{
    private const int Cancelled = 1223;

    /// <summary>Asks Windows for it, unless it is done already.</summary>
    public static async Task OpenAsync()
    {
        if (await RunAsync(new ProcessStartInfo(BackgroundProgram.Program, "firewall check") { CreateNoWindow = true }) == 0)
        {
            return;
        }
        int code;
        try
        {
            code = await RunAsync(new ProcessStartInfo(BackgroundProgram.Program, "firewall open")
            {
                UseShellExecute = true,
                Verb = "runas",
                WindowStyle = ProcessWindowStyle.Hidden,
            });
        }
        catch (Win32Exception e) when (e.NativeErrorCode == Cancelled)
        {
            throw new InvalidOperationException(Texts.Get("FirewallRefused"));
        }
        if (code != 0)
        {
            throw new InvalidOperationException(Texts.Get("FirewallFailed"));
        }
    }

    private static async Task<int> RunAsync(ProcessStartInfo start)
    {
        using var process = Process.Start(start)!;
        await process.WaitForExitAsync();
        return process.ExitCode;
    }
}
