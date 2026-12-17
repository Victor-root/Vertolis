using System.Buffers.Binary;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace Vertolis.Setup;

/// <summary>The icons that the background program writes, with a PNG picture for each size.</summary>
internal static class IconFile
{
    private const int HeaderSize = 6;
    private const int EntrySize = 16;

    /// <summary>Nothing if the file is gone, or being written.</summary>
    public static async Task<BitmapImage?> LoadAsync(string path)
    {
        try
        {
            return await DecodeAsync(LargestPicture(await File.ReadAllBytesAsync(path)));
        }
        catch (Exception e) when (e is IOException or ArgumentException)
        {
            return null;
        }
    }

    public static async Task<BitmapImage> DecodeAsync(byte[] png)
    {
        using var stream = new InMemoryRandomAccessStream();
        await stream.WriteAsync(png.AsBuffer());
        stream.Seek(0);
        var picture = new BitmapImage();
        await picture.SetSourceAsync(stream);
        return picture;
    }

    private static byte[] LargestPicture(ReadOnlySpan<byte> icon)
    {
        // The pictures are in ascending order.
        var count = BinaryPrimitives.ReadUInt16LittleEndian(icon[4..]);
        var entry = icon.Slice(HeaderSize + (count - 1) * EntrySize, EntrySize);
        var size = BinaryPrimitives.ReadInt32LittleEndian(entry[8..]);
        var offset = BinaryPrimitives.ReadInt32LittleEndian(entry[12..]);
        return icon.Slice(offset, size).ToArray();
    }
}
