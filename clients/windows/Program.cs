using System;
using System.Buffers.Binary;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

static class Program
{
    const int Limit = Packet.Limit;

    [DllImport("user32.dll")]
    internal static extern uint GetClipboardSequenceNumber();

    [STAThread]
    static void Main(string[] args)
    {
        ApplicationConfiguration.Initialize();
        bool tray = args.Contains("--tray");
        using var restore = new EventWaitHandle(false, EventResetMode.AutoReset,
            @"Local\AmazeyinBar.ClipboardSender.Restore", out bool first);
        if (!first)
        {
            if (!tray) restore.Set();
            return;
        }
        using var form = new SenderForm();
        using var poll = new System.Windows.Forms.Timer { Interval = 500 };
        poll.Tick += (_, _) => { if (restore.WaitOne(0)) form.RestoreWindow(); };
        poll.Start();
        if (tray) form.Shown += (_, _) => form.StartInTray(args.Contains("--sync-images"));
        Application.Run(form);
    }

    internal static byte[]? ReadClipboard(bool all, SenderForm owner, string destination)
    {
        var clip = Clipboard.GetDataObject();
        if (clip == null || clip.GetDataPresent("ExcludeClipboardContentFromMonitorProcessing")) return null;
        using var stream = new MemoryStream();
        stream.Position = 8;
        if (clip.GetDataPresent(DataFormats.FileDrop))
        {
            if (!all) return null;
            var paths = Clipboard.GetFileDropList().Cast<string>().ToArray();
            if (paths.Length == 0 || paths.Length > 32 || paths.Any(p => !Path.IsPathFullyQualified(p)
                || p.StartsWith(@"\\") || !File.Exists(p) || File.GetAttributes(p).HasFlag(FileAttributes.ReparsePoint)))
                throw new InvalidDataException();
            long total = 0;
            var list = new StringBuilder();
            foreach (var path in paths)
            {
                var file = new FileInfo(path);
                if (file.Length > Limit || (total += file.Length) > Limit) throw new InvalidDataException();
                list.AppendLine($"{file.Name} ({file.Length:N0} 字节)");
            }
            if (!owner.Visible || owner.WindowState == FormWindowState.Minimized) owner.RestoreWindow();
            if (MessageBox.Show(owner, $"发送到 {destination}？\n\n{list}", $"确认发送 {paths.Length} 个文件",
                MessageBoxButtons.YesNo, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2) != DialogResult.Yes)
                return null;
            stream.WriteByte(3);
            foreach (var path in paths)
            {
                var name = Encoding.UTF8.GetBytes(Path.GetFileName(path));
                using var file = File.OpenRead(path);
                if (stream.Length + 8 + name.Length + file.Length > Limit + 9) throw new InvalidDataException();
                Length(stream, name.Length);
                stream.Write(name);
                Length(stream, (int)file.Length);
                file.CopyTo(stream);
            }
        }
        else if (Clipboard.ContainsImage())
        {
            using var image = Clipboard.GetImage();
            if (image == null) return null;
            if ((long)image.Width * image.Height > 32000000) throw new InvalidDataException();
            stream.WriteByte(2);
            using var png = new MemoryStream();
            image.Save(png, ImageFormat.Png);
            png.WriteTo(stream);
        }
        else if (all && Clipboard.ContainsText())
        {
            var text = Clipboard.GetText();
            if (text.Length == 0) return null;
            if (Encoding.UTF8.GetByteCount(text) > Limit) throw new InvalidDataException();
            stream.WriteByte(1);
            stream.Write(Encoding.UTF8.GetBytes(text));
        }
        else return null;
        return stream.ToArray();
    }

    static void Length(Stream stream, int size)
    {
        Span<byte> bytes = stackalloc byte[4];
        BinaryPrimitives.WriteInt32BigEndian(bytes, size);
        stream.Write(bytes);
    }
}
