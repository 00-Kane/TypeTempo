using TypeTempo;

internal static class Program
{
    private static int passed;
    private static void Check(bool ok, string name)
    {
        if (!ok) throw new Exception(name);
        passed++;
        Console.WriteLine("OK " + name);
    }

    [STAThread]
    private static void Main(string[] args)
    {
        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
        Application.EnableVisualStyles();
        var dir = Directory.CreateTempSubdirectory("typetempo-");
        try
        {
            var today = DateOnly.FromDateTime(DateTime.Now);
            var ru = new DayKey(today, LayoutGroup.Russian);
            var en = new DayKey(today, LayoutGroup.English);
            var meter = new Meter();
            using (var input = new InputCounter(meter))
            {
                Check(!input.Enabled, "No input registration by default");
                Check(input.Accept(65, false, false, true) == Stroke.Print &&
                    input.Accept(65, false, false, true) == Stroke.Skip &&
                    input.Accept(65, true, false, true) == Stroke.Skip, "Repeat suppression");
                Check(InputCounter.Classify(86, true, true) == Stroke.Skip, "Shortcut");
                Check(InputCounter.Classify(8, false, false) == Stroke.Edit, "Backspace");
                Check(InputCounter.Classify(112, false, true) == Stroke.Skip, "Function key");
            }
            for (int i = 0; i <= 20; i++) meter.Record(Stroke.Print, ru, 200 * i);
            Check(meter.For(today).Rate() == 300 && meter.For(today).Rate(true) == 60, "Active CPM and WPM");
            meter.Record(Stroke.Print, ru, 8000);
            Check(meter.For(today) == new Totals(22, 0, 20, 4000), "Idle gap omitted");
            meter.Record(Stroke.Edit, ru, 8500);
            Check(meter.For(today) == new Totals(22, 1, 20, 4500), "Edit adds time, not a character");
            meter.Record(Stroke.Print, en, 8900);
            Check(meter.For(today, LayoutGroup.English).Rate() == null, "Layout boundary and short samples");
            Check(meter.Recent(19000, 10) == default && meter.Recent(19000, 60).Printed == 23, "Independent windows");
            meter.Break();
            meter.Record(Stroke.Print, en, 9100);
            Check(meter.For(today).Millis == 4500 && meter.Recent(9200, 60).Printed == 1, "Pause resets burst");
            meter.Record(Stroke.Print, new(today.AddDays(1), LayoutGroup.English), 9500);
            Check(meter.Recent(9600, 60).Printed == 1 && meter.For(today.AddDays(1)).Millis == 0, "Midnight");
            var db = Path.Combine(dir.FullName, "тест.db");
            using (var storage = new Storage(db))
            {
                storage.Flush(meter);
                meter.Record(Stroke.Print, en, 9900);
                storage.Flush(meter);
                Check(meter.Dirty.Count == 0, "Flush and upsert");
            }
            using (var storage = new Storage(db))
            {
                var restored = new Meter();
                storage.Load(restored);
                Check(restored.History.Count == 3 && restored.For(today) == meter.For(today), "SQLite restart");
                storage.Clear(restored);
                storage.Load(restored);
                Check(restored.History.Count == 0, "Delete history");
            }
            var options = new Options();
            Check(options.Mode == DisplayMode.Minute && options.Refresh == 60, "Minute default");
            options.Mode = DisplayMode.Day;
            Check(options.Refresh == 300, "Day default");
            options.Interval = 30;
            options.Paused = true;
            var path = Path.Combine(dir.FullName, "settings.json");
            options.Save(path);
            Check(Options.Load(path) is { Refresh: 30, Paused: true }, "Settings survive restart");
            Dashboard.WriteCsv(path, [(today, meter.For(today))]);
            Check(File.ReadAllLines(path).Length == 2 && File.ReadAllLines(path)[1].Split(';').Length == 7, "CSV");
            if (args.Length > 0) Preview(args[0]);
            Console.WriteLine($"Passed {passed} checks");
        }
        finally { dir.Delete(true); }
    }

    private static void Preview(string folder)
    {
        Directory.CreateDirectory(folder);
        var meter = new Meter();
        var options = new Options();
        using var icon = new Icon("src/tempo.ico");
        using var board = new Dashboard(meter, options, icon);
        using var widget = new Widget(options);
        void Render(Control c, string file)
        {
            c.CreateControl();
            using var bitmap = new Bitmap(c.Width, c.Height);
            c.DrawToBitmap(bitmap, new Rectangle(Point.Empty, c.Size));
            bitmap.Save(Path.Combine(folder, file + ".png"));
        }
        board.Opacity = 0;
        board.ShowInTaskbar = false;
        board.StartPosition = FormStartPosition.Manual;
        board.Location = new Point(-12000, -12000);
        board.Show();
        Application.DoEvents();
        Render(board, "empty");
        int[] sample = [244, 231, 251, 217, 227, 209, 199];
        for (int i = 0; i < sample.Length; i++)
        {
            int min = 24 + i * 3;
            int timed = sample[i] * min;
            meter.History[new(DateOnly.FromDateTime(DateTime.Today).AddDays(-i), LayoutGroup.Russian)] =
                new(timed + 23, (int)(timed * (.036 + i * .003)), timed, min * 60000);
        }
        board.Reload();
        Render(board, "journal");
        int saves = 0;
        var settings = Path.Combine(folder, "settings.json");
        board.ChartSelectionChanged += () => { options.Save(settings); saves++; };
        board.SelectChart(true);
        Check(Options.Load(settings).LineChart && saves == 1, "Line style persistence");
        Render(board, "line");
        var button = (Button)board.Controls["ToggleTable"]!;
        var grid = board.Controls.OfType<DataGridView>().Single();
        var compact = board.Height;
        Check(!grid.Visible && grid.Rows.Count == 0, "Collapsed by default");
        button.PerformClick();
        board.Reload();
        Check(grid.Visible && grid.Rows.Count == 7 && board.Height > compact, "Expand and refresh");
        Render(board, "expanded");
        button.PerformClick();
        Check(!grid.Visible && board.Height == compact && options.LineChart, "Collapse without resetting chart");
        Check(!File.ReadAllBytes(Path.Combine(folder, "line.png")).SequenceEqual(
            File.ReadAllBytes(Path.Combine(folder, "journal.png"))), "Two distinct charts");
        meter.History.Remove(new(DateOnly.FromDateTime(DateTime.Today.AddDays(-3)), LayoutGroup.Russian));
        board.Reload();
        Render(board, "gap");
        board.SelectChart(false);
        Check(!Options.Load(settings).LineChart && saves == 2, "Back to columns");
        board.Hide();
        widget.UpdateValue("244", true);
        Render(widget, "widget");
        Check(!widget.Visible && !board.Visible, "Offscreen preview");
    }
}
