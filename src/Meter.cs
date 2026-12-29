namespace TypeTempo;

internal enum LayoutGroup { Russian, English, Other }
internal enum DisplayMode { Live, Minute, Day, Icon, Hidden }
internal enum Stroke { Skip, Print, Edit }

internal readonly record struct Totals(long Printed, long Edits, long Timed, long Millis)
{
    public static Totals operator +(Totals a, Totals b) =>
        new(a.Printed + b.Printed, a.Edits + b.Edits, a.Timed + b.Timed, a.Millis + b.Millis);

    // Exclude the untimed first stroke of each burst only from the rate.
    public double? Rate(bool wpm = false) =>
        Millis < 3000 ? null : Timed * (wpm ? 12000.0 : 60000.0) / Millis;
    public string Speed(bool wpm) => Rate(wpm)?.ToString("0") ?? "—";
    public string Time => $"{Millis / 3600000}:{Millis / 60000 % 60:00}:{Millis / 1000 % 60:00}";
    public string Corrections => Printed + Edits == 0 ? "—" : $"{100.0 * Edits / (Printed + Edits):0.0}%";
}

internal readonly record struct DayKey(DateOnly Day, LayoutGroup Layout);

internal sealed class Meter
{
    public const int GapMs = 3000;
    public Dictionary<DayKey, Totals> History { get; } = new();
    public HashSet<DayKey> Dirty { get; } = new();
    private readonly Dictionary<long, Totals> seconds = new();
    private long? previous;
    private DayKey lastKey;

    public void Break()
    {
        previous = null;
        seconds.Clear();
    }

    public void Record(Stroke stroke, DayKey key, long ticks)
    {
        if (stroke == Stroke.Skip) return;
        if (lastKey.Day != key.Day) Break();
        long elapsed = previous.HasValue && lastKey == key ? ticks - previous.Value : 0;
        if (elapsed < 0 || elapsed > GapMs) elapsed = 0;
        previous = ticks;
        lastKey = key;
        bool print = stroke == Stroke.Print;
        var delta = new Totals(print ? 1 : 0, print ? 0 : 1, print && elapsed > 0 ? 1 : 0, elapsed);
        History[key] = History.GetValueOrDefault(key) + delta;
        Dirty.Add(key);
        long second = ticks / 1000;
        seconds[second] = seconds.GetValueOrDefault(second) + delta;
        if (seconds.Count > 60)
            foreach (long stale in seconds.Keys.Where(s => s <= second - 60).ToArray())
                seconds.Remove(stale);
    }

    public Totals Recent(long ticks, int window)
    {
        long end = ticks / 1000;
        Totals sum = default;
        foreach (var (second, part) in seconds)
            if (second > end - window && second <= end) sum += part;
        return sum;
    }

    public Totals For(DateOnly day, LayoutGroup? filter = null)
    {
        Totals sum = default;
        foreach (var group in Enum.GetValues<LayoutGroup>())
            if (filter == null || group == filter) sum += History.GetValueOrDefault(new(day, group));
        return sum;
    }
}
