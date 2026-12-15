using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Windows.Forms;

// 通过真实排行窗口渲染示例，所有名称、日期和次数都来自固定样例。
internal static class Preview
{
    [STAThread]
    static void Main(string[] args)
    {
        App.SetProcessDpiAwarenessContext(new IntPtr(-4));
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        var history = new History { Started = "2026-01-03 09:00:00" };
        var names = new[] { "代码编辑器", "项目资料", "浏览器", "终端", "笔记本", "设计稿",
            "音乐播放器", "截图工具", "计算器", "旧版工具箱", "阅读器" };
        var weeks = new[] { 46, 35, 27, 21, 16, 12, 9, 5, 2, 0, 0 };
        var totals = new[] { 317, 222, 196, 134, 128, 87, 61, 43, 19, 6, 0 };
        DateTime today = DateTime.Today;
        history.Observe(names, today.AddDays(-50));
        for (int i = 0; i < names.Length; i++)
        {
            for (int j = 0; j < totals[i]; j++)
                history.Add(names[i], today.AddDays(j < totals[i] - weeks[i] ? -40 : -(i / 3))
                    .AddHours(20 - i).AddMinutes(53 - 5 * i));
        }
        using (var icon = Icon.ExtractAssociatedIcon(args[0]))
        using (var form = new Dashboard(icon, () => { }))
        {
            form.StartPosition = FormStartPosition.Manual;
            form.Location = new Point(-20000, -20000);
            form.ShowInTaskbar = false;
            form.Show();
            form.UpdateData(history, names, "正在统计", false);
            form.ActiveControl = null;
            Application.DoEvents();
            using (var image = new Bitmap(form.Width, form.Height))
            {
                form.DrawToBitmap(image, new Rectangle(Point.Empty, image.Size));
                // 去掉系统标题栏和透明边界，只保留产品内容。
                var area = new Rectangle(form.PointToScreen(Point.Empty) - (Size)form.Location, form.ClientSize);
                using (var cropped = image.Clone(area, image.PixelFormat))
                    cropped.Save(args[1], ImageFormat.Png);
            }
        }
    }
}
