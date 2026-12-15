using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

[assembly: DefaultDllImportSearchPaths(DllImportSearchPath.System32)]

internal static class Report
{
    const string Sqlite = "winsqlite3.dll";
    const int ReadOnly = 1, Row = 100, Done = 101;

    [DllImport(Sqlite)] static extern int sqlite3_open_v2(byte[] file, out IntPtr db, int mode, IntPtr vfs);
    [DllImport(Sqlite)] static extern int sqlite3_close(IntPtr db);
    [DllImport(Sqlite)] static extern int sqlite3_busy_timeout(IntPtr db, int ms);
    [DllImport(Sqlite)] static extern int sqlite3_prepare_v2(IntPtr db, string sql, int len, out IntPtr stmt, IntPtr tail);
    [DllImport(Sqlite)] static extern int sqlite3_step(IntPtr stmt);
    [DllImport(Sqlite)] static extern IntPtr sqlite3_column_text16(IntPtr stmt, int column);
    [DllImport(Sqlite)] static extern int sqlite3_column_int(IntPtr stmt, int column);
    [DllImport(Sqlite)] static extern int sqlite3_finalize(IntPtr stmt);

    static string Text(IntPtr row, int column)
    {
        return Marshal.PtrToStringUni(sqlite3_column_text16(row, column));
    }

    static void Check(int code)
    {
        if (code != 0) throw new IOException("无法读取 counts.db，SQLite 错误码 " + code);
    }

    static void Query(IntPtr db, string sql, Action<IntPtr> read)
    {
        IntPtr stmt;
        Check(sqlite3_prepare_v2(db, sql, -1, out stmt, IntPtr.Zero));
        try
        {
            int result;
            while ((result = sqlite3_step(stmt)) == Row) read(stmt);
            if (result != Done) Check(result);
        }
        finally { sqlite3_finalize(stmt); }
    }

    internal static History Read(string folder, out string[] names, out bool recovered)
    {
        // 每次从旧文件的独立快照开始合并，既不写回合计，也不会重复累加。
        History history = HistoryFile.Read(Path.Combine(folder, "history.json"), out recovered);
        var current = new List<string>();
        byte[] file = Encoding.UTF8.GetBytes(Path.Combine(folder, "counts.db") + "\0");
        IntPtr db;
        int code = sqlite3_open_v2(file, out db, ReadOnly, IntPtr.Zero);
        try
        {
            Check(code);
            Check(sqlite3_busy_timeout(db, 500));
            Query(db, "BEGIN", null);
            Query(db, "SELECT started FROM info WHERE id=1", row =>
            {
                string start = Text(row, 0);
                if (String.CompareOrdinal(start, history.Started) < 0) history.Started = start;
            });
            Query(db, "SELECT name,firstSeen,present FROM icons", row =>
            {
                string name = Text(row, 0), first = Text(row, 1), previous;
                if (!history.FirstSeen.TryGetValue(name, out previous) ||
                    String.CompareOrdinal(first, previous) < 0) history.FirstSeen[name] = first;
                if (sqlite3_column_int(row, 2) != 0) current.Add(name);
            });
            Query(db, "SELECT name,day,hits,last FROM daily", row =>
            {
                string name = Text(row, 0), day = Text(row, 1), last = Text(row, 3);
                Usage usage;
                if (!history.Icons.TryGetValue(name, out usage)) history.Icons.Add(name, usage = new Usage());
                int old;
                usage.Daily.TryGetValue(day, out old);
                usage.Daily[day] = checked(old + sqlite3_column_int(row, 2));
                if (String.CompareOrdinal(last, usage.Last) > 0) usage.Last = last;
            });
            Query(db, "COMMIT", null);
        }
        finally { if (db != IntPtr.Zero) sqlite3_close(db); }
        names = current.ToArray();
        return history;
    }
}
