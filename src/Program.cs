using Microsoft.Win32;

namespace TypeTempo;

internal static class Program
{
    [STAThread]
    private static void Main(string[] args)
    {
        ApplicationConfiguration.Initialize();
        if (args is ["--check"] or ["--check-idle"])
        {
            // Exercise the packaged desktop and SQLite runtime without registering for input.
            var check = Directory.CreateTempSubdirectory("TypeTempo-check-");
            try
            {
                new Options { Paused = true, Mode = DisplayMode.Hidden }
                    .Save(Path.Combine(check.FullName, "settings.json"));
                using var probe = new TempoApp(check.FullName);
                using var stop = new System.Windows.Forms.Timer { Interval = args[0] == "--check" ? 250 : 20000 };
                stop.Tick += (_, _) => probe.ExitThread();
                stop.Start();
                Application.Run(probe);
            }
            catch { Environment.ExitCode = 1; }
            finally { check.Delete(true); }
            return;
        }
        using var single = new Mutex(true, @"Local\TypeTempo.Desktop", out bool first);
        if (!first)
        {
            MessageBox.Show("TypeTempo уже работает. Нажмите значок рядом с часами, чтобы открыть журнал.", "TypeTempo");
            return;
        }
        try
        {
            string folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TypeTempo");
            Directory.CreateDirectory(folder);
            var path = Path.Combine(folder, "settings.json");
            bool welcome = !File.Exists(path);
            if (welcome && MessageBox.Show(
                "Считать скорость набора во всех приложениях?\n\n" +
                "В журнале останутся только дневные суммы по раскладкам. Текст, порядок клавиш и названия окон не сохраняются. " +
                "Нажатия в играх и полях паролей тоже могут влиять на суммы.\n\n" +
                "Левый щелчок открывает журнал. Правый — паузу, настройки и выход. Виджет можно перетаскивать.\n\n" +
                "Автозапуск по умолчанию выключен.",
                "TypeTempo  ·  Первый запуск", MessageBoxButtons.YesNo, MessageBoxIcon.Information,
                MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
            using var app = new TempoApp(folder);
            if (welcome) app.Open();
            Application.Run(app);
        }
        catch (Exception ex) { MessageBox.Show(ex.Message, "TypeTempo", MessageBoxButtons.OK, MessageBoxIcon.Error); }
    }
}

internal sealed class TempoApp : ApplicationContext
{
    private readonly string path;
    private readonly Options options;
    private readonly Meter meter = new();
    private readonly Storage storage;
    private readonly InputCounter input;
    private readonly Widget widget;
    private readonly ContextMenuStrip menu = new();
    private readonly NotifyIcon tray;
    private readonly Icon icon;
    private readonly System.Windows.Forms.Timer timer = new() { Interval = 1000 };
    private Dashboard? dashboard;
    private long nextUpdate, nextSave;
    private DateOnly day = DateOnly.FromDateTime(DateTime.Now);
    private bool saveFailed;
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

    internal TempoApp(string folder)
    {
        path = Path.Combine(folder, "settings.json");
        options = Options.Load(path);
        storage = new Storage(Path.Combine(folder, "daily.db"));
        storage.Load(meter);
        icon = Icon.ExtractAssociatedIcon(Environment.ProcessPath!) ?? (Icon)SystemIcons.Application.Clone();
        input = new InputCounter(meter);
        widget = new Widget(options) { ContextMenuStrip = menu };
        _ = widget.Handle; // marshal session and monitor events even in hidden mode
        widget.Open += Open;
        widget.MovedByUser += Save;
        tray = new NotifyIcon { Icon = icon, Text = "TypeTempo", Visible = true, ContextMenuStrip = menu };
        tray.MouseClick += (_, e) => { if (e.Button == MouseButtons.Left) Open(); };
        BuildMenu();
        timer.Tick += (_, _) => Tick();
        SystemEvents.DisplaySettingsChanged += ScreenChanged;
        SystemEvents.SessionEnding += SessionEnding;
        Apply();
        timer.Start();
    }

    private void ScreenChanged(object? sender, EventArgs e)
    {
        if (widget.IsHandleCreated && !widget.IsDisposed) widget.BeginInvoke(widget.ResizeWidget);
    }
    private void SessionEnding(object? sender, SessionEndingEventArgs e)
    {
        if (widget.IsHandleCreated && !widget.IsDisposed) widget.Invoke(Flush);
    }

    public void Open()
    {
        if (dashboard == null || dashboard.IsDisposed)
        {
            dashboard = new Dashboard(meter, options, icon);
            dashboard.Toggle += Toggle;
            dashboard.ChartSelectionChanged += Save;
            dashboard.Settings += b => menu.Show(b, new Point(0, b.Height));
        }
        dashboard.Reload();
        if (!dashboard.Visible) dashboard.Show();
        dashboard.WindowState = FormWindowState.Normal;
        dashboard.Activate();
    }

    private void Save()
    {
        try { options.Save(path); }
        catch (Exception e) { MessageBox.Show(e.Message, "Не удалось сохранить настройки"); }
    }

    private void Flush()
    {
        try { storage.Flush(meter); saveFailed = false; }
        catch (IOException)
        {
            if (!saveFailed) tray.ShowBalloonTip(5000, "TypeTempo", "Не удалось записать журнал. Повтор через 5 секунд.", ToolTipIcon.Warning);
            saveFailed = true;
        }
    }

    private void Apply()
    {
        try { input.Enable(!options.Paused); }
        catch (Exception e)
        {
            options.Paused = !input.Enabled;
            MessageBox.Show(e.Message, "Не удалось изменить состояние счётчика");
        }
        Save();
        if (options.Mode == DisplayMode.Hidden) widget.Hide();
        else
        {
            widget.ResizeWidget();
            if (!widget.Visible) widget.Show();
        }
        nextUpdate = nextSave = 0;
        Tick();
    }

    private void Tick()
    {
        long now = Environment.TickCount64;
        var today = DateOnly.FromDateTime(DateTime.Now);
        if (day != today)
        {
            day = today;
            input.Reset();
            nextSave = nextUpdate = 0;
        }
        if (now >= nextSave)
        {
            Flush();
            if (dashboard is { IsDisposed: false, Visible: true }) dashboard.Reload();
            nextSave = now + 5000;
        }
        if (now < nextUpdate) return;
        nextUpdate = now + options.Refresh * 1000L;
        var total = meter.For(day);
        var value = options.Mode switch
        {
            DisplayMode.Live => meter.Recent(now, 10),
            DisplayMode.Minute => meter.Recent(now, 60),
            _ => total
        };
        string unit = options.Wpm ? "WPM" : "зн/мин";
        string speed = value.Speed(options.Wpm);
        tray.Text = options.Paused ? "TypeTempo  ·  Пауза" :
            $"TypeTempo  ·  За день {total.Speed(options.Wpm)} {unit}  ·  {total.Printed:N0} зн.";
        widget.UpdateValue(speed, value.Printed > 0);
    }

    private void Toggle()
    {
        options.Paused = !options.Paused;
        Apply();
    }

    private static bool StartsWithWindows()
    {
        using var key = Registry.CurrentUser.OpenSubKey(RunKey);
        return key?.GetValue("TypeTempo") as string == $"\"{Environment.ProcessPath}\"";
    }

    private void BuildMenu()
    {
        ToolStripMenuItem Add(string name, Action action, ToolStripMenuItem? parent = null, Func<bool>? check = null)
        {
            var item = new ToolStripMenuItem(name);
            item.Click += (_, _) =>
            {
                try { action(); }
                catch (Exception e) { MessageBox.Show(e.Message, "TypeTempo"); }
            };
            (parent?.DropDownItems ?? menu.Items).Add(item);
            if (check != null) menu.Opening += (_, _) => item.Checked = check();
            return item;
        }
        Add("Открыть журнал", Open);
        var pause = Add("Пауза", Toggle);
        menu.Opening += (_, _) => pause.Text = options.Paused ? "Продолжить подсчёт" : "Пауза";
        menu.Items.Add(new ToolStripSeparator());
        var display = Add("Виджет", () => { });
        string[] modes = ["Текущая скорость · 10 с", "Средняя за минуту", "Средняя за день", "Только значок", "Скрыть виджет"];
        foreach (var mode in Enum.GetValues<DisplayMode>())
            Add(modes[(int)mode], () => { options.Mode = mode; options.Interval = 0; Apply(); }, display, () => options.Mode == mode);
        var interval = Add("Обновлять показания", () => { });
        foreach (int seconds in new[] { 0, 1, 5, 10, 30, 60, 120, 300 })
            Add(seconds == 0 ? "По умолчанию" : seconds >= 60 ? $"Раз в {seconds / 60} мин" : $"Раз в {seconds} с",
                () => { options.Interval = seconds; Apply(); }, interval, () => options.Interval == seconds);
        Add("Слова в минуту (WPM)", () => { options.Wpm = !options.Wpm; Apply(); }, check: () => options.Wpm);
        Add("Цветной индикатор", () => { options.Colors = !options.Colors; Apply(); }, check: () => options.Colors);
        Add("Вернуть виджет к панели задач", () =>
        {
            options.X = options.Y = null;
            if (options.Mode == DisplayMode.Hidden) options.Mode = DisplayMode.Minute;
            Apply();
        });
        Add("Запускать при входе в Windows", () =>
        {
            using var key = Registry.CurrentUser.CreateSubKey(RunKey);
            if (StartsWithWindows()) key.DeleteValue("TypeTempo", false);
            else key.SetValue("TypeTempo", $"\"{Environment.ProcessPath}\"");
        }, check: StartsWithWindows);
        menu.Items.Add(new ToolStripSeparator());
        Add("Очистить журнал…", () =>
        {
            if (MessageBox.Show("Удалить статистику за все дни без возможности восстановления?", "TypeTempo",
                MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
            storage.Clear(meter);
            Apply();
        });
        Add("Выход", ExitThread);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            SystemEvents.DisplaySettingsChanged -= ScreenChanged;
            SystemEvents.SessionEnding -= SessionEnding;
            timer.Dispose();
            input.Dispose();
            Flush();
            dashboard?.Dispose();
            widget.Dispose();
            tray.Dispose();
            menu.Dispose();
            icon.Dispose();
            storage.Dispose();
        }
        base.Dispose(disposing);
    }
}
