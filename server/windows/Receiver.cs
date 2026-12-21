using System;
using System.IO;
using System.Net;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Hosting;
using Microsoft.AspNetCore.Http;
using Microsoft.Extensions.Logging;

sealed record Notice(string? Title, string? Subtitle, string? Message, string? Body, string? Text, bool? Sound);
sealed record Request(string Path, byte[]? Packet = null, Notice? Notification = null);

static class Receiver
{
    public static WebApplication Create(int port, string token, Func<Request, Task<int>> dispatch, IPAddress? bind = null)
    {
        var builder = WebApplication.CreateSlimBuilder(new WebApplicationOptions {
            Args = Array.Empty<string>(), ContentRootPath = AppContext.BaseDirectory
        });
        builder.Logging.ClearProviders();
        builder.WebHost.ConfigureKestrel(k => {
            k.Listen(bind ?? IPAddress.Any, port);
            k.Limits.MaxRequestBodySize = ClipboardSession.MaxBytes;
            k.Limits.MaxConcurrentConnections = 8;
            k.Limits.RequestHeadersTimeout = TimeSpan.FromSeconds(10);
        });
        var app = builder.Build();
        app.Run(async context => {
            int status;
            try { status = await Handle(context.Request, token, dispatch); }
            catch (Microsoft.AspNetCore.Http.BadHttpRequestException e) { status = e.StatusCode; }
            catch (JsonException) { status = 400; }
            catch (Exception) { status = 500; }
            context.Response.StatusCode = status;
            await context.Response.WriteAsJsonAsync(new { ok = status == 200 });
        });
        return app;
    }

    static async Task<int> Handle(HttpRequest req, string token, Func<Request, Task<int>> dispatch)
    {
        var path = req.Path.Value;
        if (path is not ("/clipboard" or "/notify" or "/lock" or "/unlock")) return 404;
        if (req.Method != "POST" && !(path == "/notify" && req.Method == "GET")) return 405;
        if (path == "/clipboard")
        {
            if (req.ContentLength is not long length || length <= 37 || length > ClipboardSession.MaxBytes) return 400;
            var packet = new byte[(int)length];
            await req.Body.ReadExactlyAsync(packet, req.HttpContext.RequestAborted);
            return await dispatch(new Request(path, packet));
        }
        if (string.IsNullOrEmpty(token) || !(req.Headers["X-Webhook-Token"] == token ||
            req.Headers["Token"] == token || req.Headers["Authorization"] == "Bearer " + token ||
            req.Query["token"] == token)) return 401;
        if (req.Method == "GET") return 200;
        if (path != "/notify") return await dispatch(new Request(path));
        if (req.ContentLength is null or > 65536) return 400;
        using var reader = new StreamReader(req.Body, Encoding.UTF8);
        string raw = await reader.ReadToEndAsync(req.HttpContext.RequestAborted);
        var notice = raw.TrimStart().StartsWith('{')
            ? JsonSerializer.Deserialize<Notice>(raw, JsonSerializerOptions.Web)
            : new Notice(req.Query["title"], req.Query["subtitle"], raw.Length == 0 ? req.Query["message"].ToString() : raw, null, null, true);
        if (string.IsNullOrWhiteSpace(notice?.Message ?? notice?.Body ?? notice?.Text)) return 400;
        return await dispatch(new Request(path, Notification: notice));
    }
}
