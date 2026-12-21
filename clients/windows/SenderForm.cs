using System;
using System.Drawing;
using System.IO;
using System.Net.Http;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

sealed class SenderForm : Form
{
    static readonly Color Blue = Color.FromArgb(24, 80, 167);
    static readonly Color Muted = Color.FromArgb(73, 90, 113);
    static readonly string AddressFile = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "AmazeyinBar", "sender-address.txt");
    static readonly string KeyFile = Path.ChangeExtension(AddressFile, ".dpapi");
    readonly ContextMenuStrip trayMenu = new();
    readonly NotifyIcon tray = new() { Icon = SystemIcons.Application, Text = "AmazeyinBar · 未启动" };
    readonly ToolStripMenuItem stopItem = new("停止同步") { Enabled = false };
    bool exiting;
    bool explainedTray;
    const string RunPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
    const string RunName = "AmazeyinBarClipboardSender";
    readonly CheckBox startup = new() { Text = "开机自启（登录后收起到托盘）", AutoSize = true };
    readonly CheckBox autoImages = new() { Text = "自启后自动同步图片和截图", AutoSize = true };

    readonly TextBox address = new() { PlaceholderText = "IP 或 IP:端口，默认 8787", Dock = DockStyle.Fill };
    readonly TextBox code = new() { UseSystemPasswordChar = true, MaxLength = 64, Dock = DockStyle.Fill };
    readonly RadioButton images = new() { Text = "仅图片和截图", Checked = true, AutoSize = true };
    readonly RadioButton all = new() { Text = "图片、文本和文件", AutoSize = true };
    readonly Label hint = new() { AutoSize = true, ForeColor = Muted };
    readonly Label status = new() { AutoSize = true, ForeColor = Muted, Text = "未启动 · 仅发送开始后新复制的内容" };
    readonly Button action = new() {
        Text = "开始同步", BackColor = Blue, ForeColor = Color.White, FlatStyle = FlatStyle.Flat,
        Dock = DockStyle.Fill, Height = 40, Cursor = Cursors.Hand
    };
    readonly HttpClient client = new(new HttpClientHandler { AllowAutoRedirect = false, UseProxy = false })
        { Timeout = TimeSpan.FromSeconds(15) };
    CancellationTokenSource? active;

    public SenderForm()
    {
        Text = "AmazeyinBar · 剪贴板发送端";
        StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        AutoScaleMode = AutoScaleMode.Dpi;
        AutoSize = true;
        AutoSizeMode = AutoSizeMode.GrowAndShrink;
        Font = new Font("Microsoft YaHei UI", 10);
        BackColor = Color.White;
        ForeColor = Color.FromArgb(25, 42, 66);
        var panel = new TableLayoutPanel {
            AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1,
            Padding = new Padding(24, 18, 24, 22)
        };
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 404));
        Controls.Add(panel);
        Label Caption(string text) => new() {
            AutoSize = true, Text = text, Margin = new Padding(3, 14, 3, 3)
        };
        panel.Controls.Add(new Label {
            Text = "发送到接收端", Font = new Font(Font.FontFamily, 16, FontStyle.Bold),
            AutoSize = true, ForeColor = Blue
        });
        panel.Controls.Add(Caption("接收端地址"));
        panel.Controls.Add(address);
        panel.Controls.Add(Caption("配对码"));
        panel.Controls.Add(code);
        panel.Controls.Add(new Label {
            Text = "在接收端打开「接收剪贴板」，复制配对码。", AutoSize = true, ForeColor = Muted
        });
        panel.Controls.Add(Caption("同步内容"));
        panel.Controls.Add(images);
        panel.Controls.Add(all);
        panel.Controls.Add(hint);
        panel.Controls.Add(Caption("启动设置"));
        panel.Controls.Add(startup);
        panel.Controls.Add(autoImages);
        panel.Controls.Add(new Label { Height = 1, Dock = DockStyle.Fill, BackColor = Color.Gainsboro,
            Margin = new Padding(3, 16, 3, 10) });
        panel.Controls.Add(status);
        action.FlatAppearance.BorderSize = 0;
        action.Margin = new Padding(3, 12, 3, 3);
        panel.Controls.Add(action);
        AcceptButton = action;
        all.CheckedChanged += (_, _) => UpdateHint();
        UpdateHint();
        action.Click += (_, _) => {
            if (active != null) Stop();
            else StartSync();
        };
        trayMenu.Items.Add("打开配置", null, (_, _) => RestoreWindow());
        stopItem.Click += (_, _) => Stop();
        trayMenu.Items.Add(stopItem);
        trayMenu.Items.Add(new ToolStripSeparator());
        trayMenu.Items.Add("退出", null, (_, _) => { exiting = true; Close(); });
        tray.ContextMenuStrip = trayMenu;
        tray.DoubleClick += (_, _) => RestoreWindow();
        tray.Visible = true;
        FormClosing += (_, e) => {
            if (!exiting && e.CloseReason == CloseReason.UserClosing)
            {
                e.Cancel = true;
                Hide();
                if (!explainedTray)
                {
                    tray.ShowBalloonTip(3000, "AmazeyinBar 已收起", "双击托盘图标打开配置，右键可停止同步或退出。", ToolTipIcon.Info);
                    explainedTray = true;
                }
                return;
            }
            Stop();
        };
        FormClosed += (_, _) => {
            tray.Visible = false;
            tray.Dispose();
            trayMenu.Dispose();
            client.Dispose();
        };
        LoadPairing();
        LoadStartup();
        startup.Click += (_, _) => SaveStartup();
        autoImages.Click += (_, _) => SaveStartup();
        address.TextChanged += (_, _) => code.Clear();
    }

    internal void StartInTray(bool syncImages)
    {
        Hide();
        if (!syncImages || !startup.Checked || !autoImages.Checked) return;
        if (address.Text.Length == 0 || code.Text.Length == 0)
        {
            ShowStatus("请先打开配置，输入地址及配对码。", true);
            return;
        }
        images.Checked = true;
        StartSync();
    }

    static string StartupCommand(bool sync) =>
        $"\"{Environment.ProcessPath}\" --tray" + (sync ? " --sync-images" : "");

    void LoadStartup()
    {
        try
        {
            using var run = Registry.CurrentUser.OpenSubKey(RunPath);
            var command = run?.GetValue(RunName) as string;
            autoImages.Checked = string.Equals(command, StartupCommand(true), StringComparison.OrdinalIgnoreCase);
            startup.Checked = autoImages.Checked || string.Equals(command, StartupCommand(false), StringComparison.OrdinalIgnoreCase);
            autoImages.Enabled = startup.Checked;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            startup.Enabled = autoImages.Enabled = false;
            ShowStatus("无法读取当前用户的启动设置。", true);
        }
    }

    void SaveStartup()
    {
        try
        {
            using var run = Registry.CurrentUser.CreateSubKey(RunPath);
            if (startup.Checked) run.SetValue(RunName, StartupCommand(autoImages.Checked));
            else run.DeleteValue(RunName, false);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            MessageBox.Show(this, "无法修改当前用户的启动设置，请检查系统权限。");
        }
        LoadStartup();
    }

    internal void RestoreWindow()
    {
        Show();
        WindowState = FormWindowState.Normal;
        Activate();
    }

    void LoadPairing()
    {
        try
        {
            if (!File.Exists(AddressFile)) return;
            address.Text = File.ReadAllText(AddressFile).Trim();
            if (!File.Exists(KeyFile)) return;
            var key = ProtectedData.Unprotect(File.ReadAllBytes(KeyFile),
                Encoding.UTF8.GetBytes(address.Text), DataProtectionScope.CurrentUser);
            try { if (key.Length == 16) code.Text = Convert.ToBase64String(key); }
            finally { CryptographicOperations.ZeroMemory(key); }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or CryptographicException)
        {
            ShowStatus("无法读取保存的配对信息，请重新输入。", true);
        }
    }

    void UpdateHint()
    {
        hint.Text = all.Checked ? "文本可能包含密码，将自动发送。文件逐批确认。" : "按 Win + Shift + S 截图，在接收端直接粘贴。";
        hint.ForeColor = all.Checked ? Color.SaddleBrown : Muted;
    }

    void ShowStatus(string message, bool error = false)
    {
        status.Text = message;
        status.ForeColor = error ? Color.Firebrick : Blue;
        tray.Text = "AmazeyinBar · " + (active == null ? "已停止" : all.Checked ? "同步中（图片、文本和文件）" : "同步中（仅图片）");
        stopItem.Enabled = active != null;
        if (error && !Visible && active == null)
            tray.ShowBalloonTip(4000, "AmazeyinBar", message, ToolTipIcon.Warning);
    }

    void Stop()
    {
        active?.Cancel();
        active = null;
        address.Enabled = code.Enabled = images.Enabled = all.Enabled = true;
        action.Text = "开始同步";
        action.BackColor = Blue;
        ShowStatus("已停止 · 不再发送新内容");
    }

    async void StartSync()
    {
        var host = address.Text.Trim();
        if (!Uri.TryCreate($"http://{host}/clipboard", UriKind.Absolute, out var uri)
            || uri.AbsolutePath != "/clipboard" || uri.UserInfo != "" || uri.Query != "" || uri.Fragment != ""
            || uri.Port == 0 || host.IndexOfAny(new[] { '/', '\\', '@', '?', '#' }) >= 0)
        {
            ShowStatus("请输入有效的接收端地址，例如 192.168.1.2:8787", true);
            address.Focus();
            return;
        }
        if (!host.Contains(':') || host.EndsWith(']')) uri = new UriBuilder(uri) { Port = 8787 }.Uri;
        var key = new byte[16];
        if (!Convert.TryFromBase64String(code.Text.Trim(), key, out var size) || size != key.Length)
        {
            ShowStatus("配对码格式错误，请从接收端重新复制。", true);
            code.Focus();
            code.SelectAll();
            return;
        }
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(AddressFile)!);
            File.WriteAllText(AddressFile, host);
            File.WriteAllBytes(KeyFile, ProtectedData.Protect(key,
                Encoding.UTF8.GetBytes(host), DataProtectionScope.CurrentUser));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or CryptographicException)
        {
            MessageBox.Show(this, "无法保存配对信息，本次仍可同步。");
        }
        using var aes = new AesGcm(key, 16);
        CryptographicOperations.ZeroMemory(key);
        using var session = new CancellationTokenSource();
        active = session;
        address.Enabled = code.Enabled = images.Enabled = all.Enabled = false;
        action.Text = "停止同步";
        action.BackColor = Color.FromArgb(152, 55, 49);
        ShowStatus("同步中 · 等待新内容，尚未验证连接");
        var last = Program.GetClipboardSequenceNumber();
        try
        {
            while (true)
            {
                await Task.Delay(250, session.Token);
                var seq = Program.GetClipboardSequenceNumber();
                if (seq == last) continue;
                try
                {
                    // WinForms resumes here on the STA thread required by Clipboard.
                    var payload = Program.ReadClipboard(all.Checked, this, uri.Authority);
                    session.Token.ThrowIfCancellationRequested();
                    last = seq;
                    if (payload == null || seq != Program.GetClipboardSequenceNumber()) continue;
                    ShowStatus("正在发送…");
                    using var body = new ByteArrayContent(Packet.Encrypt(payload, aes));
                    using var response = await client.PostAsync(uri, body, session.Token);
                    session.Token.ThrowIfCancellationRequested();
                    if (response.IsSuccessStatusCode)
                    {
                        var kind = payload[8] switch { 1 => "文本", 2 => "图片", _ => "文件" };
                        ShowStatus($"同步中 · {DateTime.Now:HH:mm:ss} 已发送{kind}");
                    }
                    else
                    {
                        Stop();
                        ShowStatus((int)response.StatusCode switch {
                            401 => "已停止 · 请检查配对码和两端时间。",
                            403 => "已停止 · 请解锁接收端 并开启接收剪贴板。",
                            _ => $"已停止 · 接收失败（HTTP {(int)response.StatusCode}）。"
                        }, true);
                        return;
                    }
                }
                catch (ExternalException) { ShowStatus("剪贴板忙，正在重试…"); }
                catch (InvalidDataException) { last = seq; ShowStatus("已跳过 · 仅限普通文件，最多 32 项、16 MiB 或 3200 万像素。", true); }
                catch (OperationCanceledException) when (session.IsCancellationRequested) { return; }
                catch (Exception) {
                    if (session.IsCancellationRequested) return;
                    last = seq;
                    ShowStatus("未发送 · 请检查文件或连接后重新复制。", true);
                }
            }
        }
        catch (OperationCanceledException) when (session.IsCancellationRequested) { }
    }
}
