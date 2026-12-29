using System.ComponentModel;
using System.Runtime.InteropServices;

namespace TypeTempo;

internal sealed class InputCounter(Meter meter) : NativeWindow, IDisposable
{
    // Only current down/up state, for repeat suppression. No key names or text.
    private readonly bool[] held = new bool[256];
    internal bool Enabled { get; private set; }

    internal void Enable(bool enable)
    {
        if (Enabled == enable) return;
        if (Handle == 0) CreateHandle(new CreateParams { Parent = new IntPtr(-3) }); // HWND_MESSAGE
        var device = new Device(1, 6, enable ? 0x2100u : 1u, enable ? Handle : 0);
        if (!RegisterRawInputDevices(ref device, 1, (uint)Marshal.SizeOf<Device>()))
            throw new Win32Exception(Marshal.GetLastWin32Error());
        Enabled = enable;
        Reset();
    }

    internal void Reset()
    {
        Array.Clear(held);
        meter.Break();
    }

    internal static Stroke Classify(int key, bool shortcut, bool numeric) => shortcut ? Stroke.Skip : key switch
    {
        8 or 46 => Stroke.Edit,
        32 or >= 48 and <= 57 or >= 65 and <= 90 or >= 106 and <= 111
            or >= 186 and <= 192 or >= 219 and <= 223 or 226 => Stroke.Print,
        >= 96 and <= 105 when numeric => Stroke.Print,
        _ => Stroke.Skip
    };

    internal Stroke Accept(int key, bool up, bool shortcut, bool numeric)
    {
        if (key is <= 0 or >= 255) return Stroke.Skip;
        bool repeat = held[key];
        held[key] = !up;
        return up || repeat ? Stroke.Skip : Classify(key, shortcut, numeric);
    }

    protected override void WndProc(ref Message m)
    {
        if (Enabled && m.Msg == 0xFE) Reset(); // WM_INPUT_DEVICE_CHANGE
        if (Enabled && m.Msg == 0xFF) // WM_INPUT
        {
            uint size = (uint)Marshal.SizeOf<Packet>();
            if (GetRawInputData(m.LParam, 0x10000003, out var p, ref size, (uint)Marshal.SizeOf<Header>()) == size
                && p.Head.Kind == 1 && p.Head.Device != 0 && p.Scan != 255)
            {
                bool shortcut = held[17] || held[18] || held[91] || held[92] || held[162] || held[163] || held[164] || held[165];
                var stroke = Accept(p.Key, (p.Flags & 1) != 0, shortcut, p.Key is >= 96 and <= 105 && Control.IsKeyLocked(Keys.NumLock));
                if (stroke != Stroke.Skip)
                {
                    uint thread = GetWindowThreadProcessId(GetForegroundWindow(), 0);
                    var group = ((long)GetKeyboardLayout(thread) & 0x3ff) switch
                    {
                        25 => LayoutGroup.Russian,
                        9 => LayoutGroup.English,
                        _ => LayoutGroup.Other
                    };
                    meter.Record(stroke, new(DateOnly.FromDateTime(DateTime.Now), group), Environment.TickCount64);
                }
            }
        }
        base.WndProc(ref m);
    }

    public void Dispose()
    {
        if (Enabled) Enable(false);
        if (Handle != 0) DestroyHandle();
    }

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct Device(ushort Page, ushort Usage, uint Flags, nint Target);
    [StructLayout(LayoutKind.Sequential)]
    private struct Header { public uint Kind, Size; public nint Device, WParam; }
    [StructLayout(LayoutKind.Sequential)]
    private struct Packet
    {
        public Header Head;
        public ushort Scan, Flags, Reserved, Key;
        public uint Message, Extra;
    }

    [DllImport("user32", SetLastError = true)]
    private static extern bool RegisterRawInputDevices(ref Device device, uint count, uint size);
    [DllImport("user32")]
    private static extern uint GetRawInputData(nint input, uint command, out Packet data, ref uint size, uint headerSize);
    [DllImport("user32")] private static extern nint GetForegroundWindow();
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(nint window, nint process);
    [DllImport("user32")] private static extern nint GetKeyboardLayout(uint thread);
}
