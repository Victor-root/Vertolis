using System.Buffers.Binary;

namespace Vertolis.Setup;

/// <summary>The icons that the background program writes, with a PNG picture for each size.</summary>
internal static class IconFile
{
    private const int HeaderSize = 6;
    private const int EntrySize = 16;

    public static byte[] LargestPicture(ReadOnlySpan<byte> icon)
    {
        // The pictures are in ascending order.
        var count = BinaryPrimitives.ReadUInt16LittleEndian(icon[4..]);
        var entry = icon.Slice(HeaderSize + (count - 1) * EntrySize, EntrySize);
        var size = BinaryPrimitives.ReadInt32LittleEndian(entry[8..]);
        var offset = BinaryPrimitives.ReadInt32LittleEndian(entry[12..]);
        return icon.Slice(offset, size).ToArray();
    }
}
