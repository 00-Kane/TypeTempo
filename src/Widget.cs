using System.Drawing.Drawing2D;

namespace TypeTempo;

internal sealed class Widget : Form
{
    private readonly Options options;
    private Point? drag;
    private Point origin;
    private bool moved;
    private string number = "—";
    private bool active;
    private readonly ToolTip hint = new();
    internal event Action? Open;
    internal event Action? MovedByUser;

    public Widget(Options options)
    {
        this.options = options;
        FormBorderStyle = FormBorderStyle.None;
        ShowInTaskbar = false;
        StartPosition = FormStartPosition.Manual;
        DoubleBuffered = true;
        TopMost = true;
        Cursor = Cursors.Hand;
        BackColor = Color.FromArgb(17, 47, 60);
        Text = "TypeTempo";
        DpiChanged += (_, _) => ResizeWidget();
        ResizeWidget();
    }

    protected override bool ShowWithoutActivation => true;
    protected override CreateParams CreateParams
    {
        get
        {
            var p = base.CreateParams;
            p.ExStyle |= 0x08000000 | 0x80; // WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            return p;
        }
    }

    public void ResizeWidget()
    {
        var scale = DeviceDpi / 96f;
        Size = new Size((int)((options.Mode == DisplayMode.Icon ? 34 : 116) * scale), (int)(32 * scale));
        using var path = new GraphicsPath();
        path.AddRoundedRectangle(new Rectangle(0, 0, Width, Height), new Size(Height / 2, Height / 2));
        Region = new Region(path);
        var area = Screen.PrimaryScreen!.WorkingArea;
        var desired = new Point(options.X ?? area.Right - Width - 14, options.Y ?? area.Bottom - Height - 12);
        Location = KeepVisible(desired);
        hint.SetToolTip(this, "ЛКМ — журнал    ПКМ — меню    Перетащите для перемещения");
        Invalidate();
    }

    private Point KeepVisible(Point point)
    {
        var bounds = Screen.FromPoint(point).Bounds;
        return new(Math.Clamp(point.X, bounds.Left, bounds.Right - Width),
            Math.Clamp(point.Y, bounds.Top, bounds.Bottom - Height));
    }

    public void UpdateValue(string speed, bool isActive)
    {
        number = speed;
        active = isActive;
        Invalidate();
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.ScaleTransform(DeviceDpi / 96f, DeviceDpi / 96f);
        var accent = options.Colors && !options.Paused &&
            (active || options.Mode == DisplayMode.Icon) ? Color.FromArgb(84, 228, 189) : Color.LightGray;
        using var pulse = new Pen(accent, 2.6f) { StartCap = LineCap.Round, EndCap = LineCap.Round };
        if (options.Paused)
        {
            g.DrawLine(pulse, 13, 11, 13, 21);
            g.DrawLine(pulse, 20, 11, 20, 21);
        }
        else
        {
            int[] h = [3, 8, 5, 9];
            for (int i = 0; i < h.Length; i++) g.DrawLine(pulse, 10 + i * 4, 16 - h[i], 10 + i * 4, 16 + h[i]);
        }
        if (options.Mode == DisplayMode.Icon) return;
        using var large = new Font("Segoe UI", 16, FontStyle.Bold, GraphicsUnit.Pixel);
        using var small = new Font("Segoe UI", 10, FontStyle.Regular, GraphicsUnit.Pixel);
        using var center = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center };
        if (options.Paused) g.DrawString("Пауза", large, Brushes.White, new RectangleF(27, 0, 78, 31), center);
        else
        {
            g.DrawString(number, large, Brushes.White, new RectangleF(25, 0, 45, 31), center);
            g.DrawString(options.Wpm ? "WPM" : "зн/мин", small, Brushes.WhiteSmoke, new RectangleF(65, 1, 45, 32), center);
        }
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        base.OnMouseDown(e);
        if (e.Button != MouseButtons.Left) return;
        drag = Cursor.Position;
        origin = Location;
        moved = false;
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        if (drag is not Point start || e.Button != MouseButtons.Left) return;
        var pos = Cursor.Position;
        var delta = new Size(pos.X - start.X, pos.Y - start.Y);
        if (!moved && Math.Abs(delta.Width) + Math.Abs(delta.Height) < 5) return;
        moved = true;
        Location = KeepVisible(origin + delta);
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        base.OnMouseUp(e);
        if (e.Button != MouseButtons.Left || drag == null) return;
        drag = null;
        if (moved)
        {
            options.X = Left;
            options.Y = Top;
            MovedByUser?.Invoke();
        }
        else Open?.Invoke();
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) hint.Dispose();
        base.Dispose(disposing);
    }
}
