using System;
using System.Buffers.Binary;
using System.Net.Sockets;
using System.Threading;
using System.Threading.Tasks;
using NAudio.Wave;

static class AudioReceiver
{
    public static async Task Listen(CancellationToken cancel)
    {
        using var socket = new UdpClient(49831);
        using var player = new WasapiOut();
        BufferedWaveProvider? buffer = null;
        while (true)
        {
            byte[] bytes = (await socket.ReceiveAsync(cancel)).Buffer;
            if (bytes.Length < 24 || !bytes.AsSpan(0, 4).SequenceEqual("LAB1"u8) ||
                bytes[4] != 1 || bytes[5] != 2) continue;
            int rate = BinaryPrimitives.ReadInt32BigEndian(bytes.AsSpan(12));
            int size = BinaryPrimitives.ReadUInt16BigEndian(bytes.AsSpan(18));
            if (rate is < 8000 or > 96000 || size != bytes.Length - 20 ||
                size != 4 * BinaryPrimitives.ReadUInt16BigEndian(bytes.AsSpan(16))) continue;
            if (buffer == null)
            {
                buffer = new BufferedWaveProvider(new WaveFormat(rate, 16, 2)) {
                    BufferDuration = TimeSpan.FromMilliseconds(300), DiscardOnBufferOverflow = true
                };
                player.Init(buffer);
                player.Play();
            }
            if (buffer.WaveFormat.SampleRate == rate) buffer.AddSamples(bytes, 20, size);
        }
    }
}
