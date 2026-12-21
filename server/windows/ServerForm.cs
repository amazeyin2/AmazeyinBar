using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.AspNetCore.Builder;
using Microsoft.Win32;

sealed class ServerForm : Form
{
    readonly NotifyIcon tray = new() { Icon = SystemIcons.Application, Text = "AmazeyinBar · 服务端" };
    readonly NumericUpDown port = new() { Minimum = 1024, Maximum = 65535, Value = 8787, Width = 96 };
    readonly Button start = new() { Text = "启动服务", AutoSize = true };
    readonly Label state = Caption("未启动", true);
    readonly Label recent = Caption("暂无接收记录");
    readonly CheckBox clipboard = new() { Text = "接收剪贴板", AutoSize = true, Enabled = false };
    readonly CheckBox control = new() { Text = "允许远程锁屏和唤醒显示器", AutoSize = true, Enabled = false };
    readonly CheckBox audio = new() { Text = "允许传音  ·  UDP 49831", AutoSize = true };
    readonly Button pair = new() { Text = "复制配对码", AutoSize = true, Enabled = false };
    readonly Button tokenButton = new() { Text = "复制通知令牌", AutoSize = true, Enabled = false };
    readonly UsagePanel usage = new();
    WebApplication? server;
    ClipboardSession? pairing;
    CancellationTokenSource? audioStop;
    string token = "";
    volatile bool locked;
    bool exiting;

    static Label Caption(string text, bool accent = false) => new() {
        Text = text, AutoSize = true, MaximumSize = new Size(405, 0), UseMnemonic = false,
        ForeColor = accent ? Color.FromArgb(20, 81, 162) : Color.FromArgb(60, 76, 91),
        Margin = new Padding(4, 7, 4, 7)
    };

    static FlowLayoutPanel Row(params Control[] controls)
    {
        var row = new FlowLayoutPanel { AutoSize = true, WrapContents = false, Margin = Padding.Empty };
        row.Controls.AddRange(controls);
        return row;
    }

    public ServerForm()
    {
        Text = "AmazeyinBar  ·  Windows 服务端";
        Font = new Font("Microsoft YaHei UI", 10);
        StartPosition = FormStartPosition.CenterScreen;
        AutoScaleMode = AutoScaleMode.Dpi;
        ClientSize = new Size(480, 540);
        MinimumSize = Size;
        var tabs = new TabControl { Dock = DockStyle.Fill };
        Controls.Add(tabs);
        FlowLayoutPanel Page(string label)
        {
            var page = new TabPage(label) { BackColor = Color.White };
            var body = new FlowLayoutPanel { Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown,
                WrapContents = false, AutoScroll = true, Padding = new Padding(16) };
            page.Controls.Add(body);
            tabs.TabPages.Add(page);
            return body;
        }
        var main = Page("接收服务");
        main.Controls.Add(Caption("局域网接收  /  仅在可信专用网络启用", true));
        var addresses = NetworkInterface.GetAllNetworkInterfaces()
            .Where(n => n.OperationalStatus == OperationalStatus.Up && n.NetworkInterfaceType != NetworkInterfaceType.Loopback)
            .SelectMany(n => n.GetIPProperties().UnicastAddresses)
            .Where(a => a.Address.AddressFamily == AddressFamily.InterNetwork).Select(a => a.Address.ToString());
        main.Controls.Add(Caption("本机地址：" + string.Join("  /  ", addresses)));
        main.Controls.Add(Row(Caption("端口"), port, start, tokenButton));
        main.Controls.Add(state);
        main.Controls.Add(Row(clipboard, pair));
        main.Controls.Add(Caption("配对后，新内容会替换本机剪贴板。关掉接收即撤销配对。"));
        main.Controls.Add(control);
        main.Controls.Add(audio);
        main.Controls.Add(Caption("最近一次接收", true));
        main.Controls.Add(recent);
        main.Controls.Add(Caption("关闭窗口后服务继续运行。右键托盘图标可退出。"));
        Page("剩余额度").Controls.Add(usage);
        var calendar = Page("日历");
        var month = new MonthCalendar { MaxSelectionCount = 1 };
        var day = Caption("");
        void SelectDate() {
            var date = month.SelectionStart;
            day.Text = date.ToString("yyyy年M月d日 dddd", new System.Globalization.CultureInfo("zh-CN"));
        }
        month.DateChanged += (_, _) => SelectDate();
        SelectDate();
        calendar.Controls.Add(month);
        calendar.Controls.Add(day);

        start.Click += async (_, _) => await ToggleServer();
        clipboard.CheckedChanged += (_, _) => {
            pairing = clipboard.Checked ? new ClipboardSession() : null;
            pair.Enabled = pairing != null;
        };
        pair.Click += (_, _) => Copy(pairing?.Code);
        tokenButton.Click += (_, _) => Copy(token);
        audio.CheckedChanged += async (_, _) => await ToggleAudio();
        SystemEvents.SessionSwitch += SessionChanged;
        var menu = new ContextMenuStrip();
        menu.Items.Add("打开面板", null, (_, _) => RestoreWindow());
        menu.Items.Add("退出", null, (_, _) => { exiting = true; Close(); });
        tray.ContextMenuStrip = menu;
        tray.DoubleClick += (_, _) => RestoreWindow();
        tray.Visible = true;
        FormClosing += (_, e) => {
            if (!exiting && e.CloseReason == CloseReason.UserClosing) { e.Cancel = true; Hide(); }
        };
        FormClosed += (_, _) => {
            SystemEvents.SessionSwitch -= SessionChanged;
            audioStop?.Cancel();
            tray.Visible = false;
            tray.Dispose();
            menu.Dispose();
        };
    }

    public void RestoreWindow()
    {
        Show();
        WindowState = FormWindowState.Normal;
        Activate();
    }

    void SessionChanged(object sender, SessionSwitchEventArgs e)
    {
        if (e.Reason is SessionSwitchReason.SessionLock
            or SessionSwitchReason.RemoteDisconnect or SessionSwitchReason.ConsoleDisconnect) locked = true;
        if (e.Reason == SessionSwitchReason.SessionUnlock) locked = false;
        if (!IsDisposed && IsHandleCreated) BeginInvoke(() => usage.SetLocked(locked));
    }

    void Copy(string? value)
    {
        if (string.IsNullOrEmpty(value)) return;
        try { Clipboard.SetText(value); state.Text = "已复制 · 请仅交给可信设备"; }
        catch (Exception) { state.Text = "剪贴板忙，请重试"; }
    }

    async Task ToggleServer()
    {
        start.Enabled = false;
        try
        {
            if (server != null)
            {
                var old = server;
                server = null;
                clipboard.Checked = control.Checked = false;
                token = "";
                await old.DisposeAsync();
                state.Text = "服务已停止";
            }
            else
            {
                token = Convert.ToHexString(RandomNumberGenerator.GetBytes(24));
                WebApplication? appRef = null;
                var app = Receiver.Create((int)port.Value, token, request =>
                    InvokeAsync(() => appRef != null && ReferenceEquals(server, appRef) ? Dispatch(request) : 403));
                try { await app.StartAsync(); }
                catch { await app.DisposeAsync(); throw; }
                server = appRef = app;
                state.Text = $"监听所有 IPv4 接口 · TCP {port.Value}";
            }
        }
        catch (Exception) { state.Text = "操作失败，请检查端口占用或防火墙设置。"; }
        finally
        {
            start.Enabled = true;
            start.Text = server == null ? "启动服务" : "停止服务";
            port.Enabled = server == null;
            clipboard.Enabled = control.Enabled = tokenButton.Enabled = server != null;
        }
    }

    int Dispatch(Request request)
    {
        if (request.Path == "/clipboard")
        {
            if (locked || pairing == null) return 403;
            var clip = pairing.Accept(request.Packet!, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
            if (clip == null) return 401;
            recent.Text = $"{DateTime.Now:HH:mm:ss}  已接收{Program.Paste(clip)}";
            return 200;
        }
        if (request.Notification is Notice notice)
        {
            string title = string.IsNullOrWhiteSpace(notice.Title) ? "AmazeyinBar" : notice.Title;
            string message = (notice.Subtitle + "\n" + (notice.Message ?? notice.Body ?? notice.Text)).Trim();
            if (message.Length == 0) return 400;
            tray.ShowBalloonTip(5000, title[..Math.Min(60, title.Length)], message[..Math.Min(250, message.Length)], ToolTipIcon.Info);
            var summary = $"{DateTime.Now:HH:mm:ss}  {title}  ·  {message}";
            recent.Text = summary[..Math.Min(145, summary.Length)];
            return 200;
        }
        if (!control.Checked) return 403;
        if (request.Path == "/lock") return Program.LockWorkStation() ? 200 : 500;
        Program.SendMessageTimeout(new IntPtr(0xffff), 0x0112, new IntPtr(0xf170), new IntPtr(-1), 2, 250, out _);
        return 200;
    }

    async Task ToggleAudio()
    {
        if (!audio.Checked) { audioStop?.Cancel(); return; }
        using var stop = new CancellationTokenSource();
        audioStop = stop;
        try { await Task.Run(() => AudioReceiver.Listen(stop.Token)); }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
        catch (Exception) {
            if (audioStop == stop) { audio.Checked = false; recent.Text = "传音启动失败，请检查音频设备或端口。"; }
        }
        finally { if (audioStop == stop) audioStop = null; }
    }
}
