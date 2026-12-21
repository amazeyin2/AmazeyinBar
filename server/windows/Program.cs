using System;
using System.Collections.Specialized;
using System.Drawing;
using System.IO;
using System.Net;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

static class Program
{
    [STAThread]
    static void Main()
    {
        ApplicationConfiguration.Initialize();
        using var restore = new EventWaitHandle(false, EventResetMode.AutoReset,
            @"Local\AmazeyinBar.Receiver.Restore", out bool first);
        if (!first) { restore.Set(); return; }
        using var form = new ServerForm();
        using var timer = new System.Windows.Forms.Timer { Interval = 500 };
        timer.Tick += (_, _) => { if (restore.WaitOne(0)) form.RestoreWindow(); };
        timer.Start();
        Application.Run(form);
    }

    [DllImport("user32.dll")]
    internal static extern bool LockWorkStation();

    [DllImport("user32.dll")]
    internal static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr command,
        IntPtr parameter, uint flags, uint timeout, out IntPtr result);

    internal static string Paste(Clip clip)
    {
        if (clip.Text != null)
        {
            Clipboard.SetText(clip.Text);
            return "文本";
        }
        if (clip.Png != null)
        {
            using var stream = new MemoryStream(clip.Png);
            using var image = Image.FromStream(stream, false, true);
            Clipboard.SetImage(image);
            return "图片";
        }
        var folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "AmazeyinBar", "Received", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        var paths = new StringCollection();
        try
        {
            foreach (var file in clip.Files!)
            {
                string path = Path.Combine(folder, file.Name);
                using (var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write))
                    output.Write(file.Bytes);
                File.WriteAllText(path + ":Zone.Identifier", "[ZoneTransfer]\r\nZoneId=3\r\n");
                paths.Add(path);
            }
            Clipboard.SetFileDropList(paths);
            return $"{paths.Count} 个文件";
        }
        catch
        {
            Directory.Delete(folder, true);
            throw;
        }
    }
}
