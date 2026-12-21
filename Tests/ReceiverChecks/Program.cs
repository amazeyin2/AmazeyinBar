using System.Buffers.Binary;
using System.Net;
using System.Security.Cryptography;
using System.Text;

var session = new ClipboardSession();
Clip? clip = null;
Notice? notice = null;
await using var server = Receiver.Create(0, "test-only", request => {
    if (request.Packet != null)
    {
        clip = session.Accept(request.Packet, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
        return Task.FromResult(clip == null ? 401 : 200);
    }
    notice = request.Notification;
    return Task.FromResult(200);
}, IPAddress.Loopback);
await server.StartAsync();
using var client = new HttpClient { BaseAddress = new Uri(server.Urls.Single()) };
using var aes = new AesGcm(Convert.FromBase64String(session.Code), 16);
byte[] Encode(byte type, byte[] body) => Packet.Encrypt([..new byte[8], type, ..body], aes);
async Task Post(string path, byte[] bytes, int expected)
{
    using var response = await client.PostAsync(path, new ByteArrayContent(bytes));
    if ((int)response.StatusCode != expected) throw new Exception($"{path}: {response.StatusCode}");
}
byte[] Field(string text)
{
    byte[] data = Encoding.UTF8.GetBytes(text);
    var size = new byte[4];
    BinaryPrimitives.WriteInt32BigEndian(size, data.Length);
    return [..size, ..data];
}

await Post("/notify", "test"u8.ToArray(), 401);
await Post("/lock", [], 401);
client.DefaultRequestHeaders.Add("X-Webhook-Token", "test-only");
await Post("/notify", "{\"message\":\"ready\"}"u8.ToArray(), 200);
if (notice?.Message != "ready") throw new Exception("Webhook");
var text = Encode(1, "测试\n"u8.ToArray());
await Post("/clipboard", text, 200);
if (clip?.Text != "测试\n") throw new Exception("Text");
await Post("/clipboard", text, 401);
text[^1] ^= 1;
await Post("/clipboard", text, 401);
await Task.Delay(30);
var png = Convert.FromBase64String("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=");
await Post("/clipboard", Encode(2, png), 200);
if (clip?.Png?.SequenceEqual(png) != true) throw new Exception("Image");
await Task.Delay(30);
foreach (string invalid in new[] { "../a", "c:bad", "CON.txt", @"..\a" })
    await Post("/clipboard", Encode(3, [..Field(invalid), ..Field("x")]), 401);
await Post("/clipboard", Encode(3, [..Field("a.txt"), ..Field("abc"), ..Field("b.txt"), ..Field("")]), 200);
if (clip?.Files?.Count != 2 || clip.Files[0].Bytes.Length != 3) throw new Exception("Files");
Console.WriteLine("PASS: Webhook authentication, encrypted text/PNG/files, replay, tampering, invalid paths");
