using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

sealed record IncomingFile(string Name, byte[] Bytes);
sealed record Clip(string? Text = null, byte[]? Png = null, List<IncomingFile>? Files = null);

sealed class ClipboardSession
{
    public const int MaxBytes = 16 * 1024 * 1024 + 37;
    readonly byte[] key = RandomNumberGenerator.GetBytes(16);
    public string Code => Convert.ToBase64String(key);
    long lastTimestamp;
    static readonly UTF8Encoding Utf8 = new(false, true);

    // Called serially on the UI thread, so revoking the key also rejects pending requests.
    public Clip? Accept(byte[] packet, long now)
    {
        if (packet.Length <= 37 || packet.Length > MaxBytes) return null;
        var data = new byte[packet.Length - 28];
        try
        {
            using var cipher = new AesGcm(key, 16);
            cipher.Decrypt(packet.AsSpan(0, 12), packet.AsSpan(12, data.Length), packet.AsSpan(packet.Length - 16), data);
            long timestamp = BinaryPrimitives.ReadInt64BigEndian(data);
            if (timestamp <= lastTimestamp || timestamp < now - 30000 || timestamp > now + 30000) return null;
            var content = data.AsSpan(9);
            Clip result;
            switch (data[8])
            {
                case 1:
                    var text = Utf8.GetString(content);
                    if (text.Contains('\0')) return null;
                    result = new Clip(Text: text);
                    break;
                case 2:
                    if (content.Length < 33 || !content[..8].SequenceEqual(new byte[] {137,80,78,71,13,10,26,10})
                        || !content.Slice(12,4).SequenceEqual("IHDR"u8)) return null;
                    int width = BinaryPrimitives.ReadInt32BigEndian(content[16..]);
                    int height = BinaryPrimitives.ReadInt32BigEndian(content[20..]);
                    if (width <= 0 || height <= 0 || (long)width * height > 32000000) return null;
                    result = new Clip(Png: content.ToArray());
                    break;
                case 3:
                    var files = new List<IncomingFile>();
                    var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                    while (!content.IsEmpty)
                    {
                        if (files.Count >= 32) return null;
                        var raw = Field(ref content);
                        if (raw.Length is 0 or > 255) return null;
                        string name = Utf8.GetString(raw);
                        if (name.StartsWith('.') || name.EndsWith('.') || name.EndsWith(' ')
                            || Regex.IsMatch(name, @"[\\/:*?""<>|\x00-\x1f]|^(CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³]) *(?:\.|$)",
                                RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)
                            || !names.Add(name)) return null;
                        files.Add(new IncomingFile(name, Field(ref content).ToArray()));
                    }
                    result = new Clip(Files: files);
                    break;
                default: return null;
            }
            lastTimestamp = timestamp;
            return result;
        }
        catch (Exception e) when (e is CryptographicException or InvalidDataException or DecoderFallbackException)
        {
            return null;
        }
    }

    static Span<byte> Field(ref Span<byte> bytes)
    {
        if (bytes.Length < 4) throw new InvalidDataException();
        int size = BinaryPrimitives.ReadInt32BigEndian(bytes);
        if (size < 0 || size > bytes.Length - 4) throw new InvalidDataException();
        var value = bytes.Slice(4, size);
        bytes = bytes[(size + 4)..];
        return value;
    }
}
