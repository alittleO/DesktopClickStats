using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

// 沿用旧版 JSON 字段，升级时无需迁移已有数据。
public sealed class Usage
{
    public string Last { get; set; }
    public Dictionary<string, int> Daily { get; set; }

    public Usage()
    {
        Daily = new Dictionary<string, int>();
    }
}

public sealed class History
{
    public const string Timestamp = "yyyy-MM-dd HH:mm:ss";
    public const string Day = "yyyy-MM-dd";
    public string Started { get; set; }
    public Dictionary<string, Usage> Icons { get; set; }
    public Dictionary<string, string> FirstSeen { get; set; }

    public History()
    {
        Started = DateTime.Now.ToString(Timestamp, CultureInfo.InvariantCulture);
        Icons = new Dictionary<string, Usage>();
        FirstSeen = new Dictionary<string, string>();
    }

    internal static string DateKey(DateTime day)
    {
        return day.ToString(Day, CultureInfo.InvariantCulture);
    }

    internal bool Observe(IEnumerable<string> names, DateTime today)
    {
        bool changed = false;
        string date = DateKey(today);
        foreach (string name in names)
        {
            if (FirstSeen.ContainsKey(name)) continue;
            FirstSeen.Add(name, date);
            changed = true;
        }
        return changed;
    }

    internal void Add(string name, DateTime time)
    {
        string day = DateKey(time);
        if (!FirstSeen.ContainsKey(name)) FirstSeen[name] = day;
        Usage usage;
        if (!Icons.TryGetValue(name, out usage)) Icons.Add(name, usage = new Usage());
        int count;
        usage.Daily.TryGetValue(day, out count);
        usage.Daily[day] = checked(count + 1);
        usage.Last = time.ToString(Timestamp, CultureInfo.InvariantCulture);
    }

    // 按本地自然日一次汇总各周期，搜索、排序和切换标签时不重扫历史。
    internal List<IconStats> Snapshot(IEnumerable<string> desktop, DateTime today)
    {
        string end = DateKey(today);
        string week = DateKey(today.AddDays(-6));
        string month = DateKey(today.AddDays(-29));
        string cutoff = DateKey(today.AddDays(-30));
        var current = new HashSet<string>(desktop);
        var result = new List<IconStats>();
        foreach (string name in current.Union(Icons.Keys))
        {
            var row = new IconStats { Name = name, Present = current.Contains(name) };
            Usage usage;
            if (Icons.TryGetValue(name, out usage))
            {
                row.Last = usage.Last;
                foreach (var pair in usage.Daily)
                {
                    if (String.CompareOrdinal(pair.Key, end) > 0) continue;
                    row.Total += pair.Value;
                    if (String.CompareOrdinal(pair.Key, month) < 0) continue;
                    row.Month += pair.Value;
                    if (String.CompareOrdinal(pair.Key, week) < 0) continue;
                    row.Week += pair.Value;
                    if (pair.Key == end) row.Today += pair.Value;
                }
            }
            string first;
            row.Idle = row.Present && row.Month == 0 && FirstSeen.TryGetValue(name, out first)
                && String.CompareOrdinal(first, cutoff) <= 0;
            result.Add(row);
        }
        return result;
    }
}

internal sealed class IconStats
{
    internal string Name, Last;
    internal bool Present, Idle;
    internal long Today, Week, Month, Total;

    internal long Count(int period)
    {
        switch (period)
        {
            case 1: return Today;
            case 7: return Week;
            case 30: return Month;
            case 0: return Total;
            default: throw new ArgumentOutOfRangeException("period");
        }
    }
}

internal static class HistoryFile
{
    static JavaScriptSerializer Serializer()
    {
        return new JavaScriptSerializer { MaxJsonLength = Int32.MaxValue };
    }

    static bool ValidDate(string value, string format)
    {
        DateTime parsed;
        return DateTime.TryParseExact(value, format, CultureInfo.InvariantCulture,
            DateTimeStyles.None, out parsed);
    }

    static History Load(string path)
    {
        string json = File.ReadAllText(path, Encoding.UTF8);
        var serializer = Serializer();
        History data;
        try
        {
            var fields = serializer.DeserializeObject(json) as Dictionary<string, object>;
            if (fields == null || !fields.ContainsKey("Started") || !fields.ContainsKey("Icons")
                || !fields.ContainsKey("FirstSeen")) throw new InvalidDataException();
            data = serializer.ConvertToType<History>(fields);
        }
        catch (Exception e)
        {
            if (!(e is ArgumentException || e is InvalidOperationException || e is FormatException
                || e is InvalidCastException || e is OverflowException || e is InvalidDataException)) throw;
            throw new InvalidDataException("统计文件格式无效。", e);
        }
        if (data == null || data.FirstSeen == null || data.Icons == null
            || !ValidDate(data.Started, History.Timestamp)
            || data.FirstSeen.Values.Any(v => !ValidDate(v, History.Day))
            || data.Icons.Values.Any(u => u == null || u.Daily == null
                || !ValidDate(u.Last, History.Timestamp)
                || u.Daily.Any(d => d.Value < 0 || !ValidDate(d.Key, History.Day))))
            throw new InvalidDataException("统计记录不完整。");
        return data;
    }

    internal static History Read(string path, out bool recovered)
    {
        recovered = false;
        string backup = path + ".bak";
        if (!File.Exists(path) && !File.Exists(backup)) return new History();
        if (File.Exists(path))
        {
            try { return Load(path); }
            catch (InvalidDataException)
            {
                if (!File.Exists(backup)) throw;
            }
        }

        // 先验证备份，成功后才隔离损坏文件，绝不以空记录覆盖历史。
        var history = Load(backup);
        if (File.Exists(path))
            File.Move(path, path + ".damaged-" + Guid.NewGuid().ToString("N"));
        Write(path, history);
        recovered = true;
        return history;
    }

    internal static void Write(string path, History data)
    {
        string temp = path + ".tmp";
        File.WriteAllText(temp, Serializer().Serialize(data), new UTF8Encoding(false));
        if (File.Exists(path)) File.Replace(temp, path, path + ".bak");
        else File.Move(temp, path);
    }
}
