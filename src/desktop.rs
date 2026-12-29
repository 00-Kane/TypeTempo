use super::*;
use windows_sys::Win32::{System::Registry::*, UI::Controls::Dialogs::*};
unsafe fn work() -> RECT {
    let mut r = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
    r
}
unsafe fn cursor() -> POINT {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    p
}
unsafe fn item(menu: HMENU, id: usize, label: &str, checked: bool) {
    AppendMenuW(
        menu,
        if checked { MF_CHECKED } else { 0 },
        id,
        wide(label).as_ptr(),
    );
}
unsafe fn popup(h: HWND, m: HMENU) -> usize {
    let p = cursor();
    SetForegroundWindow(h);
    let rtl = if i18n::rtl() { TPM_LAYOUTRTL } else { 0 };
    let action = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | rtl,
        p.x,
        p.y,
        0,
        h,
        null(),
    );
    DestroyMenu(m);
    PostMessageW(h, WM_NULL, 0, 0);
    action as usize
}
const START: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
unsafe fn autorun(toggle: bool) -> Result<bool, String> {
    let path = wide(START);
    let key = wide("TypeTempoRust");
    let cmd = wide(&format!(
        "\"{}\"",
        std::env::current_exe()
            .map_err(|e| e.to_string())?
            .display()
    ));
    let mut buf = [0u16; 1024];
    let mut n = 2048;
    let enabled = RegGetValueW(
        HKEY_CURRENT_USER,
        path.as_ptr(),
        key.as_ptr(),
        RRF_RT_REG_SZ,
        null_mut(),
        buf.as_mut_ptr().cast(),
        &mut n,
    ) == 0
        && buf.get(..n as usize / 2) == Some(&cmd[..]);
    if toggle {
        let result = if enabled {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), key.as_ptr())
        } else {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                key.as_ptr(),
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        };
        if result != 0 {
            return Err(ui().autorun_error.into());
        }
    }
    Ok(enabled)
}
const TOGGLE_WIDGET: usize = 9;
const RESET_WIDGET: usize = 5;

impl Options {
    unsafe fn widget_commands(&self, menu: HMENU) {
        let t = ui();
        item(
            menu,
            TOGGLE_WIDGET,
            if self.hidden {
                t.show_widget
            } else {
                t.hide_widget
            },
            false,
        );
        SetMenuDefaultItem(menu, TOGGLE_WIDGET as u32, 0);
        item(menu, RESET_WIDGET, &format!("↩  {}", t.reset), false);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
    }

    fn widget_action(&mut self, action: usize) -> bool {
        match action {
            TOGGLE_WIDGET => self.hidden = !self.hidden,
            RESET_WIDGET => {
                self.hidden = false;
                self.pos = None;
            }
            id @ 10..=13 => {
                self.mode = id - 10;
                self.interval = 0;
                self.hidden = false;
            }
            _ => return false,
        }
        true
    }
}

impl App {
    // Explorer can put its own topmost taskbar above the widget after a click.
    // Only repair that overlap. Leave other foreground windows and menus alone.
    pub unsafe fn check_taskbar_overlap(&self) {
        if self.opt.hidden || self.drag.is_some() || IsWindowVisible(self.widget) == 0 {
            return;
        }
        let mut r = zeroed();
        if GetWindowRect(self.widget, &mut r) == 0 {
            return;
        }
        let hit = WindowFromPoint(POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        });
        if hit == self.widget || hit.is_null() {
            return;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(
            GetAncestor(hit, GA_ROOT),
            name.as_mut_ptr(),
            name.len() as i32,
        );
        let class = &name[..n as usize];
        if class.iter().copied().eq("Shell_TrayWnd".encode_utf16())
            || class
                .iter()
                .copied()
                .eq("Shell_SecondaryTrayWnd".encode_utf16())
        {
            SetWindowPos(
                self.widget,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub unsafe fn place_widget(&self) {
        let (w, h) = self.dim(false);
        let r = work();
        let (mut x, mut y) = self
            .opt
            .pos
            .unwrap_or((r.right - w - 14, r.bottom - h - 12));
        if MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_null() {
            x = r.right - w - 14;
            y = r.bottom - h - 12;
        }
        SetWindowPos(self.widget, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, h, h);
        if SetWindowRgn(self.widget, region, 1) == 0 {
            DeleteObject(region);
        }
    }
    pub unsafe fn show_board(&mut self) {
        if self.dashboard.is_null() {
            self.dashboard = CreateWindowExW(
                0,
                wide("TypeTempoNative").as_ptr(),
                wide(&format!("TypeTempo · {}", ui().title)).as_ptr(),
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                0,
                0,
                10,
                10,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            self.resize_board(true);
        }
        ShowWindow(self.dashboard, SW_RESTORE);
        SetForegroundWindow(self.dashboard);
        InvalidateRect(self.dashboard, null(), 0);
    }
    unsafe fn resize_board(&self, center: bool) {
        let (w, h) = self.dim(true);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        AdjustWindowRect(&mut r, WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let area = work();
        let mut old = zeroed();
        GetWindowRect(self.dashboard, &mut old);
        let (x, y) = if center {
            (
                (area.left + area.right - w) / 2,
                (area.top + area.bottom - h) / 2,
            )
        } else {
            (old.left, old.top.min(area.bottom - h))
        };
        SetWindowPos(
            self.dashboard,
            null_mut(),
            x,
            y.max(area.top),
            w,
            h,
            SWP_NOZORDER,
        );
    }
    fn csv(&self) -> String {
        let t = ui();
        let mut csv = format!(
            "\u{feff}{};{};WPM;{};{};{};{}\r\n",
            t.date, t.cpm_long, t.characters, t.duration, t.edits, t.ratio
        );
        for (d, t) in self.series() {
            csv += &format!(
                "{};{};{};{};{};{};{}\r\n",
                meter::date(d),
                t.speed(false).replace('—', ""),
                t.speed(true).replace('—', ""),
                t.printed,
                t.duration(),
                t.edits,
                i18n::percentage(t.corrections())
            );
        }
        csv
    }
    unsafe fn export(&self) -> Result<(), String> {
        let mut file = [0u16; 1024];
        let name = wide("TypeTempo.csv");
        file[..name.len()].copy_from_slice(&name);
        let filter = wide("CSV\0*.csv\0");
        let ext = wide("csv");
        let mut picker: OPENFILENAMEW = zeroed();
        picker.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        picker.hwndOwner = self.dashboard;
        picker.lpstrFilter = filter.as_ptr();
        picker.lpstrDefExt = ext.as_ptr();
        picker.lpstrFile = file.as_mut_ptr();
        picker.nMaxFile = file.len() as u32;
        picker.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
        if GetSaveFileNameW(&mut picker) != 0 {
            let end = file.iter().position(|&i| i == 0).unwrap_or(file.len());
            let path = String::from_utf16(&file[..end]).map_err(|e| e.to_string())?;
            fs::write(path, self.csv()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    unsafe fn menu(&mut self, h: HWND) -> Result<(), String> {
        let m = CreatePopupMenu();
        let t = ui();
        self.opt.widget_commands(m);
        item(m, 1, t.open, false);
        item(
            m,
            2,
            if self.opt.paused { t.resume } else { t.pause },
            false,
        );
        let modes = CreatePopupMenu();
        for (i, name) in t.modes.iter().enumerate() {
            item(modes, 10 + i, name, i == self.opt.mode);
        }
        AppendMenuW(m, MF_POPUP, modes as usize, wide(t.widget).as_ptr());
        let intervals = CreatePopupMenu();
        for s in [0, 1, 5, 10, 30, 60, 120, 300] {
            let name = if s == 0 {
                t.standard.into()
            } else {
                format!("{s} {}", t.seconds)
            };
            item(intervals, 100 + s, &name, s as u64 == self.opt.interval);
        }
        AppendMenuW(m, MF_POPUP, intervals as usize, wide(t.refresh).as_ptr());
        item(m, 3, t.words, self.opt.wpm);
        item(m, 4, t.color, self.opt.colors);
        item(m, 6, t.autorun, autorun(false)?);
        let languages = CreatePopupMenu();
        item(languages, 500, t.automatic, self.opt.language.is_none());
        for (i, &(code, name)) in i18n::LANGUAGES.iter().enumerate() {
            item(languages, 501 + i, name, self.opt.language == Some(code));
        }
        AppendMenuW(m, MF_POPUP, languages as usize, wide(t.language).as_ptr());
        item(m, 7, t.clear, false);
        item(m, 8, t.exit, false);
        let action = popup(h, m);
        if action == 0 {
            self.check_taskbar_overlap();
            return Ok(());
        }
        if self.opt.widget_action(action) {
            return self.apply();
        }
        match action {
            1 => self.show_board(),
            2 => self.opt.paused = !self.opt.paused,
            3 => self.opt.wpm = !self.opt.wpm,
            4 => self.opt.colors = !self.opt.colors,
            6 => {
                autorun(true)?;
            }
            7 => {
                if dialog(t.confirm, true) {
                    self.db.clear(&mut self.meter)?
                }
            }
            8 => PostQuitMessage(0),
            id @ 100..=400 => self.opt.interval = (id - 100) as u64,
            500 => self.set_language(None),
            id @ 501..=507 => self.set_language(Some(i18n::LANGUAGES[id - 501].0)),
            _ => return Ok(()),
        }
        self.apply()
    }
    unsafe fn set_language(&mut self, language: Option<Language>) {
        self.opt.language = language;
        i18n::select(language);
        if !self.dashboard.is_null() {
            SetWindowTextW(
                self.dashboard,
                wide(&format!("TypeTempo · {}", ui().title)).as_ptr(),
            );
            InvalidateRect(self.dashboard, null(), 0);
        }
    }

    fn page(&mut self, delta: i32) {
        let max = self.series().len().saturating_sub(7);
        self.offset = self.offset.saturating_add_signed(delta as isize).min(max);
    }
    unsafe fn click(&mut self, x: i32, y: i32) -> Result<(), String> {
        let x = i18n::board_x(x, 1);
        match (x, y) {
            (224..=319, 20..=56) => self.opt.line_chart = false,
            (322..=408, 20..=56) => self.opt.line_chart = true,
            (444..=566, 20..=56) => return self.export(),
            (576..=696, 20..=56) => {
                self.opt.paused = !self.opt.paused;
                return self.apply();
            }
            (706..=832, 20..=56) => return self.menu(self.dashboard),
            (24..=210, 338..=374) => {
                self.expanded = !self.expanded;
                self.resize_board(false);
            }
            (435..=832, 338..=374) => {
                let language = x < 645;
                let m = CreatePopupMenu();
                let choices = if language { ui().layouts } else { ui().periods };
                for (i, label) in choices.iter().enumerate() {
                    item(
                        m,
                        1 + i,
                        label,
                        i == if language {
                            self.lang as usize
                        } else {
                            self.period
                        },
                    );
                }
                let action = popup(self.dashboard, m);
                if action != 0 {
                    if language {
                        self.lang = (action - 1) as u8;
                    } else {
                        self.period = action - 1;
                    }
                    self.offset = 0;
                }
            }
            (670..=832, 630..=666) => self.page(if x < 750 { -7 } else { 7 }),
            _ => return Ok(()),
        }
        InvalidateRect(self.dashboard, null(), 0);
        self.save()
    }
    pub unsafe fn handle(
        &mut self,
        h: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
    ) -> Result<Option<LRESULT>, String> {
        let dash = h == self.dashboard;
        match msg {
            WM_INPUT => {
                self.raw(l);
                return Ok(None);
            }
            WM_INPUT_DEVICE_CHANGE => self.reset(),
            WM_TIMER if h == self.widget => self.timer()?,
            WM_PAINT => {
                let mut ps = zeroed();
                let dc = BeginPaint(h, &mut ps);
                paint::render(self, dash, dc);
                EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return Ok(Some(1)),
            CALLBACK => match l as u32 {
                WM_LBUTTONUP => self.show_board(),
                WM_RBUTTONUP => self.menu(h)?,
                _ => {}
            },
            WM_RBUTTONUP => self.menu(h)?,
            WM_LBUTTONDOWN if !dash => {
                let p = cursor();
                let mut r = zeroed();
                GetWindowRect(h, &mut r);
                self.drag = Some((p.x, p.y, r.left, r.top));
                self.moved = false;
                SetCapture(h);
            }
            WM_MOUSEMOVE if !dash => {
                if let Some((sx, sy, ox, oy)) = self.drag {
                    let p = cursor();
                    if self.moved || (p.x - sx).abs() + (p.y - sy).abs() > 4 {
                        self.moved = true;
                        self.opt.pos = Some((ox + p.x - sx, oy + p.y - sy));
                        self.place_widget();
                    }
                }
            }
            WM_LBUTTONUP if !dash => {
                ReleaseCapture();
                if self.drag.take().is_some() {
                    if self.moved {
                        self.save()?
                    } else {
                        self.show_board()
                    }
                }
            }
            WM_LBUTTONUP => self.click(
                (l as u16 as i32) * 96 / self.dpi,
                ((l >> 16) as u16 as i32) * 96 / self.dpi,
            )?,
            WM_MOUSEWHEEL if dash && self.expanded => {
                self.page(if (w >> 16) as i16 > 0 { -1 } else { 1 });
                InvalidateRect(h, null(), 0);
            }
            WM_CLOSE if dash => {
                self.dashboard = null_mut();
                self.expanded = false;
                self.offset = 0;
                DestroyWindow(h);
            }
            WM_CLOSE => PostQuitMessage(0),
            WM_QUERYENDSESSION => {
                self.db.flush(&mut self.meter)?;
                return Ok(Some(1));
            }
            WM_DISPLAYCHANGE if !dash => self.place_widget(),
            v if v == self.tray_msg => {
                self.notify(NIM_ADD);
            }
            _ => return Ok(None),
        }
        Ok(Some(0))
    }
    pub unsafe fn preview(&mut self) -> Result<(), String> {
        for (i, rate) in [244, 231, 251, 217, 227, 209, 199].into_iter().enumerate() {
            let min = 24 + i as i64 * 3;
            let n = rate * min;
            self.meter.days.insert(
                (self.day - i as i32, 0),
                Total {
                    printed: n + 23,
                    edits: n / 25,
                    timed: n,
                    ms: min * 60000,
                },
            );
        }
        self.opt.line_chart = true;
        paint::snapshot(self, "line.bmp")?;
        self.opt.line_chart = false;
        self.expanded = true;
        paint::snapshot(self, "table.bmp")?;
        fs::write(self.dir.join("test.csv"), self.csv()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences() {
        let legacy: Options =
            serde_json::from_str(r#"{"mode":2,"pos":[20,50],"wpm":true}"#).unwrap();
        assert!(legacy.language.is_none());
        assert_eq!(legacy.pos, Some((20, 50)));
        assert!(legacy.wpm);
        let mut o = Options::default();
        o.language = Some(Language::Fr);
        assert_eq!(o.delay(), 60);
        o.mode = 2;
        assert_eq!(o.delay(), 300);
        o.interval = 10;
        o.line_chart = true;
        o.paused = true;
        let restored: Options = serde_json::from_slice(&serde_json::to_vec(&o).unwrap()).unwrap();
        assert_eq!(restored.delay(), 10);
        assert_eq!(restored.language, Some(Language::Fr));
        assert!(restored.line_chart && restored.paused);
    }

    #[test]
    fn widget_visibility_is_independent_of_mode_and_position() {
        let mut opt = Options::from_settings(br#"{"mode":4,"pos":[20,50]}"#).unwrap();
        assert!(opt.hidden);
        assert_eq!(opt.mode, 1);
        assert!(!opt.widget_action(0));
        assert!(opt.hidden);
        assert!(opt.widget_action(TOGGLE_WIDGET));
        assert!(!opt.hidden);
        for mode in 0..=3 {
            assert!(opt.widget_action(10 + mode));
            opt.interval = 30;
            assert!(!opt.widget_action(0)); // cancel the popup
            assert!(!opt.hidden);
            assert!(opt.widget_action(TOGGLE_WIDGET));
            opt = Options::from_settings(&serde_json::to_vec(&opt).unwrap()).unwrap();
            assert!(opt.hidden);
            assert!(opt.widget_action(TOGGLE_WIDGET));
            assert!(!opt.hidden);
            assert_eq!(
                (opt.mode, opt.interval, opt.pos),
                (mode, 30, Some((20, 50)))
            );
        }
        opt.widget_action(TOGGLE_WIDGET);
        opt.widget_action(RESET_WIDGET);
        assert!(!opt.hidden && opt.pos.is_none());
    }

    #[test]
    fn widget_commands_lead_the_menu_in_all_languages() {
        unsafe {
            for (language, _) in i18n::LANGUAGES {
                i18n::select(Some(language));
                for hidden in [false, true] {
                    let menu = CreatePopupMenu();
                    Options {
                        hidden,
                        ..Default::default()
                    }
                    .widget_commands(menu);
                    assert_eq!(GetMenuItemID(menu, 0), TOGGLE_WIDGET as u32);
                    assert_eq!(GetMenuDefaultItem(menu, 0, 0), TOGGLE_WIDGET as u32);
                    assert_eq!(GetMenuItemID(menu, 1), RESET_WIDGET as u32);
                    assert_ne!(GetMenuState(menu, 2, MF_BYPOSITION) & MF_SEPARATOR, 0);
                    let mut text = [0; 80];
                    let n = GetMenuStringW(menu, 0, text.as_mut_ptr(), 80, MF_BYPOSITION);
                    assert_eq!(
                        String::from_utf16_lossy(&text[..n as usize]),
                        if hidden {
                            ui().show_widget
                        } else {
                            ui().hide_widget
                        }
                    );
                    DestroyMenu(menu);
                }
            }
            i18n::select(None);
        }
    }

    #[test]
    fn dashboard_controls_offscreen() {
        let dir = std::env::temp_dir().join(format!("tempo-ui-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut meter = Meter::default();
        let db = store::Db::open(&dir.join("daily.db"), &mut meter).unwrap();
        unsafe {
            let h = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            let mut a = App {
                dir: dir.clone(),
                opt: Options::default(),
                db,
                meter,
                held: Held([false; 256]),
                run: Run::Preview,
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
                dpi: 96,
                widget: null_mut(),
                dashboard: h,
                icon: null_mut(),
                registered: false,
                tray_msg: 0,
                drag: None,
                moved: false,
            };
            a.set_language(Some(Language::En));
            assert!(!a.expanded);
            a.click(350, 35).unwrap();
            a.click(70, 355).unwrap();
            assert!(a.expanded && a.opt.line_chart);
            a.click(70, 355).unwrap();
            assert!(!a.expanded && a.opt.line_chart);
            a.click(252, 35).unwrap();
            assert!(!a.opt.line_chart);
            a.period = 1;
            a.page(7);
            assert_eq!(a.offset, 7);
            a.page(100);
            assert_eq!(a.offset, 23);
            a.meter.record((a.day, 0), 1000, false);
            a.meter.record((a.day, 1), 2000, false);
            a.lang = 0;
            assert_eq!(a.series()[0].1.printed, 1);
            assert_eq!(a.csv().lines().count(), 31);
            for (lang, _) in i18n::LANGUAGES {
                a.set_language(Some(lang));
                assert_eq!(i18n::current(), lang);
                let csv = a.csv();
                assert!(csv.starts_with(&format!("\u{feff}{};", ui().date)));
                assert_eq!(csv.lines().next().unwrap().split(';').count(), 7);
                assert_eq!(a.lang, 0); // keyboard layout filter remains Russian
                let x = i18n::board_x(70, 1);
                a.click(x, 355).unwrap();
                assert!(a.expanded);
                a.click(x, 355).unwrap();
                assert!(!a.expanded);
                let saved: Options =
                    serde_json::from_slice(&fs::read(dir.join("settings.json")).unwrap()).unwrap();
                assert_eq!(saved.language, Some(lang));
            }
            a.set_language(None);
            assert_eq!(i18n::current(), Language::system());
            assert_eq!(IsWindowVisible(h), 0);
            DestroyWindow(h);
        }
        for f in ["settings.json", "daily.db"] {
            fs::remove_file(dir.join(f)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
