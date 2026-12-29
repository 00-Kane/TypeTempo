using System.Drawing.Drawing2D;
using System.Globalization;
using System.Text;

namespace TypeTempo;

internal sealed class Dashboard : Form
{
    private static readonly Color Ink = Color.FromArgb(17, 47, 60);
    private static readonly Color Muted = Color.FromArgb(83, 107, 119);
    private static readonly Color Teal = Color.FromArgb(0, 118, 99);
    private static readonly Color Cloud = Color.FromArgb(242, 246, 248);
    private static readonly CultureInfo Ru = CultureInfo.GetCultureInfo("ru-RU");
    private readonly Meter meter;
    private readonly Options options;
    private readonly ComboBox period = new(), language = new();
    private readonly DataGridView table = new();
    private readonly Button pause, bars, line, accordion;
    private readonly Label note;
    private bool expanded;
    private readonly Plot plot = new();
    private readonly ToolTip help = new();
    private readonly Label unit;
    private List<(DateOnly Day, Totals Value)> series = [];
    internal event Action? Toggle;
    internal event Action? ChartSelectionChanged;
    internal event Action<Control>? Settings;

    public Dashboard(Meter meter, Options options, Icon icon)
    {
        this.meter = meter;
        this.options = options;
        Text = "TypeTempo   ·   Журнал печати";
        Icon = icon;
        StartPosition = FormStartPosition.CenterScreen;
        Font = new Font("Segoe UI", 10);
        BackColor = Cloud;
        ForeColor = Ink;
        DoubleBuffered = true;
        AutoScaleMode = AutoScaleMode.Dpi;
        AutoScaleDimensions = new SizeF(96, 96);
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        ClientSize = new Size(856, 396);

        Label Caption(string text, int x, int y, int width, int size)
        {
            var l = new Label
            {
                Text = text,
                Location = new Point(x, y),
                Size = new Size(width, 36),
                Font = new Font("Segoe UI", size, FontStyle.Bold),
                TextAlign = ContentAlignment.MiddleLeft
            };
            Controls.Add(l);
            return l;
        }
        Button ActionButton(string text, int x, int width, bool primary = false)
        {
            var b = new Button
            {
                Text = text,
                FlatStyle = FlatStyle.Flat,
                Cursor = Cursors.Hand,
                Location = new Point(x, 20),
                Size = new Size(width, 36),
                Anchor = AnchorStyles.Top | AnchorStyles.Right,
                BackColor = primary ? Teal : Color.White,
                ForeColor = primary ? Color.White : Ink
            };
            b.FlatAppearance.BorderSize = 0;
            Controls.Add(b);
            return b;
        }
        Caption("TypeTempo", 24, 18, 210, 19);
        accordion = ActionButton("▸  Показать таблицу", 24, 186);
        accordion.Name = "ToggleTable";
        accordion.Anchor = AnchorStyles.Top | AnchorStyles.Left;
        accordion.Top = 338;
        accordion.ForeColor = Teal;
        accordion.Click += (_, _) => ToggleTable();
        unit = Caption("", 228, 338, 156, 10);
        unit.ForeColor = Muted;
        bars = ActionButton("Столбцы", 224, 96);
        line = ActionButton("Линия", 322, 86);
        bars.Anchor = line.Anchor = AnchorStyles.Top | AnchorStyles.Left;
        bars.Click += (_, _) => SelectChart(false);
        line.Click += (_, _) => SelectChart(true);
        ActionButton("Экспорт CSV", 444, 122).Click += (_, _) => Export();
        pause = ActionButton("", 576, 120, true);
        pause.Click += (_, _) => Toggle?.Invoke();
        var menu = ActionButton("Настройки  ▾", 706, 126);
        menu.Click += (_, _) => Settings?.Invoke(menu);
        void Choose(ComboBox box, int x, int width, string[] items)
        {
            box.DropDownStyle = ComboBoxStyle.DropDownList;
            box.Location = new Point(x, 343);
            box.Width = width;
            box.Anchor = AnchorStyles.Right | AnchorStyles.Top;
            box.Items.AddRange(items);
            box.SelectedIndex = 0;
            box.SelectedIndexChanged += (_, _) => Reload();
            Controls.Add(box);
        }
        Choose(language, 435, 204, ["Все раскладки", "Русская", "Английская", "Другие"]);
        Choose(period, 651, 181, ["7 дней", "30 дней", "90 дней", "Всё время"]);
        plot.SetBounds(24, 76, 808, 246);
        plot.Anchor = AnchorStyles.Left | AnchorStyles.Top | AnchorStyles.Right;
        Controls.Add(plot);
        table.SetBounds(24, 388, 808, 238);
        table.Anchor = AnchorStyles.Left | AnchorStyles.Right | AnchorStyles.Top;
        table.Visible = false;
        table.BackgroundColor = Color.White;
        table.BorderStyle = BorderStyle.None;
        table.ReadOnly = true;
        table.AllowUserToAddRows = table.AllowUserToDeleteRows = table.AllowUserToResizeRows = false;
        table.RowHeadersVisible = false;
        table.EnableHeadersVisualStyles = false;
        table.ColumnHeadersBorderStyle = DataGridViewHeaderBorderStyle.None;
        table.ColumnHeadersHeightSizeMode = DataGridViewColumnHeadersHeightSizeMode.DisableResizing;
        table.ColumnHeadersDefaultCellStyle = new DataGridViewCellStyle
        {
            BackColor = Ink,
            ForeColor = Color.White,
            SelectionBackColor = Ink,
            Alignment = DataGridViewContentAlignment.MiddleCenter
        };
        table.CellBorderStyle = DataGridViewCellBorderStyle.SingleHorizontal;
        table.GridColor = Cloud;
        table.SelectionMode = DataGridViewSelectionMode.FullRowSelect;
        table.DefaultCellStyle.SelectionBackColor = Color.FromArgb(216, 245, 236);
        table.DefaultCellStyle.SelectionForeColor = Ink;
        table.DefaultCellStyle.Alignment = DataGridViewContentAlignment.MiddleCenter;
        table.AutoSizeColumnsMode = DataGridViewAutoSizeColumnsMode.Fill;
        foreach (var header in new[] { "Дата", "Зн/мин", "Знаков", "Время набора", "Правок", "Доля правок" })
        {
            int i = table.Columns.Add("c" + table.ColumnCount, header);
            table.Columns[i].SortMode = DataGridViewColumnSortMode.NotSortable;
        }
        Controls.Add(table);
        note = Caption("Правки — Backspace и Delete. Паузы дольше 3 с исключены. Прочерк — мало данных.", 24, 634, 807, 9);
        note.Visible = false;
        note.Font = new Font("Segoe UI", 9);
        note.ForeColor = Muted;
        help.SetToolTip(pause, "Приостановить или возобновить подсчёт во всех приложениях");
        Reload();
    }

    private void ToggleTable()
    {
        expanded = !expanded;
        accordion.Text = expanded ? "▾  Скрыть таблицу" : "▸  Показать таблицу";
        var area = Screen.FromControl(this).WorkingArea;
        int Px(int value) => value * DeviceDpi / 96;
        int target = expanded ? Math.Min(Px(680), area.Height - (Height - ClientSize.Height)) : Px(396);
        SuspendLayout();
        ClientSize = new Size(ClientSize.Width, target);
        if (expanded)
        {
            table.Height = Math.Max(Px(64), target - table.Top - Px(54));
            note.Top = table.Bottom + Px(8);
            if (Bottom > area.Bottom) Top = Math.Max(area.Top, area.Bottom - Height);
        }
        table.Visible = note.Visible = expanded;
        ResumeLayout(true);
        Reload();
    }

    internal void SelectChart(bool useLine)
    {
        if (options.LineChart == useLine) return;
        options.LineChart = useLine;
        ChartSelectionChanged?.Invoke();
        Reload();
    }

    public void Reload()
    {
        var today = DateOnly.FromDateTime(DateTime.Now);
        var first = meter.History.Keys.Select(k => k.Day).DefaultIfEmpty(today).Min();
        int days = period.SelectedIndex switch { 0 => 7, 1 => 30, 2 => 90, _ => Math.Max(1, today.DayNumber - first.DayNumber + 1) };
        LayoutGroup? filter = language.SelectedIndex == 0 ? null : (LayoutGroup)(language.SelectedIndex - 1);
        series = Enumerable.Range(0, days).Select(i => today.AddDays(-i))
            .Select(d => (d, meter.For(d, filter))).ToList();
        pause.Text = options.Paused ? "Продолжить" : "Пауза";
        unit.Text = options.Paused ? "Подсчёт на паузе" : "Подсчёт включён";
        unit.ForeColor = options.Paused ? Color.Sienna : Teal;
        if (expanded)
        {
            table.Columns[1].HeaderText = options.Wpm ? "WPM" : "Зн/мин";
            table.ColumnHeadersHeight = 34 * DeviceDpi / 96;
            table.RowTemplate.Height = 28 * DeviceDpi / 96;
            var top = table.FirstDisplayedScrollingRowIndex;
            table.Rows.Clear();
            foreach (var (day, t) in series)
                table.Rows.Add(day.ToString("dd MMM yyyy", Ru), t.Speed(options.Wpm), t.Printed.ToString("N0", Ru),
                    t.Time, t.Edits, t.Corrections);
            table.CurrentCell = null;
            table.ClearSelection();
            if (top > 0 && top < table.Rows.Count) table.FirstDisplayedScrollingRowIndex = top;
        }
        plot.Data = series.AsEnumerable().Reverse().ToArray();
        plot.Wpm = options.Wpm;
        plot.LineChart = options.LineChart;
        foreach (var button in new[] { bars, line })
        {
            bool selected = (button == line) == options.LineChart;
            button.BackColor = selected ? Ink : Color.White;
            button.ForeColor = selected ? Color.White : Ink;
            button.AccessibleDescription = selected ? "Выбрано" : null;
        }
        plot.Invalidate();
    }

    internal static void WriteCsv(string path, IEnumerable<(DateOnly Day, Totals Value)> data)
    {
        using var writer = new StreamWriter(path, false, new UTF8Encoding(true));
        writer.WriteLine("Дата;Знаков в минуту;WPM;Знаков;Активное время;Правок;Доля правок");
        foreach (var (day, t) in data)
            writer.WriteLine($"{day:yyyy-MM-dd};{t.Rate():0};{t.Rate(true):0};{t.Printed};{t.Time};{t.Edits};{t.Corrections}");
    }

    private void Export()
    {
        using var dialog = new SaveFileDialog { Filter = "CSV|*.csv", FileName = $"TypeTempo-{DateTime.Now:yyyy-MM-dd}.csv" };
        if (dialog.ShowDialog(this) != DialogResult.OK) return;
        try { WriteCsv(dialog.FileName, series); }
        catch (Exception e) { MessageBox.Show(this, e.Message, Text); }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) help.Dispose();
        base.Dispose(disposing);
    }

    private sealed class Plot : Control
    {
        public (DateOnly Day, Totals Value)[] Data = [];
        public bool Wpm, LineChart;
        public Plot() { DoubleBuffered = ResizeRedraw = true; BackColor = Color.White; }

        private readonly ToolTip details = new();
        private int hovered = -1;

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            float scale = DeviceDpi / 96f;
            float x = e.X / scale, y = e.Y / scale;
            int i = (int)Math.Floor((x - 56) * Data.Length / (Width / scale - 78));
            if (i < 0 || i >= Data.Length || y < 76 || y > 235) i = -1;
            if (i == hovered) return;
            hovered = i;
            if (i < 0) { details.Hide(this); return; }
            var (day, t) = Data[i];
            string unit = Wpm ? "WPM" : "зн/мин";
            details.Show($"{day:dd.MM.yyyy}    {t.Speed(Wpm)} {unit}    {t.Printed:N0} зн.    {t.Time}",
                this, e.X + 10, e.Y + 16, 5000);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hovered = -1;
            details.Hide(this);
            base.OnMouseLeave(e);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) details.Dispose();
            base.Dispose(disposing);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            if (Data.Length == 0) return;
            var g = e.Graphics;
            float scale = DeviceDpi / 96f;
            float width = Width / scale;
            g.ScaleTransform(scale, scale);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            using var title = new Font("Segoe UI", 24, FontStyle.Bold, GraphicsUnit.Pixel);
            using var label = new Font("Segoe UI", 13, FontStyle.Regular, GraphicsUnit.Pixel);
            using var ink = new SolidBrush(Ink);
            using var muted = new SolidBrush(Muted);
            using var teal = new SolidBrush(Teal);
            using var grid = new Pen(Color.FromArgb(226, 235, 238));
            var total = Data.Aggregate(default(Totals), (sum, d) => sum + d.Value);
            string[] values = [total.Speed(Wpm), total.Printed.ToString("N0", Ru), total.Time, total.Corrections];
            string[] labels = [Wpm ? "Средняя, WPM" : "Средняя, зн/мин", "Всего знаков", "Время набора", "Доля правок"];
            for (int i = 0; i < 4; i++)
            {
                float x = 20 + width * i / 4;
                g.DrawString(labels[i], label, muted, x, 14);
                g.DrawString(values[i], title, i == 0 ? teal : ink, x - 1, 34);
            }
            var rates = Data.Select(d => d.Value.Rate(Wpm)).ToArray();
            if (rates.All(r => !r.HasValue))
            {
                using var center = new StringFormat { Alignment = StringAlignment.Center };
                g.DrawString("График появится после 3 секунд активного набора", label, muted, width / 2, 145, center);
                return;
            }
            double max = Math.Max(10, Math.Ceiling((rates.Max() ?? 0) / 20) * 20);
            for (int i = 0; i < 3; i++)
            {
                g.DrawLine(grid, 56, 90 + i * 55, width - 22, 90 + i * 55);
                g.DrawString((max * (2 - i) / 2).ToString("0"), label, muted, 12, 81 + i * 55);
            }
            float step = (width - 78) / Data.Length;
            using var centerText = new StringFormat { Alignment = StringAlignment.Center };
            using var today = new SolidBrush(Color.FromArgb(0, 113, 97));
            using var previous = new SolidBrush(Color.FromArgb(89, 201, 173));
            int stride = Math.Max(1, (int)Math.Ceiling(64 / step));
            using var pen = new Pen(Teal, 2.4f) { LineJoin = LineJoin.Round };
            PointF? last = null;
            for (int i = 0; i < Data.Length; i++)
            {
                float x = 56 + step * (i + 0.5f);
                float bar = Math.Min(40, step * 0.68f);
                if (rates[i] is double rate)
                {
                    float h = Math.Max(1, (float)(110 * rate / max));
                    if (LineChart)
                    {
                        var point = new PointF(x, 200 - h);
                        if (last is PointF start) g.DrawLine(pen, start, point);
                        float radius = step >= 18 ? 4.5f : 2;
                        g.FillEllipse(today, x - radius, point.Y - radius, radius * 2, radius * 2);
                        last = point;
                    }
                    else g.FillRectangle(i == Data.Length - 1 ? today : previous, x - bar / 2, 200 - h, bar, h);
                }
                else last = null;
                if ((Data.Length - 1 - i) % stride == 0)
                    g.DrawString(Data[i].Day.ToString("dd.MM"), label, muted, x, 210, centerText);
            }
        }
    }
}
