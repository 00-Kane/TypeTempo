use crate::i18n::ui;
use crate::meter::{Meter, Total};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
};
type Ptr = *mut c_void;
#[link(name = "winsqlite3")]
extern "C" {
    fn sqlite3_open16(path: *const u16, db: *mut Ptr) -> i32;
    fn sqlite3_exec(db: Ptr, sql: *const c_char, callback: Ptr, data: Ptr, error: Ptr) -> i32;
    fn sqlite3_prepare_v2(db: Ptr, sql: *const c_char, len: i32, stmt: *mut Ptr, tail: Ptr) -> i32;
    fn sqlite3_step(stmt: Ptr) -> i32;
    fn sqlite3_column_int64(stmt: Ptr, index: i32) -> i64;
    fn sqlite3_finalize(stmt: Ptr) -> i32;
    fn sqlite3_close(db: Ptr) -> i32;
}
pub struct Db(Ptr);
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}
impl Db {
    pub fn open(path: &Path, meter: &mut Meter) -> Result<Self, String> {
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut db = Self(ptr::null_mut());
        if unsafe { sqlite3_open16(wide.as_ptr(), &mut db.0) } != 0 {
            return Err(ui().open_error.into());
        }
        db.run("CREATE TABLE IF NOT EXISTS daily(day INTEGER NOT NULL,lang INTEGER NOT NULL,printed INTEGER NOT NULL,edits INTEGER NOT NULL,timed INTEGER NOT NULL,millis INTEGER NOT NULL,PRIMARY KEY(day,lang)) WITHOUT ROWID")?;
        db.run("CREATE TABLE IF NOT EXISTS widget_rates(id INTEGER PRIMARY KEY CHECK (id=1), live INTEGER NOT NULL, minute INTEGER NOT NULL)")?;
        db.rows(
            c"SELECT day,lang,printed,edits,timed,millis FROM daily",
            |[day, lang, printed, edits, timed, ms]| {
                if (0..=3652058).contains(&day) && (0..=2).contains(&lang) {
                    meter.days.insert(
                        (day as i32, lang as u8),
                        Total {
                            printed,
                            edits,
                            timed,
                            ms,
                        },
                    );
                }
            },
        )?;
        // One row, no dates or history. Zero means no sample for this window yet.
        db.rows(
            c"SELECT live,minute FROM widget_rates WHERE id=1",
            |rates: [i64; 2]| {
                meter.last_valid = rates.map(|v| u32::try_from(v).ok().filter(|&v| v > 0));
            },
        )?;
        Ok(db)
    }
    fn rows<const N: usize>(
        &self,
        sql: &CStr,
        mut row: impl FnMut([i64; N]),
    ) -> Result<(), String> {
        unsafe {
            let mut stmt = ptr::null_mut();
            if sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut stmt, ptr::null_mut()) != 0 {
                return Err(ui().schema_error.into());
            }
            let mut code = sqlite3_step(stmt);
            while code == 100 {
                row(std::array::from_fn(|i| {
                    sqlite3_column_int64(stmt, i as i32)
                }));
                code = sqlite3_step(stmt);
            }
            sqlite3_finalize(stmt);
            if code != 101 {
                return Err(ui().read_error.into());
            }
        }
        Ok(())
    }
    fn run(&self, sql: &str) -> Result<(), String> {
        let sql = CString::new(sql).unwrap();
        let null = ptr::null_mut();
        if unsafe { sqlite3_exec(self.0, sql.as_ptr(), null, null, null) } == 0 {
            Ok(())
        } else {
            Err(ui().write_error.into())
        }
    }
    fn transaction(&self, write: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        self.run("BEGIN IMMEDIATE")?;
        let result = write().and_then(|_| self.run("COMMIT"));
        if result.is_err() {
            let _ = self.run("ROLLBACK");
        }
        result
    }
    pub fn clear(&self, m: &mut Meter) -> Result<(), String> {
        self.transaction(|| self.run("DELETE FROM daily; DELETE FROM widget_rates"))?;
        *m = Meter::default();
        Ok(())
    }
    pub fn flush(&self, m: &mut Meter) -> Result<(), String> {
        if m.dirty.is_empty() {
            return Ok(());
        }
        self.transaction(|| {
            for &(d, l) in &m.dirty {
                let t = m.days[&(d, l)];
                self.run(&format!(
                    "INSERT OR REPLACE INTO daily VALUES({d},{l},{},{},{},{})",
                    t.printed, t.edits, t.timed, t.ms
                ))?;
            }
            let [live, minute] = m.last_valid.map(Option::unwrap_or_default);
            self.run(&format!(
                "INSERT OR REPLACE INTO widget_rates(id,live,minute) VALUES(1,{live},{minute})"
            ))
        })?;
        m.dirty.clear();
        Ok(())
    }
}
#[test]
fn restart() {
    let path = std::env::temp_dir().join(format!("tempo-test-{}.db", std::process::id()));
    assert!(!path.exists());
    let mut m = Meter::default();
    {
        let db = Db::open(&path, &mut m).unwrap();
        assert_eq!(m.reading(1, 0, 42).speed(false), "—");
        for i in 0..=20 {
            m.record((42, 1), i * 200, false);
        }
        db.flush(&mut m).unwrap();
        for i in 0..=10 {
            m.record((42, 1), 20_000 + i * 300, false);
        }
        db.flush(&mut m).unwrap();
    }
    {
        let mut b = Meter::default();
        let db = Db::open(&path, &mut b).unwrap();
        assert_eq!(b.days, m.days);
        assert_eq!(b.reading(0, 0, 43).speed(false), "200");
        assert_eq!(b.reading(1, 0, 43).speed(false), "257");
        assert_eq!(b.reading(1, 0, 43).speed(true), "51");
        assert_eq!(b.reading(2, 0, 43).speed(false), "—");
        assert!(!b.reading(1, 0, 43).active);
        b.record((43, 1), 1_000, false);
        assert_eq!(b.reading(1, 1_000, 43).speed(false), "257");
        assert_eq!(b.day(43, 3).ms, 0);
        db.clear(&mut b).unwrap();
        assert_eq!(b.last_valid, [None, None]);
    }
    {
        let mut cleared = Meter::default();
        let _db = Db::open(&path, &mut cleared).unwrap();
        assert!(cleared.days.is_empty());
        assert_eq!(cleared.last_valid, [None, None]);
    }
    std::fs::remove_file(path).unwrap();
}
