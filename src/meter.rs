use std::collections::{BTreeMap, BTreeSet};
use time::Date;
pub type Key = (i32, u8);
pub fn date(day: i32) -> Date {
    Date::from_julian_day(day + 1721426).unwrap()
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Total {
    pub printed: i64,
    pub edits: i64,
    pub timed: i64,
    pub ms: i64,
}
impl std::ops::AddAssign for Total {
    fn add_assign(&mut self, b: Self) {
        self.printed += b.printed;
        self.edits += b.edits;
        self.timed += b.timed;
        self.ms += b.ms;
    }
}
impl Total {
    pub fn rate(self, wpm: bool) -> Option<f64> {
        (self.ms >= 3000)
            .then(|| self.timed as f64 * if wpm { 12000. } else { 60000. } / self.ms as f64)
    }
    pub fn speed(self, wpm: bool) -> String {
        self.rate(wpm)
            .map(|x| format!("{x:.0}"))
            .unwrap_or("—".into())
    }
    pub fn duration(self) -> String {
        format!(
            "{}:{:02}:{:02}",
            self.ms / 3600000,
            self.ms / 60000 % 60,
            self.ms / 1000 % 60
        )
    }
    pub fn corrections(self) -> String {
        if self.printed + self.edits == 0 {
            "—".into()
        } else {
            format!(
                "{:.1}%",
                100. * self.edits as f64 / (self.printed + self.edits) as f64
            )
        }
    }
}

const WINDOWS: [u64; 2] = [10, 60];

#[derive(Default)]
pub struct Reading {
    cpm: Option<u32>,
    pub active: bool,
}
impl Reading {
    pub fn speed(&self, wpm: bool) -> String {
        match self.cpm {
            Some(cpm) if wpm => ((u64::from(cpm) + 2) / 5).to_string(),
            Some(cpm) => cpm.to_string(),
            None => "—".into(),
        }
    }
}

fn rounded_cpm(total: Total) -> Option<u32> {
    total.rate(false).map(|rate| rate.round_ties_even() as u32)
}

#[derive(Default)]
pub struct Meter {
    pub days: BTreeMap<Key, Total>,
    pub dirty: BTreeSet<Key>,
    seconds: BTreeMap<u64, Total>,
    prev: Option<(Key, u64)>,
    // Display only. Never feed a held reading back into time or daily totals.
    pub(crate) last_valid: [Option<u32>; WINDOWS.len()],
}
impl Meter {
    pub fn reset(&mut self) {
        self.seconds.clear();
        self.prev = None;
    }
    pub fn record(&mut self, k: Key, now: u64, edit: bool) {
        if self.prev.is_some_and(|(key, _)| key.0 != k.0) {
            self.reset();
        }
        let ms = self
            .prev
            .filter(|(key, _)| *key == k)
            .map(|(_, s)| now.saturating_sub(s))
            .filter(|&n| n <= 3000)
            .unwrap_or(0);
        self.prev = Some((k, now));
        let add = Total {
            printed: (!edit) as i64,
            edits: edit as i64,
            timed: (!edit && ms > 0) as i64,
            ms: ms as i64,
        };
        *self.days.entry(k).or_default() += add;
        self.dirty.insert(k);
        let sec = now / 1000;
        *self.seconds.entry(sec).or_default() += add;
        while self
            .seconds
            .first_key_value()
            .is_some_and(|(&s, _)| s + 60 <= sec)
        {
            self.seconds.pop_first();
        }
        // A lone key after a break or a correction must not replace a valid
        // reading with the shrinking tail of an earlier typing session.
        if add.timed == 0 {
            return;
        }
        // Sample at the last keystroke, so time alone cannot change the rate.
        // A display interval may be longer than the measurement window.
        for (i, len) in WINDOWS.into_iter().enumerate() {
            let sample = self.recent(now, len);
            if let Some(cpm) = rounded_cpm(sample).filter(|&rate| rate > 0) {
                self.last_valid[i] = Some(cpm);
            }
        }
    }

    pub fn reading(&self, mode: usize, now: u64, day: i32) -> Reading {
        if let Some(&len) = WINDOWS.get(mode) {
            Reading {
                cpm: self.last_valid[mode],
                active: self.recent(now, len).printed > 0,
            }
        } else {
            let total = self.day(day, 3);
            Reading {
                cpm: rounded_cpm(total),
                active: total.printed > 0,
            }
        }
    }

    fn recent(&self, now: u64, len: u64) -> Total {
        let mut t = Total::default();
        for (&s, &v) in &self.seconds {
            if s + len > now / 1000 {
                t += v;
            }
        }
        t
    }
    pub fn day(&self, d: i32, lang: u8) -> Total {
        let mut t = Total::default();
        for (&(_, l), &v) in self.days.range((d, 0)..=(d, 2)) {
            if lang == 3 || lang == l {
                t += v;
            }
        }
        t
    }
}

// Only current physical state for suppressing repeat events. Never decode characters.
pub struct Held(pub [bool; 256]);
impl Held {
    pub fn accept(&mut self, key: usize, up: bool, num: bool) -> Option<bool> {
        if key >= 255 || key == 0 {
            return None;
        }
        let repeat = std::mem::replace(&mut self.0[key], !up);
        if up
            || repeat
            || [17, 18, 91, 92, 162, 163, 164, 165]
                .into_iter()
                .any(|i| self.0[i])
        {
            return None;
        }
        match key {
            8 | 46 => Some(true),
            32 | 48..=57 | 65..=90 | 106..=111 | 186..=192 | 219..=223 | 226 => Some(false),
            96..=105 if num => Some(false),
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bursts() {
        let mut m = Meter::default();
        for i in 0..=20 {
            m.record((1, 0), i * 200, false);
        }
        let t = m.day(1, 3);
        assert_eq!(t.speed(false), "300");
        assert_eq!(t.speed(true), "60");
        m.record((1, 0), 8000, false);
        m.record((1, 0), 8500, true);
        assert_eq!(
            m.day(1, 3),
            Total {
                printed: 22,
                edits: 1,
                timed: 20,
                ms: 4500
            }
        );
        m.record((1, 1), 8900, false);
        assert_eq!(m.day(1, 1).rate(false), None);
        assert_eq!(m.recent(19000, 10), Total::default());
        assert_eq!(m.recent(19000, 60).printed, 23);
        m.reset();
        m.record((1, 1), 9100, false);
        assert_eq!(m.day(1, 3).ms, 4500);
        m.record((2, 1), 9500, false);
        assert_eq!(m.recent(9600, 60).printed, 1);
        assert_eq!(date(0).to_string(), "0001-01-01");
    }
    #[test]
    fn widget_holds_last_rate_until_another_valid_sample() {
        let mut m = Meter::default();
        for i in 0..=20 {
            m.record((1, 0), i * 200, false);
        }
        let day = m.day(1, 3);
        for mode in 0..=1 {
            assert_eq!(m.reading(mode, 4000, 1).speed(false), "300");
            let idle = m.reading(mode, 300_000, 1);
            assert!(!idle.active);
            assert_eq!(idle.speed(false), "300");
            assert_eq!(idle.speed(true), "60");
        }
        assert_eq!(day, m.day(1, 3));
        m.record((1, 0), 301_000, false);
        assert_eq!(m.reading(1, 301_000, 1).speed(false), "300");
        for i in 1..=10 {
            m.record((1, 0), 301_000 + i * 300, false);
        }
        for mode in 0..=1 {
            assert_eq!(m.reading(mode, 304_000, 1).speed(false), "200");
        }
        assert_eq!(m.day(1, 3).ms, 7000);
    }

    #[test]
    fn widget_keeps_separate_windows_without_reusing_yesterdays_daily_average() {
        let mut m = Meter::default();
        assert_eq!(m.reading(1, 0, 1).speed(false), "—");
        for i in 0..=20 {
            m.record((1, 0), i * 200, false);
        }
        for i in 0..=10 {
            m.record((1, 0), 20_000 + i * 300, false);
        }
        // Neither window was drawn before the first long idle period.
        assert_eq!(m.reading(0, 120_000, 1).speed(false), "200");
        assert_eq!(m.reading(1, 120_000, 1).speed(false), "257");
        m.reset();
        assert_eq!(m.reading(1, 121_000, 2).speed(false), "257");
        assert_eq!(m.reading(2, 121_000, 2).speed(false), "—");
    }

    #[test]
    fn lone_key_and_edits_after_a_break_do_not_resample_the_previous_burst() {
        let mut m = Meter::default();
        for i in 0..=15 {
            m.record((1, 0), i * 200, false);
        }
        for i in 1..=10 {
            m.record((1, 0), 3000 + i * 300, false);
        }
        let before = m.last_valid;
        assert_eq!(before, [Some(250), Some(250)]);
        // Part of the old burst has left the window at each of these points.
        for t in [12_000, 62_000] {
            m.record((1, 0), t, false);
            m.record((1, 0), t + 500, true);
            assert_eq!(m.last_valid, before);
        }
        let day = m.day(1, 3);
        for mode in 0..=1 {
            let idle = m.reading(mode, 86_400_000, 2);
            assert!(!idle.active);
            assert_eq!(idle.speed(false), "250");
        }
        assert_eq!(m.day(1, 3), day);
        assert_eq!(m.day(2, 3), Total::default());
    }

    #[test]
    fn filters() {
        let mut h = Held([false; 256]);
        assert_eq!(h.accept(65, false, true), Some(false));
        assert_eq!(h.accept(65, false, true), None);
        h.accept(17, false, true);
        assert_eq!(h.accept(86, false, true), None);
        h.accept(17, true, true);
        assert_eq!(h.accept(8, false, true), Some(true));
    }
}
