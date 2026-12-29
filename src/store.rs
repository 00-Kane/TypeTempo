use crate::meter::{Meter, Total};
use std::{
    ffi::{c_char, c_void, CString},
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
            return Err("Не удалось открыть журнал".into());
        }
        db.run("CREATE TABLE IF NOT EXISTS daily(day INTEGER NOT NULL,lang INTEGER NOT NULL,printed INTEGER NOT NULL,edits INTEGER NOT NULL,timed INTEGER NOT NULL,millis INTEGER NOT NULL,PRIMARY KEY(day,lang)) WITHOUT ROWID")?;
        unsafe {
            let mut stmt = ptr::null_mut();
            if sqlite3_prepare_v2(
                db.0,
                c"SELECT day,lang,printed,edits,timed,millis FROM daily".as_ptr(),
                -1,
                &mut stmt,
                ptr::null_mut(),
            ) != 0
            {
                return Err("Неверная схема журнала".into());
            }
            let mut code = sqlite3_step(stmt);
            while code == 100 {
                let get = |i| sqlite3_column_int64(stmt, i);
                if (0..=3652058).contains(&get(0)) && (0..=2).contains(&get(1)) {
                    meter.days.insert(
                        (get(0) as i32, get(1) as u8),
                        Total {
                            printed: get(2),
                            edits: get(3),
                            timed: get(4),
                            ms: get(5),
                        },
                    );
                }
                code = sqlite3_step(stmt);
            }
            sqlite3_finalize(stmt);
            if code != 101 {
                return Err("Не удалось прочесть журнал".into());
            }
        }
        Ok(db)
    }
    fn run(&self, sql: &str) -> Result<(), String> {
        let sql = CString::new(sql).unwrap();
        let null = ptr::null_mut();
        if unsafe { sqlite3_exec(self.0, sql.as_ptr(), null, null, null) } == 0 {
            Ok(())
        } else {
            Err("Ошибка записи SQLite".into())
        }
    }
    pub fn clear(&self, m: &mut Meter) -> Result<(), String> {
        self.run("DELETE FROM daily")?;
        *m = Meter::default();
        Ok(())
    }
    pub fn flush(&self, m: &mut Meter) -> Result<(), String> {
        if m.dirty.is_empty() {
            return Ok(());
        }
        self.run("BEGIN IMMEDIATE")?;
        let result = m
            .dirty
            .iter()
            .try_for_each(|&(d, l)| {
                let t = m.days[&(d, l)];
                self.run(&format!(
                    "INSERT OR REPLACE INTO daily VALUES({d},{l},{},{},{},{})",
                    t.printed, t.edits, t.timed, t.ms
                ))
            })
            .and_then(|_| self.run("COMMIT"));
        if result.is_ok() {
            m.dirty.clear()
        } else {
            let _ = self.run("ROLLBACK");
        }
        result
    }
}
#[test]
fn restart() {
    let path = std::env::temp_dir().join(format!("tempo-test-{}.db", std::process::id()));
    assert!(!path.exists());
    let mut m = Meter::default();
    {
        let db = Db::open(&path, &mut m).unwrap();
        m.record((42, 1), 1000, false);
        db.flush(&mut m).unwrap();
    }
    {
        let mut b = Meter::default();
        let db = Db::open(&path, &mut b).unwrap();
        assert_eq!(b.days, m.days);
        db.clear(&mut b).unwrap();
    }
    std::fs::remove_file(path).unwrap();
}
