using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Globalization;
using System.Threading;

internal static class Tests
{
    static int assertions;
    static void Assert(bool condition, string description)
    {
        if (!condition) throw new Exception(description);
        assertions++;
    }

    static void Integration(string dir)
    {
        // 原生测试程序在临时目录生成跨日样本，再用实际排行代码合并旧版历史。
        string native = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "NativeTests.exe");
        var info = new ProcessStartInfo(native, "\"" + Path.Combine(dir, "counts.db") + "\"");
        info.UseShellExecute = false;
        using (var process = Process.Start(info))
        {
            process.WaitForExit();
            Assert(process.ExitCode == 0, "原生测试失败");
        }
        var old = new History { Started = "2025-12-20 12:00:00" };
        old.Add("图标'甲", new DateTime(2026, 1, 1, 8, 0, 0));
        old.Observe(new[] { "图标'甲" }, new DateTime(2026, 1, 1));
        var json = Path.Combine(dir, "history.json");
        HistoryFile.Write(json, old);
        var before = File.ReadAllText(json);
        for (int i = 0; i < 2; ++i)
        {
            string[] names;
            bool restored;
            History result = Report.Read(dir, out names, out restored);
            Assert(!restored && result.Started == old.Started, "保留旧版开始时间");
            Assert(result.Icons["图标'甲"].Daily["2026-01-01"] == 3, "同一天合并计数");
            Assert(result.Icons["图标'甲"].Last == "2026-01-02 08:00:00", "最新记录");
            Assert(result.Snapshot(names, new DateTime(2026, 1, 2)).Single(r => r.Name == "图标'甲").Total == 4,
                "跨日总数不能重复累加");
            Assert(names.Length == 2 && names.Contains("图标'甲") && names.Contains("新增") &&
                result.FirstSeen.ContainsKey("移出"), "桌面增删及保留历史");
            Assert(before == File.ReadAllText(json), "打开排行不改写原始历史");
        }
    }

    static void Periods()
    {
        DateTime now = new DateTime(2026, 1, 2, 16, 5, 1);
        var history = new History();
        var names = new[] { "图标", "图标", "空闲", "新增" };
        history.Observe(new[] { "空闲" }, now.AddDays(-30));
        history.Observe(new[] { "新增" }, now.AddDays(-29));
        foreach (int age in new[] { 30, 29, 7, 6, 0, 0 }) history.Add("图标", now.AddDays(-age));
        history.Add("已移出", now.AddDays(-42));
        history.Add("未来", now.AddDays(1));
        var rows = history.Snapshot(names, now);
        var icon = rows.Single(x => x.Name == "图标");
        Assert(icon.Today == 2 && icon.Week == 3 && icon.Month == 5 && icon.Total == 6, "跨年自然日范围");
        Assert(rows.Single(x => x.Idle).Name == "空闲", "观察天数边界和移出状态");
        Assert(rows.Single(x => x.Name == "未来").Total == 0, "未来记录不计入当日排行");
        Assert(history.FirstSeen["图标"] == "2025-12-03", "日期不受本机区域设置影响");
        Assert(rows.Single(x => x.Name == "已移出").Present == false, "保留已移除的历史记录");
        Assert(icon.Last == "2026-01-02 16:05:01", "上次双击时间");
    }

    static void Storage(string file)
    {
        // 使用旧版字段的固定样例，不读取用户的真实桌面或统计文件。
        const string old = "{\"Started\":\"2026-01-01 10:00:00\",\"FirstSeen\":{\"样例\":\"2026-01-01\"}," +
            "\"Icons\":{\"样例\":{\"Daily\":{\"2026-01-01\":3},\"Last\":\"2026-01-01 12:03:04\"}}}";
        File.WriteAllText(file, old);
        bool restored;
        var data = HistoryFile.Read(file, out restored);
        Assert(!restored && data.Icons["样例"].Daily["2026-01-01"] == 3, "读取旧版 JSON");
        data.Add("样例", new DateTime(2026, 1, 1, 13, 0, 0));
        HistoryFile.Write(file, data);
        data.Add("样例", new DateTime(2026, 1, 1, 14, 0, 0));
        HistoryFile.Write(file, data);
        Assert(HistoryFile.Read(file, out restored).Icons["样例"].Daily["2026-01-01"] == 5, "连续保存");
        File.WriteAllText(file, "{");
        data = HistoryFile.Read(file, out restored);
        Assert(restored && data.Icons["样例"].Daily["2026-01-01"] == 4, "从上一版自动恢复");
        Assert(Directory.GetFiles(Path.GetDirectoryName(file), "*.damaged-*").Length == 1, "保留损坏原件");
        File.WriteAllText(file, "{}");
        File.WriteAllText(file + ".bak", "null");
        bool failed = false;
        try { HistoryFile.Read(file, out restored); }
        catch (InvalidDataException) { failed = true; }
        Assert(failed && File.ReadAllText(file) == "{}", "双份损坏时不得覆盖");
    }

    static int Main()
    {
        string dir = Path.Combine(Path.GetTempPath(), "DesktopClickStats-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            Thread.CurrentThread.CurrentCulture = CultureInfo.GetCultureInfo("th-TH");
            Integration(dir);
            Periods();
            Storage(Path.Combine(dir, "history.json"));
            Console.WriteLine("通过 {0} 项检查", assertions);
            return 0;
        }
        catch (Exception e) { Console.Error.WriteLine(e); return 1; }
        finally
        {
            foreach (string path in Directory.GetFiles(dir)) File.Delete(path);
            Directory.Delete(dir);
        }
    }
}
