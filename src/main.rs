#![windows_subsystem = "windows"]
mod desktop;
mod i18n;
use i18n::{ui, Language};
mod meter;
mod paint;
mod store;
use meter::{Held, Meter, Reading, Total};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    fs,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::*, SystemInformation::*, Threading::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Input::*, Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 1;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn dialog(text: &str, ask: bool) -> bool {
    unsafe {
        let flags = if ask {
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION
        } else {
            MB_OK | MB_ICONINFORMATION
        };
        let flags = if i18n::rtl() {
            flags | MB_RTLREADING | MB_RIGHT
        } else {
            flags
        };
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("TypeTempo").as_ptr(),
            flags,
        ) == IDYES
    }
}
fn today() -> i32 {
    unsafe {
        let mut t = zeroed();
        GetLocalTime(&mut t);
        time::Date::from_calendar_date(
            t.wYear.into(),
            (t.wMonth as u8).try_into().unwrap(),
            t.wDay as u8,
        )
        .unwrap()
        .to_julian_day()
            - 1721426
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
struct Options {
    language: Option<Language>,
    mode: usize,
    hidden: bool,
    interval: u64,
    paused: bool,
    wpm: bool,
    colors: bool,
    line_chart: bool,
    pos: Option<(i32, i32)>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            language: None,
            mode: 1,
            hidden: false,
            interval: 0,
            paused: false,
            wpm: false,
            colors: true,
            line_chart: false,
            pos: None,
        }
    }
}
impl Options {
    fn from_settings(bytes: &[u8]) -> Result<Self, String> {
        let mut opt: Self =
            serde_json::from_slice(bytes).map_err(|_| ui().settings_error.to_owned())?;
        // Older builds stored "hidden" as a fifth display mode.
        if opt.mode == 4 {
            opt.mode = Self::default().mode;
            opt.hidden = true;
        }
        Ok(opt)
    }
    fn delay(&self) -> u64 {
        if self.interval != 0 {
            self.interval.min(300)
        } else {
            match self.mode {
                1 => 60,
                2 => 300,
                _ => 1,
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Run {
    Normal,
    Idle,
    Active,
    Preview,
}
struct App {
    dir: PathBuf,
    opt: Options,
    db: store::Db,
    meter: Meter,
    held: Held,
    run: Run,
    step: u64,
    start: Instant,
    next_draw: u64,
    next_save: u64,
    day: i32,
    current: Reading,
    lang: u8,
    period: usize,
    expanded: bool,
    offset: usize,
    dpi: i32,
    widget: HWND,
    dashboard: HWND,
    icon: HICON,
    registered: bool,
    tray_msg: u32,
    drag: Option<(i32, i32, i32, i32)>,
    moved: bool,
}
impl App {
    fn unit(&self) -> &'static str {
        if self.opt.wpm {
            "WPM"
        } else {
            ui().cpm
        }
    }
    fn series(&self) -> Vec<(i32, Total)> {
        let first = self.meter.days.keys().next().map_or(self.day, |x| x.0);
        let len = [7, 30, 90, (self.day - first + 1).max(1)][self.period];
        (0..len)
            .map(|i| (self.day - i, self.meter.day(self.day - i, self.lang)))
            .collect()
    }
    fn px(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }
    fn dim(&self, dash: bool) -> (i32, i32) {
        let (x, y) = if dash {
            (856, if self.expanded { 680 } else { 396 })
        } else {
            (if self.opt.mode == 3 { 34 } else { 116 }, 32)
        };
        (self.px(x), self.px(y))
    }
    fn save(&self) -> Result<(), String> {
        let tmp = self.dir.join("settings.tmp");
        fs::write(&tmp, serde_json::to_vec(&self.opt).unwrap())
            .and_then(|_| fs::rename(&tmp, self.dir.join("settings.json")))
            .map_err(|e| e.to_string())
    }
    unsafe fn listen(&mut self, on: bool) -> Result<(), String> {
        if on == self.registered {
            return Ok(());
        }
        let dev = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: if on {
                RIDEV_INPUTSINK | RIDEV_DEVNOTIFY
            } else {
                RIDEV_REMOVE
            },
            hwndTarget: if on { self.widget } else { null_mut() },
        };
        if RegisterRawInputDevices(&dev, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        self.registered = on;
        self.reset();
        Ok(())
    }
    fn reset(&mut self) {
        self.meter.reset();
        self.held.0.fill(false);
    }
    unsafe fn raw(&mut self, l: LPARAM) {
        if !self.registered {
            return;
        }
        let mut raw: RAWINPUT = zeroed();
        let mut bytes = size_of::<RAWINPUT>() as u32;
        let n = GetRawInputData(
            l as HRAWINPUT,
            RID_INPUT,
            (&mut raw as *mut RAWINPUT).cast(),
            &mut bytes,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        if n == u32::MAX
            || n < (size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>()) as u32
            || raw.header.dwType != RIM_TYPEKEYBOARD
            || raw.header.hDevice.is_null()
        {
            return;
        }
        let k = raw.data.keyboard;
        if k.MakeCode == 255 {
            return;
        }
        if let Some(edit) =
            self.held
                .accept(k.VKey as usize, k.Flags & 1 != 0, GetKeyState(144) & 1 != 0)
        {
            let tid = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
            let lang = match GetKeyboardLayout(tid) as usize & 1023 {
                25 => 0,
                9 => 1,
                _ => 2,
            };
            self.meter.record((today(), lang), GetTickCount64(), edit);
        }
    }
    unsafe fn notify(&self, action: u32) -> bool {
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.widget;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = self.icon;
        let tip = if self.opt.paused {
            format!("TypeTempo · {}", ui().paused)
        } else {
            let t = self.meter.day(self.day, 3);
            format!(
                "TypeTempo · {} {} {} · {} {}",
                ui().today,
                t.speed(self.opt.wpm),
                self.unit(),
                t.printed,
                ui().characters
            )
        };
        for (c, v) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
            *c = v;
        }
        Shell_NotifyIconW(action, &data) != 0
    }
    unsafe fn tick(&mut self, now: u64) -> Result<(), String> {
        if self.day != today() {
            self.day = today();
            self.reset();
            self.next_draw = 0;
            self.next_save = 0;
        }
        if now >= self.next_save {
            self.next_save = now + 5000;
            self.db.flush(&mut self.meter)?;
            if !self.dashboard.is_null() {
                InvalidateRect(self.dashboard, null(), 0);
            }
        }
        if now >= self.next_draw {
            self.next_draw = now + 1000 * self.opt.delay();
            self.current = self.meter.reading(self.opt.mode, now, self.day);
            if !self.notify(NIM_MODIFY) {
                self.notify(NIM_ADD);
            }
            if self.run == Run::Active {
                paint::render(self, false, null_mut());
            }
            InvalidateRect(self.widget, null(), 0);
        }
        Ok(())
    }
    unsafe fn apply(&mut self) -> Result<(), String> {
        if let Err(e) = self.listen(self.run == Run::Normal && !self.opt.paused) {
            self.opt.paused = !self.registered;
            return Err(e);
        }
        self.save()?;
        if self.run == Run::Normal && !self.opt.hidden {
            self.place_widget();
            ShowWindow(self.widget, SW_SHOWNOACTIVATE);
        } else {
            ShowWindow(self.widget, SW_HIDE);
        }
        self.next_draw = 0;
        self.next_save = 0;
        self.tick(if self.run == Run::Normal {
            GetTickCount64()
        } else {
            0
        })
    }
    unsafe fn timer(&mut self) -> Result<(), String> {
        if self.run == Run::Normal {
            self.check_taskbar_overlap();
            return self.tick(GetTickCount64());
        }
        while self.step < 60 && self.start.elapsed().as_millis() >= ((self.step + 1) * 200) as u128
        {
            self.step += 1;
            if self.run == Run::Active {
                self.meter
                    .record((self.day, 0), self.step * 200, self.step % 10 == 0)
            }
            if self.step % 5 == 0 {
                self.tick(self.step * 200)?
            }
        }
        if self.step == 60 {
            PostQuitMessage(0);
        }
        Ok(())
    }
}

thread_local! {static STATE:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let result = STATE.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return None;
        };
        let a = state.as_mut()?;
        match a.handle(hwnd, msg, w, l) {
            Ok(v) => v,
            Err(err) => {
                if a.run == Run::Normal {
                    dialog(&err, false);
                } else {
                    PostQuitMessage(2);
                }
                Some(0)
            }
        }
    });
    result.unwrap_or_else(|| DefWindowProcW(hwnd, msg, w, l))
}
unsafe fn launch(run: Run) -> Result<(), String> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    let dir = if run == Run::Normal {
        let lock = CreateMutexW(null(), 0, wide("Local\\TypeTempo.Native").as_ptr());
        if lock.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return Err(ui().running.into());
        }
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?)
            .join("TypeTempo-Rust")
    } else {
        std::env::temp_dir().join(format!("TypeTempo-bench-{}", std::process::id()))
    };
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let settings = dir.join("settings.json");
    let first = !settings.exists();
    if run == Run::Normal && first {
        let t = ui();
        let welcome = format!("{}\n{}\n\n{}", t.question, t.privacy, t.instructions);
        if !dialog(&welcome, true) {
            return Ok(());
        }
    }
    let opt = if run != Run::Normal {
        if settings.exists() || dir.join("daily.db").exists() {
            return Err("Stale fixture".into());
        }
        Options {
            mode: 0,
            hidden: run == Run::Idle,
            paused: run == Run::Idle,
            ..Default::default()
        }
    } else if first {
        Options::default()
    } else {
        Options::from_settings(&fs::read(settings).map_err(|_| ui().settings_error.to_owned())?)?
    };
    i18n::select(opt.language);
    let mut meter = Meter::default();
    let db = store::Db::open(&dir.join("daily.db"), &mut meter)?;
    let module = GetModuleHandleW(null());
    let class = wide("TypeTempoNative");
    let bytes = include_bytes!("tempo.ico");
    let mut resource = bytes[22..].to_vec();
    let icon = CreateIconFromResourceEx(
        resource.as_mut_ptr(),
        resource.len() as u32,
        1,
        0x30000,
        32,
        32,
        0,
    );
    let classdef = WNDCLASSW {
        lpfnWndProc: Some(window),
        hIcon: icon,
        hInstance: module,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    if RegisterClassW(&classdef) == 0 {
        return Err(ui().startup_error.into());
    }
    let widget = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("TypeTempo").as_ptr(),
        WS_POPUP,
        0,
        0,
        116,
        32,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if widget.is_null() || icon.is_null() {
        return Err(ui().startup_error.into());
    }
    let mut a = App {
        dir,
        opt,
        db,
        meter,
        held: Held([false; 256]),
        run,
        step: 0,
        start: Instant::now(),
        next_draw: 0,
        next_save: 0,
        day: today(),
        current: Reading::default(),
        lang: 3,
        period: 0,
        expanded: false,
        offset: 0,
        dpi: GetDpiForSystem() as i32,
        widget,
        dashboard: null_mut(),
        icon,
        registered: false,
        tray_msg: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        drag: None,
        moved: false,
    };
    if !a.notify(NIM_ADD) {
        return Err(ui().unavailable.into());
    }
    a.apply()?;
    if SetTimer(widget, 1, if run == Run::Normal { 1000 } else { 50 }, None) == 0 {
        return Err(ui().startup_error.into());
    }
    if run == Run::Normal && first {
        a.show_board();
    }
    if run == Run::Preview {
        if let Some(code) = std::env::args().nth(2) {
            let lang: Language = serde_json::from_value(serde_json::Value::String(code))
                .map_err(|_| "Invalid preview language")?;
            i18n::select(Some(lang));
        }
        a.preview()?;
        PostQuitMessage(0);
    }
    if matches!(run, Run::Active | Run::Idle) {
        fs::write(a.dir.join("ready"), []).map_err(|e| e.to_string())?;
    }
    a.start = Instant::now();
    STATE.with(|c| c.replace(Some(a)));
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    let mut a = STATE.with(|c| c.take().unwrap());
    a.notify(NIM_DELETE);
    a.listen(false)?;
    a.db.flush(&mut a.meter)?;
    DestroyWindow(widget);
    DestroyIcon(icon);
    if msg.wParam != 0 {
        return Err("Diagnostic failed".into());
    }
    Ok(())
}
fn main() {
    let run = match std::env::args().nth(1).as_deref() {
        Some("--bench-idle") => Run::Idle,
        Some("--bench-active") => Run::Active,
        Some("--preview") => Run::Preview,
        None => Run::Normal,
        _ => std::process::exit(2),
    };
    if let Err(e) = unsafe { launch(run) } {
        if run == Run::Normal {
            dialog(&e, false);
        } else {
            eprintln!("{e}")
        }
        std::process::exit(1);
    }
}
