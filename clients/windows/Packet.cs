using System;
using System.Buffers.Binary;
using System.IO;
using System.Security.Cryptography;

static class Packet
{
    internal const int Limit = 16 * 1024 * 1024;
    internal static byte[] Encrypt(byte[] payload, AesGcm aes)
    {
        if (payload.Length > Limit + 9) throw new InvalidDataException();
        BinaryPrimitives.WriteInt64BigEndian(payload, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
        var packet = new byte[payload.Length + 28];
        RandomNumberGenerator.Fill(packet.AsSpan(0, 12));
        aes.Encrypt(packet.AsSpan(0, 12), payload, packet.AsSpan(12, payload.Length), packet.AsSpan(12 + payload.Length));
        return packet;
    }
}
