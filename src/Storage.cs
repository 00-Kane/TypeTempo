using System.Runtime.InteropServices;
using System.Text.Json;
using System.Globalization;

namespace TypeTempo;

internal sealed class Options
{
    public DisplayMode Mode { get; set; } = DisplayMode.Minute;
    public bool LineChart { get; set; }
    public bool Colors { get; set; } = true;
    public bool Wpm { get; set; }
    public bool Paused { get; set; }
    public int Interval { get; set; }
    public int? X { get; set; }
    public int? Y { get; set; }
    public int Refresh => Interval > 0 ? Interval : Mode switch
    {
        DisplayMode.Minute => 60,
        DisplayMode.Day => 300,
        _ => 1
    };

    public static Options Load(string file)
    {
        if (!File.Exists(file)) return new();
        try { return JsonSerializer.Deserialize<Options>(File.ReadAllText(file)) ?? new(); }
        catch (JsonException) { return new() { Paused = true }; }
    }

    public void Save(string file)
    {
        File.WriteAllText(file + ".tmp", JsonSerializer.Serialize(this));
        File.Move(file + ".tmp", file, true);
    }
}

// Windows ships SQLite. Only numeric aggregate values enter the database.
internal sealed class Storage : IDisposable
{
    private nint db;
    public Storage(string path)
    {
        try
        {
            if (sqlite3_open16(path, out db) != 0) throw new IOException("Не удалось открыть журнал.");
            Execute("""
                CREATE TABLE IF NOT EXISTS daily (
                    day INTEGER NOT NULL, lang INTEGER NOT NULL, printed INTEGER NOT NULL,
                    edits INTEGER NOT NULL, timed INTEGER NOT NULL, millis INTEGER NOT NULL,
                    PRIMARY KEY(day,lang)
                ) WITHOUT ROWID;
                """);
        }
        catch { Dispose(); throw; }
    }

    public void Load(Meter meter)
    {
        Execute("SELECT day,lang,printed,edits,timed,millis FROM daily", (_, count, values, _) =>
        {
            long Column(int i) => long.Parse(Marshal.PtrToStringUTF8(Marshal.ReadIntPtr(values, i * IntPtr.Size))!,
                CultureInfo.InvariantCulture);
            try
            {
                meter.History[new(DateOnly.FromDayNumber((int)Column(0)), (LayoutGroup)Column(1))] =
                    new(Column(2), Column(3), Column(4), Column(5));
                return 0;
            }
            catch { return 1; } // Never let an exception cross the native callback.
        });
    }

    public void Flush(Meter meter)
    {
        if (meter.Dirty.Count == 0) return;
        Execute("BEGIN IMMEDIATE");
        try
        {
            foreach (var key in meter.Dirty)
            {
                var t = meter.History[key];
                Execute(FormattableString.Invariant(
                    $"INSERT OR REPLACE INTO daily VALUES ({key.Day.DayNumber},{(int)key.Layout},{t.Printed},{t.Edits},{t.Timed},{t.Millis})"));
            }
            Execute("COMMIT");
            meter.Dirty.Clear();
        }
        catch { Execute("ROLLBACK"); throw; }
    }

    public void Clear(Meter meter)
    {
        Execute("DELETE FROM daily");
        meter.Dirty.Clear();
        meter.History.Clear();
        meter.Break();
    }

    private void Execute(string sql, Row? callback = null)
    {
        if (sqlite3_exec(db, sql, callback, 0, 0) != 0)
            throw new IOException("Ошибка SQLite. " + Marshal.PtrToStringUTF8(sqlite3_errmsg(db)));
    }

    public void Dispose()
    {
        if (db != 0) sqlite3_close(db);
        db = 0;
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int Row(nint data, int count, nint values, nint names);
    [DllImport("winsqlite3", ExactSpelling = true, CharSet = CharSet.Unicode, CallingConvention = CallingConvention.Cdecl)]
    private static extern int sqlite3_open16(string file, out nint database);
    [DllImport("winsqlite3", CallingConvention = CallingConvention.Cdecl)]
    private static extern int sqlite3_exec(nint database, [MarshalAs(UnmanagedType.LPUTF8Str)] string sql, Row? callback, nint data, nint error);
    [DllImport("winsqlite3", CallingConvention = CallingConvention.Cdecl)]
    private static extern nint sqlite3_errmsg(nint database);
    [DllImport("winsqlite3", CallingConvention = CallingConvention.Cdecl)]
    private static extern int sqlite3_close(nint database);
}
