using System.Buffers.Binary;
using System.Diagnostics;
using System.IO.Pipes;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Vertolis.Setup;

/// <summary>A conversation with the background program, which starts it if needed.</summary>
internal sealed class BackgroundProgram : IAsyncDisposable
{
    private const int MaxMessage = 1 << 20;
    private const int ConnectAttempts = 50;
    private static readonly TimeSpan ConnectPause = TimeSpan.FromMilliseconds(100);

    private readonly NamedPipeClientStream pipe;

    private BackgroundProgram(NamedPipeClientStream pipe) => this.pipe = pipe;

    public static async Task<BackgroundProgram> ConnectAsync()
    {
        var pipe = new NamedPipeClientStream(
            ".", $"vertolis-{Environment.UserName}", PipeDirection.InOut, PipeOptions.Asynchronous);
        for (var attempt = 0; attempt < ConnectAttempts; attempt++)
        {
            try
            {
                await pipe.ConnectAsync((int)ConnectPause.TotalMilliseconds);
                return new BackgroundProgram(pipe);
            }
            catch (TimeoutException) when (attempt == 0)
            {
                StartProgram("background");
            }
            catch (TimeoutException)
            {
            }
        }
        throw new TimeoutException("the background program does not answer");
    }

    /// <summary>Opens an installed app in its own window, without waiting for it.</summary>
    public static void Launch(string package) => StartProgram("launch", package);

    public static Task ChangeSettingAsync(string name, JsonNode? value) =>
        AskAsync(new JsonObject { ["type"] = "change_settings", [name] = value });

    /// <summary>A request that has a single answer.</summary>
    public static async Task<JsonNode?> AskAsync(JsonObject request)
    {
        await using var background = await ConnectAsync();
        await background.SendAsync(request);
        return (await background.ReceiveAsync())["result"]?.DeepClone();
    }

    public async Task SendAsync(JsonNode message)
    {
        User32.LetOthersComeInFront();
        var body = JsonSerializer.SerializeToUtf8Bytes(message, Json.Default.JsonNode);
        var frame = new byte[sizeof(uint) + body.Length];
        BinaryPrimitives.WriteUInt32LittleEndian(frame, (uint)body.Length);
        body.CopyTo(frame, sizeof(uint));
        await pipe.WriteAsync(frame);
    }

    /// <summary>The next answer, unless it is an error, which is thrown.</summary>
    public async Task<JsonObject> ReceiveAsync(CancellationToken cancellation = default)
    {
        var header = new byte[sizeof(uint)];
        await pipe.ReadExactlyAsync(header, cancellation);
        var length = BinaryPrimitives.ReadUInt32LittleEndian(header);
        if (length > MaxMessage)
        {
            throw new InvalidDataException("message is too long");
        }
        var body = new byte[length];
        await pipe.ReadExactlyAsync(body, cancellation);
        var answer = JsonNode.Parse(body)!.AsObject();
        return (string?)answer["error"] is { } error ? throw new InvalidOperationException(error) : answer;
    }

    public ValueTask DisposeAsync() => pipe.DisposeAsync();

    public static string Program { get; } =
        Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "..", "vertolis.exe"));

    private static void StartProgram(params string[] arguments)
    {
        using var _ = Process.Start(new ProcessStartInfo(Program, arguments) { CreateNoWindow = true });
    }
}
