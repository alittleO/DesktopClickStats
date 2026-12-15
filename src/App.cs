using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal static class App
{
    const int Attach = 0x8000 + 38, Refresh = 0x8000 + 39;
    internal const int Update = 0x8000 + 40;

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindow(string name, string title);

    [DllImport("user32.dll")]
    static extern bool PostMessage(IntPtr window, int message, IntPtr parameter, IntPtr data);

    [DllImport("user32.dll")]
    internal static extern bool SetProcessDpiAwarenessContext(IntPtr mode);

    [STAThread]
    static void Main(string[] args)
    {
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        try
        {
            // 直接双击排行组件时，也由托盘统一负责启动和单实例检查。
            if (args.Length != 1 || args[0] != "--panel")
            {
                Process.Start(Path.Combine(Application.StartupPath, "DesktopClickStats.exe"));
                return;
            }
            var tray = FindWindow("DesktopClickStats.Tray.v2", null);
            if (tray == IntPtr.Zero) return;
            string folder = Path.Combine(Environment.GetFolderPath(
                Environment.SpecialFolder.LocalApplicationData), "DesktopClickStats");
            using (var icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath))
            {
                Dashboard panel = null;
                Action reload = () => PostMessage(tray, Refresh, panel.Handle, IntPtr.Zero);
                panel = new Dashboard(icon, reload);
                bool warned = false;
                panel.StatisticsChanged += state =>
                {
                    try
                    {
                        bool recovered;
                        string[] names;
                        History data = Report.Read(folder, out names, out recovered);
                        string label = (state & 1) == 0 ? "已暂停" :
                            (state & 2) != 0 ? "正在统计" : "桌面暂不可用";
                        panel.UpdateData(data, names, label, (state & 4) != 0);
                        if (recovered) MessageBox.Show(panel, "旧版记录已从备份恢复，最近一次变更可能丢失。");
                        warned = false;
                    }
                    catch (Exception ex)
                    {
                        if (warned) return;
                        warned = true;
                        MessageBox.Show(panel, ex.Message, "读取统计失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
                    }
                };
                panel.Shown += (s, e) => PostMessage(tray, Attach, panel.Handle, IntPtr.Zero);
                // 只有窗口打开时才需要处理跨日刷新。关闭后整个界面进程退出。
                using (var timer = new Timer { Interval = 60000 })
                {
                    DateTime today = DateTime.Today;
                    timer.Tick += (s, e) =>
                    {
                        if (today == DateTime.Today) return;
                        today = DateTime.Today;
                        reload();
                    };
                    timer.Start();
                    Application.Run(panel);
                }
            }
        }
        catch (Exception ex)
        {
            MessageBox.Show(ex.Message, "打开排行失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }
}
