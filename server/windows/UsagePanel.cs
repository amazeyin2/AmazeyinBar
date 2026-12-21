using System;
using System.Drawing;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

sealed class UsagePanel : FlowLayoutPanel
{
    readonly TextBox address = new() { Width = 385, PlaceholderText = "https://你的 Sub2API 管理后台" };
    readonly TextBox key = new() { Width = 385, UseSystemPasswordChar = true, PlaceholderText = "Admin API Key（仅在本次运行中使用）" };
    readonly Button refresh = new() { Text = "连接并刷新", AutoSize = true };
    readonly Label status = new() { AutoSize = true, MaximumSize = new Size(390, 0) };
    readonly ListView accounts = new() { Width = 390, Height = 245, View = View.Details, FullRowSelect = true };
    readonly System.Windows.Forms.Timer timer = new() { Interval = 300000 };
    readonly HttpClient client = new(new HttpClientHandler { AllowAutoRedirect = false }) { Timeout = TimeSpan.FromSeconds(15) };
    CancellationTokenSource? current;
    bool locked, connected;

    public UsagePanel()
    {
        FlowDirection = FlowDirection.TopDown;
        WrapContents = false;
        AutoSize = true;
        accounts.Columns.Add("账号", 195);
        accounts.Columns.Add("5H 剩余", 88);
        accounts.Columns.Add("7D 剩余", 88);
        Controls.AddRange(new Control[] { address, key, refresh, status, accounts });
        status.Text = "使用 HTTPS 连接。每 5 分钟刷新，锁屏暂停。";
        refresh.Click += async (_, _) => await LoadUsage();
        timer.Tick += async (_, _) => await LoadUsage();
        address.TextChanged += (_, _) => { key.Clear(); Disconnect(); };
        key.TextChanged += (_, _) => Disconnect();
        Disposed += (_, _) => { timer.Dispose(); current?.Cancel(); client.Dispose(); };
    }

    void Disconnect()
    {
        connected = false;
        timer.Stop();
        current?.Cancel();
        accounts.Items.Clear();
        status.Text = "点击连接后每 5 分钟刷新，锁屏暂停。";
    }

    public void SetLocked(bool value)
    {
        locked = value;
        if (locked) current?.Cancel();
        else if (connected) _ = LoadUsage();
    }

    async Task<JsonElement> Get(Uri origin, string path, string apiKey, CancellationToken cancel)
    {
        using var request = new HttpRequestMessage(HttpMethod.Get, new Uri(origin, path));
        request.Headers.Add("x-api-key", apiKey);
        using var response = await client.SendAsync(request, cancel);
        response.EnsureSuccessStatusCode();
        using var doc = JsonDocument.Parse(await response.Content.ReadAsByteArrayAsync(cancel));
        var root = doc.RootElement;
        if (root.GetProperty("code").GetInt32() != 0) throw new JsonException();
        return root.GetProperty("data").Clone();
    }

    static string Remaining(JsonElement data, string window) =>
        (100 - Math.Clamp(data.GetProperty(window).GetProperty("utilization").GetInt32(), 0, 100)) + "%";

    async Task LoadUsage()
    {
        if (locked || current != null) return;
        string apiKey = key.Text.Trim();
        if (apiKey.Length == 0 || !Uri.TryCreate(address.Text.Trim(), UriKind.Absolute, out var origin)
            || origin.Scheme != "https" || origin.UserInfo != "")
        {
            status.Text = "请输入 HTTPS 后台地址和 Admin API Key。";
            return;
        }
        using var source = new CancellationTokenSource();
        current = source;
        var cancel = source.Token;
        refresh.Enabled = false;
        status.Text = "正在查询…";
        try
        {
            var data = await Get(origin, "/api/v1/admin/accounts?page=1&page_size=1000", apiKey, cancel);
            cancel.ThrowIfCancellationRequested();
            accounts.Items.Clear();
            foreach (var account in data.GetProperty("items").EnumerateArray())
            {
                if (account.GetProperty("platform").GetString() != "openai" ||
                    account.GetProperty("status").GetString() != "active" ||
                    !account.TryGetProperty("schedulable", out var enabled) || enabled.ValueKind != JsonValueKind.True) continue;
                var id = account.GetProperty("id").GetInt64();
                var name = account.GetProperty("name").GetString() ?? id.ToString();
                try
                {
                    var usage = await Get(origin, $"/api/v1/admin/accounts/{id}/usage?source=active&timezone=Asia%2FShanghai", apiKey, cancel);
                    cancel.ThrowIfCancellationRequested();
                    accounts.Items.Add(new ListViewItem(new[] { name, Remaining(usage, "five_hour"), Remaining(usage, "seven_day") }));
                }
                catch (Exception) when (!cancel.IsCancellationRequested) {
                    accounts.Items.Add(new ListViewItem(new[] { name, "失败", "失败" }));
                }
            }
            connected = true;
            timer.Start();
            status.Text = $"{DateTime.Now:HH:mm:ss} 更新 · {accounts.Items.Count} 个可调度账号";
        }
        catch (Exception) when (cancel.IsCancellationRequested) { }
        catch (Exception) { status.Text = "查询失败，请检查后台地址、密钥和网络。"; }
        finally { current = null; if (!IsDisposed) refresh.Enabled = true; }
    }
}
