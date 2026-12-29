//! UI language is independent of the input layout used for the typing statistics.
use serde::{Deserialize, Serialize};
use std::{cell::Cell, sync::LazyLock};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Ru,
    Es,
    Fr,
    De,
    Zh,
    Ar,
}
use Language::*;

pub const LANGUAGES: [(Language, &str); 7] = [
    (En, "English"),
    (Ru, "Русский"),
    (Es, "Español"),
    (Fr, "Français"),
    (De, "Deutsch"),
    (Zh, "简体中文"),
    (Ar, "العربية"),
];

impl Language {
    fn from_langid(id: u16) -> Self {
        // PRIMARYLANGID ignores regional variants such as fr-CA or es-MX.
        match id & 0x3ff {
            0x01 => Ar,
            0x04 => Zh,
            0x07 => De,
            0x0a => Es,
            0x0c => Fr,
            0x19 => Ru,
            _ => En,
        }
    }

    pub fn system() -> Self {
        Self::from_langid(unsafe { GetUserDefaultUILanguage() })
    }

    pub fn labels(self) -> &'static Labels<'static> {
        macro_rules! catalog {
            ($code:literal) => {{
                static STRINGS: LazyLock<Labels<'static>> = LazyLock::new(|| {
                    serde_json::from_str(include_str!(concat!("../locales/", $code, ".json")))
                        .expect("invalid embedded TypeTempo translations")
                });
                &STRINGS
            }};
        }
        match self {
            En => catalog!("en"),
            Ru => catalog!("ru"),
            Es => catalog!("es"),
            Fr => catalog!("fr"),
            De => catalog!("de"),
            Zh => catalog!("zh"),
            Ar => catalog!("ar"),
        }
    }
}

// One Windows message loop per UI thread. Resolve the OS default only on
// startup or when the user restores automatic selection.
thread_local! {static ACTIVE:Cell<Language>=Cell::new(Language::system());}
pub fn select(preference: Option<Language>) {
    ACTIVE.set(preference.unwrap_or_else(Language::system));
}
pub fn current() -> Language {
    ACTIVE.get()
}
pub fn ui() -> &'static Labels<'static> {
    current().labels()
}
pub fn rtl() -> bool {
    current() == Ar
}
pub fn percentage(value: String) -> String {
    match current() {
        De | Es | Fr | Ru => value.replace('.', ","),
        _ => value,
    }
}
pub fn chart_date(d: time::Date) -> String {
    let day = d.day();
    let month = d.month() as u8;
    match current() {
        Zh => format!("{month:02}/{day:02}"),
        Ru | De => format!("{day:02}.{month:02}"),
        _ => format!("{day:02}/{month:02}"),
    }
}
pub fn board_x(x: i32, w: i32) -> i32 {
    if rtl() {
        856 - x - w
    } else {
        x
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Labels<'a> {
    pub language: &'a str,
    pub automatic: &'a str,
    pub title: &'a str,
    pub question: &'a str,
    pub privacy: &'a str,
    pub instructions: &'a str,
    pub running: &'a str,
    pub unavailable: &'a str,
    pub autorun_error: &'a str,
    pub open_error: &'a str,
    pub schema_error: &'a str,
    pub read_error: &'a str,
    pub write_error: &'a str,
    pub startup_error: &'a str,
    pub settings_error: &'a str,
    pub open: &'a str,
    pub pause: &'a str,
    pub paused: &'a str,
    pub resume: &'a str,
    pub widget: &'a str,
    #[serde(borrow)]
    pub modes: [&'a str; 4],
    pub hide_widget: &'a str,
    pub show_widget: &'a str,
    pub refresh: &'a str,
    pub standard: &'a str,
    pub seconds: &'a str,
    pub words: &'a str,
    pub color: &'a str,
    pub reset: &'a str,
    pub autorun: &'a str,
    pub clear: &'a str,
    pub confirm: &'a str,
    pub exit: &'a str,
    pub today: &'a str,
    pub cpm: &'a str,
    pub cpm_long: &'a str,
    pub bars: &'a str,
    pub line: &'a str,
    pub export: &'a str,
    pub settings: &'a str,
    pub average: &'a str,
    pub characters: &'a str,
    pub duration: &'a str,
    pub ratio: &'a str,
    pub empty: &'a str,
    pub show: &'a str,
    pub hide: &'a str,
    pub active: &'a str,
    pub inactive: &'a str,
    #[serde(borrow)]
    pub layouts: [&'a str; 4],
    #[serde(borrow)]
    pub periods: [&'a str; 4],
    pub date: &'a str,
    pub edits: &'a str,
    pub note: &'a str,
    pub prev: &'a str,
    pub next: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regional_variants_and_unsupported_languages() {
        for (id, expected) in [
            (0x0409, En),
            (0x0809, En),
            (0x0419, Ru),
            (0x080a, Es),
            (0x0c0a, Es),
            (0x0c0c, Fr),
            (0x0807, De),
            (0x0804, Zh),
            (0x0404, Zh),
            (0x0c01, Ar),
            (0x0411, En),
            (0, En),
        ] {
            assert_eq!(Language::from_langid(id), expected);
        }
    }
    #[test]
    fn seven_complete_catalogs() {
        for (language, _) in LANGUAGES {
            let strings = language.labels();
            assert!(strings.question.len() > 5 && !strings.title.is_empty());
            let json = serde_json::to_string(&language).unwrap();
            assert_eq!(serde_json::from_str::<Language>(&json).unwrap(), language);
        }
        select(Some(Ar));
        assert_eq!(board_x(24, 186), 646);
        assert_eq!(board_x(700, 1), 155);
        select(None);
        assert_eq!(current(), Language::system());
    }
}
