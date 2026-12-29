use super::*;
use meter::Total;
const INK: u32 = 0x3c2f11;
const GREEN: u32 = 0x637600;
const MUTED: u32 = 0x776b53;
const WHITE: u32 = 0xffffff;
const CLOUD: u32 = 0xf8f6f2;
const MINT: u32 = 0xade159;

// Paint to one memory surface before presenting. GDI coordinates are in 96-DPI units.
struct Canvas {
    dc: HDC,
}
impl Canvas {
    unsafe fn rect(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let b = CreateSolidBrush(color);
        FillRect(
            self.dc,
            &RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            b,
        );
        DeleteObject(b);
    }
    unsafe fn text(
        &self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: &str,
        size: i32,
        color: u32,
        bold: bool,
    ) {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            if bold { 650 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let old = SelectObject(self.dc, font);
        SetTextColor(self.dc, color);
        let mut r = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        DrawTextW(
            self.dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
    unsafe fn button(&self, x: i32, y: i32, w: i32, s: &str, bg: u32) {
        self.rect(x, y, w, 36, bg);
        self.text(
            x,
            y,
            w,
            36,
            s,
            14,
            if bg == WHITE { INK } else { WHITE },
            false,
        );
    }
    unsafe fn widget(&self, app: &App) {
        let o = &app.opt;
        self.rect(0, 0, 116, 32, INK);
        let color = if o.colors && !o.paused && (app.current.active || o.mode == 3) {
            0xbde454
        } else {
            0xdddddd
        };
        if o.paused {
            for x in [11, 19] {
                self.rect(x, 10, 3, 12, color)
            }
        } else {
            for (x, h) in [(8, 4), (12, 8), (16, 5), (20, 9)] {
                self.rect(x, 16 - h, 3, h * 2, color)
            }
        }
        if o.mode != 3 {
            if o.paused {
                self.text(26, 0, 78, 32, "Пауза", 16, WHITE, true)
            } else {
                self.text(
                    25,
                    0,
                    43,
                    32,
                    &app.current.total.speed(o.wpm),
                    16,
                    WHITE,
                    true,
                );
                self.text(67, 0, 45, 32, app.unit(), 11, WHITE, false);
            }
        }
    }
    unsafe fn dashboard(&self, a: &App) {
        let o = &a.opt;
        self.rect(0, 0, 856, 680, CLOUD);
        self.text(0, 15, 195, 42, "TypeTempo", 27, INK, true);
        self.button(
            224,
            20,
            96,
            "Столбцы",
            if !o.line_chart { INK } else { WHITE },
        );
        self.button(322, 20, 86, "Линия", if o.line_chart { INK } else { WHITE });
        self.button(444, 20, 122, "Экспорт CSV", WHITE);
        self.button(
            576,
            20,
            120,
            if o.paused {
                "Продолжить"
            } else {
                "Пауза"
            },
            GREEN,
        );
        self.button(706, 20, 126, "Настройки ▾", WHITE);
        self.rect(24, 76, 808, 246, WHITE);
        let data = a.series();
        let mut total = Total::default();
        let mut max: f64 = 10.;
        for (_, t) in &data {
            total += *t;
            max = max.max(t.rate(o.wpm).unwrap_or_default());
        }
        max = (max / 20.).ceil() * 20.;
        for (i, (name, value)) in [
            (format!("Средняя, {}", a.unit()), total.speed(o.wpm)),
            ("Всего знаков".into(), total.printed.to_string()),
            ("Время набора".into(), total.duration()),
            ("Доля правок".into(), total.corrections()),
        ]
        .iter()
        .enumerate()
        {
            let x = 24 + i as i32 * 202;
            self.text(x, 84, 202, 22, name, 14, MUTED, false);
            self.text(
                x,
                106,
                202,
                36,
                value,
                24,
                if i == 0 { GREEN } else { INK },
                true,
            );
        }
        if data.iter().any(|(_, v)| v.ms >= 3000) {
            for i in 0..3 {
                let y = 166 + 55 * i;
                self.rect(80, y, 730, 1, 0xeeeae2);
                self.text(
                    26,
                    y - 11,
                    51,
                    22,
                    &format!("{:.0}", max * (2 - i) as f64 / 2.),
                    13,
                    MUTED,
                    false,
                );
            }
            let dx = 730. / data.len() as f64;
            let pen = CreatePen(PS_SOLID, 2, GREEN);
            let old = SelectObject(self.dc, pen);
            let brush = CreateSolidBrush(GREEN);
            let prev = SelectObject(self.dc, brush);
            let mut last = None;
            for (i, (d, t)) in data.iter().rev().enumerate() {
                let x = 80 + ((i as f64 + 0.5) * dx) as i32;
                if let Some(r) = t.rate(o.wpm) {
                    let h = ((r * 110. / max).round() as i32).max(1);
                    if o.line_chart {
                        if let Some((px, py)) = last {
                            MoveToEx(self.dc, px, py, null_mut());
                            LineTo(self.dc, x, 276 - h);
                        }
                        let rad = if dx < 17. { 1 } else { 4 };
                        Ellipse(self.dc, x - rad, 276 - h - rad, x + rad, 276 - h + rad);
                        last = Some((x, 276 - h));
                    } else {
                        let w = ((dx * 0.68) as i32).clamp(1, 40);
                        self.rect(
                            x - w / 2,
                            276 - h,
                            w,
                            h,
                            if i + 1 == data.len() { GREEN } else { MINT },
                        );
                    }
                } else {
                    last = None;
                }
                if (data.len() - 1 - i) % (64. / dx).ceil() as usize == 0 {
                    let date = meter::date(*d);
                    self.text(
                        x - 26,
                        280,
                        52,
                        30,
                        &format!("{:02}.{:02}", date.day(), date.month() as u8),
                        13,
                        MUTED,
                        false,
                    );
                }
            }
            SelectObject(self.dc, prev);
            DeleteObject(brush);
            SelectObject(self.dc, old);
            DeleteObject(pen);
        } else {
            self.text(
                24,
                186,
                808,
                48,
                "График появится после 3 секунд активного набора",
                15,
                MUTED,
                false,
            );
        }
        self.button(
            24,
            338,
            186,
            if a.expanded {
                "▾  Скрыть таблицу"
            } else {
                "▸  Показать таблицу"
            },
            WHITE,
        );
        self.text(
            212,
            338,
            208,
            36,
            if o.paused {
                "Подсчёт на паузе"
            } else {
                "Подсчёт включён"
            },
            14,
            GREEN,
            true,
        );
        self.button(
            435,
            338,
            204,
            &format!("{}   ▾", LANG[a.lang as usize]),
            WHITE,
        );
        self.button(651, 338, 181, &format!("{}   ▾", PERIOD[a.period]), WHITE);
        if a.expanded {
            self.rect(24, 388, 808, 236, WHITE);
            self.rect(24, 388, 808, 34, INK);
            let cols = [
                (24, 148),
                (172, 120),
                (292, 120),
                (412, 150),
                (562, 120),
                (682, 150),
            ];
            for ((x, w), label) in cols.into_iter().zip([
                "Дата",
                a.unit(),
                "Знаков",
                "Время набора",
                "Правок",
                "Доля правок",
            ]) {
                self.text(x, 388, w, 34, label, 14, WHITE, false)
            }
            for (i, (day, t)) in data.iter().skip(a.offset).take(7).enumerate() {
                let y = 422 + i as i32 * 28;
                self.rect(24, y + 27, 808, 1, CLOUD);
                for ((x, w), label) in cols.into_iter().zip([
                    meter::date(*day).to_string(),
                    t.speed(o.wpm),
                    t.printed.to_string(),
                    t.duration(),
                    t.edits.to_string(),
                    t.corrections(),
                ]) {
                    self.text(x, y, w, 28, &label, 14, INK, false);
                }
            }
            self.text(
                24,
                634,
                620,
                32,
                "Правки — Backspace и Delete. Паузы дольше 3 с исключены.",
                13,
                MUTED,
                false,
            );
            self.button(670, 630, 74, "Назад", WHITE);
            self.button(754, 630, 78, "Далее", WHITE);
        }
    }
}
pub unsafe fn render(a: &App, dash: bool, out: HDC) {
    let (w, h) = a.dim(dash);
    let target = if out.is_null() {
        GetDC(null_mut())
    } else {
        out
    };
    let dc = CreateCompatibleDC(target);
    let bitmap = CreateCompatibleBitmap(target, w, h);
    if out.is_null() {
        ReleaseDC(null_mut(), target);
    }
    let old = SelectObject(dc, bitmap);
    SetBkMode(dc, TRANSPARENT as i32);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 96, 96, null_mut());
    SetViewportExtEx(dc, a.dpi, a.dpi, null_mut());
    let c = Canvas { dc };
    if dash {
        c.dashboard(a)
    } else {
        c.widget(a)
    }
    SetMapMode(dc, MM_TEXT);
    if !out.is_null() {
        BitBlt(out, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
pub unsafe fn snapshot(a: &App, file: &str) -> Result<(), String> {
    let (w, h) = a.dim(true);
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = h;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bits.is_null() {
        return Err("DIB".into());
    }
    let old = SelectObject(dc, bitmap);
    render(a, true, dc);
    GdiFlush();
    let size = (w * h * 4) as u32;
    let mut bytes = Vec::from(*b"BM");
    for n in [
        size + 54,
        0,
        54,
        40,
        w as u32,
        h as u32,
        0x00200001,
        0,
        size,
        0,
        0,
        0,
        0,
    ] {
        bytes.extend(n.to_le_bytes())
    }
    bytes.extend_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), size as usize));
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
    fs::write(a.dir.join(file), bytes).map_err(|e| e.to_string())
}
