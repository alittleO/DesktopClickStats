using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

internal sealed class Dashboard : Form
{
    static readonly Color Ink = Color.FromArgb(25, 43, 62);
    static readonly Color Muted = Color.FromArgb(76, 99, 119);
    static readonly Color Accent = Color.FromArgb(0, 105, 96);
    static readonly Color Pale = Color.FromArgb(226, 245, 241);
    static readonly Color Divider = Color.FromArgb(228, 234, 239);
    static readonly int[] Periods = { 1, 7, 30, 0 };
    static readonly string[] Titles = { "今日", "近 7 天", "近 30 天", "累计" };

    readonly DataGridView table = new DataGridView();
    readonly TextBox search = new TextBox();
    readonly CheckBox idle = new CheckBox();
    readonly Label status = new Label();
    readonly Label summary = new Label();
    readonly Label footer = new Label();
    readonly Label empty = new Label();
    readonly List<Button> tabs = new List<Button>();
    readonly Font numberFont;
    readonly Font headingFont;
    readonly Font smallFont;
    readonly Font normalFont;
    readonly float scale;
    List<IconStats> items = new List<IconStats>();
    string started;
    bool unsaved;
    int period = 7;
    long maximum;

    int Px(int size) { return (int)Math.Round(size * scale); }

    internal Dashboard(Icon icon, Action refresh)
    {
        using (var graphics = CreateGraphics()) scale = graphics.DpiX / 96f;
        AutoScaleMode = AutoScaleMode.None;
        Text = "桌面双击统计";
        Icon = icon;
        BackColor = Color.FromArgb(244, 247, 249);
        ForeColor = Ink;
        StartPosition = FormStartPosition.CenterScreen;
        normalFont = new Font("Microsoft YaHei UI", 10);
        headingFont = new Font(normalFont.FontFamily, 18, FontStyle.Bold);
        numberFont = new Font(normalFont, FontStyle.Bold);
        smallFont = new Font(normalFont.FontFamily, 9);
        Font = normalFont;
        MinimumSize = new Size(Px(780), Px(460));
        ClientSize = new Size(Px(894), Px(606));

        Place(new Label { Text = "桌面图标排行", Font = headingFont }, 22, 16, 212, 39);
        status.BackColor = Pale;
        status.ForeColor = Accent;
        status.TextAlign = ContentAlignment.MiddleCenter;
        status.Font = smallFont;
        Place(status, 211, 23, 112, 26);
        summary.ForeColor = Muted;
        Place(summary, 24, 61, 620, 26);
        Place(new Label { Text = "搜索", ForeColor = Muted }, 598, 28, 44, 24, true);
        search.AccessibleName = "搜索图标名称";
        search.TextChanged += (s, e) => Render(false);
        Place(search, 644, 24, 226, 29, true);

        for (int i = 0; i < Periods.Length; i++)
        {
            int days = Periods[i];
            var tab = FlatButton(Titles[i]);
            tab.Click += (s, e) => { period = days; Render(false); };
            tabs.Add(tab);
            Place(tab, 24 + 94 * i, 94, 90, 35);
        }
        idle.Text = "仅看 30 天未用";
        idle.CheckedChanged += (s, e) => Render(false);
        Place(idle, 618, 94, 157, 35, true);
        var reload = FlatButton("刷新");
        reload.Click += (s, e) => refresh();
        Place(reload, 790, 94, 80, 35, true);
        ConfigureTable();

        empty.TextAlign = ContentAlignment.MiddleCenter;
        empty.ForeColor = Muted;
        empty.BackColor = Color.White;
        Place(empty, 24, 201, 846, 68);
        empty.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
        empty.BringToFront();
        footer.Font = smallFont;
        footer.ForeColor = Muted;
        Place(footer, 24, 563, 846, 40);
        footer.Anchor = AnchorStyles.Left | AnchorStyles.Bottom | AnchorStyles.Right;
    }

    // 托盘只在数据或暂停状态变化时通知排行窗口。
    internal event Action<int> StatisticsChanged;

    protected override void WndProc(ref Message message)
    {
        if (message.Msg == App.Update && StatisticsChanged != null)
            StatisticsChanged(message.WParam.ToInt32());
        base.WndProc(ref message);
    }

    void Place(Control control, int x, int y, int width, int height, bool right = false)
    {
        control.SetBounds(Px(x), Px(y), Px(width), Px(height));
        control.Anchor = AnchorStyles.Top | (right ? AnchorStyles.Right : AnchorStyles.Left);
        Controls.Add(control);
    }

    Button FlatButton(string text)
    {
        var button = new Button { Text = text, FlatStyle = FlatStyle.Flat,
            BackColor = Color.White, Cursor = Cursors.Hand };
        button.FlatAppearance.BorderSize = 0;
        return button;
    }

    void ConfigureTable()
    {
        Place(table, 24, 145, 846, 405);
        table.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        table.ReadOnly = true;
        table.AllowUserToAddRows = table.AllowUserToDeleteRows = false;
        table.AllowUserToResizeRows = table.AllowUserToResizeColumns = false;
        table.RowHeadersVisible = false;
        table.SelectionMode = DataGridViewSelectionMode.FullRowSelect;
        table.MultiSelect = false;
        table.BackgroundColor = Color.White;
        table.BorderStyle = BorderStyle.None;
        table.CellBorderStyle = DataGridViewCellBorderStyle.SingleHorizontal;
        table.GridColor = Divider;
        table.RowTemplate.Height = Px(40);
        table.ColumnHeadersHeightSizeMode = DataGridViewColumnHeadersHeightSizeMode.DisableResizing;
        table.ColumnHeadersHeight = Px(39);
        table.ColumnHeadersBorderStyle = DataGridViewHeaderBorderStyle.None;
        table.EnableHeadersVisualStyles = false;
        table.ColumnHeadersDefaultCellStyle.BackColor = Ink;
        table.ColumnHeadersDefaultCellStyle.ForeColor = Color.White;
        table.ColumnHeadersDefaultCellStyle.Padding = new Padding(Px(8), 0, 0, 0);
        table.DefaultCellStyle.SelectionBackColor = Pale;
        table.DefaultCellStyle.SelectionForeColor = Ink;
        table.DefaultCellStyle.Padding = new Padding(Px(8), 0, 0, 0);
        string[] labels = { "排名", "图标名称", "双击次数", "累计", "上次双击", "状态" };
        int[] widths = { 65, 220, 154, 78, 171, 107 };
        for (int i = 0; i < labels.Length; i++)
        {
            int col = table.Columns.Add("c" + i, labels[i]);
            table.Columns[col].SortMode = DataGridViewColumnSortMode.NotSortable;
            table.Columns[col].Width = Px(widths[i]);
        }
        table.Columns[1].AutoSizeMode = DataGridViewAutoSizeColumnMode.Fill;
        table.Columns[2].DefaultCellStyle.ForeColor = Accent;
        table.Columns[2].DefaultCellStyle.Font = numberFont;
        table.Columns[4].DefaultCellStyle.Font = smallFont;
        table.Columns[5].DefaultCellStyle.Font = smallFont;
        table.CellPainting += DrawCount;
    }

    // 在数字旁画相对长度条，便于比较同一筛选条件下的点击次数。
    void DrawCount(object sender, DataGridViewCellPaintingEventArgs e)
    {
        if (e.RowIndex < 0 || e.ColumnIndex != 2 || maximum == 0 || !(e.Value is long)) return;
        long value = (long)e.Value;
        if (value <= 0 || value >= 1000000) return;
        e.Paint(e.ClipBounds, DataGridViewPaintParts.All);
        var box = e.CellBounds;
        int y = box.Top + (box.Height - Px(6)) / 2;
        using (var brush = new SolidBrush(Accent))
            e.Graphics.FillRectangle(brush, box.Left + Px(76), y,
                Math.Max(Px(2), (int)(Px(64) * (double)value / maximum)), Px(6));
        e.Handled = true;
    }

    internal void UpdateData(History history, string[] names, string state, bool pending)
    {
        items = history.Snapshot(names, DateTime.Today);
        started = history.Started;
        status.Text = state;
        unsaved = pending;
        Render(true);
    }

    void Render(bool preservePosition)
    {
        for (int i = 0; i < tabs.Count; i++)
        {
            tabs[i].BackColor = Periods[i] == period ? Accent : Color.White;
            tabs[i].ForeColor = Periods[i] == period ? Color.White : Ink;
        }

        string query = search.Text.Trim();
        string label = Titles[Array.IndexOf(Periods, period)];
        var rows = items.Where(x => (!idle.Checked || x.Idle) &&
                x.Name.IndexOf(query, StringComparison.OrdinalIgnoreCase) >= 0)
            .OrderByDescending(x => x.Count(period)).ThenByDescending(x => x.Last, StringComparer.Ordinal)
            .ThenBy(x => x.Name).ToList();
        maximum = rows.Count == 0 ? 0 : rows[0].Count(period);
        summary.Text = String.Format("{0} 项    ·    {1}双击 {2} 次    ·    {3} 个图标有双击记录",
            rows.Count, label, rows.Sum(x => x.Count(period)), rows.Count(x => x.Count(period) > 0));

        int position = preservePosition ? table.FirstDisplayedScrollingRowIndex : -1;
        table.SuspendLayout();
        try
        {
            table.Rows.Clear();
            table.Columns[2].HeaderText = label + "双击";
            table.Columns[3].Visible = period != 0;
            int rank = 0;
            foreach (var row in rows)
            {
                long hits = row.Count(period);
                string state = !row.Present ? "已移出" : row.Idle ? "30 天未用"
                    : row.Total == 0 ? "观察中" : "已有记录";
                int i = table.Rows.Add(hits > 0 ? (++rank).ToString() : "—", row.Name, hits,
                    row.Total, row.Last == null ? "—" : row.Last.Substring(0, 16), state);
                table.Rows[i].Cells[5].Style.ForeColor = row.Idle ? Color.FromArgb(160, 79, 8) : Muted;
            }
            table.ClearSelection();
            if (position > 0 && position < table.RowCount) table.FirstDisplayedScrollingRowIndex = position;
        }
        finally { table.ResumeLayout(); }

        empty.Visible = rows.Count == 0;
        empty.Text = idle.Checked ? "没有符合条件的图标。首次发现满 30 天后才会列入。"
            : query.Length > 0 ? "没有匹配的图标，请更换搜索词。" : "暂未读取到桌面图标。";
        footer.Text = unsaved ? "尚未保存最新数据，将自动重试。" :
            "开始统计于 " + started + "    ·    仅统计桌面左键双击，同名图标合并。关闭窗口后继续在托盘运行。";
    }

    protected override void Dispose(bool disposing)
    {
        base.Dispose(disposing);
        if (!disposing) return;
        numberFont.Dispose();
        headingFont.Dispose();
        normalFont.Dispose();
        smallFont.Dispose();
    }
}
