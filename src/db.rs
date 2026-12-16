use crate::wide;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
    ptr::{null, null_mut},
};

type Ptr = *mut c_void;
pub type Result<T> = std::result::Result<T, String>;

// 仅使用 Windows 提供的 SQLite，保持与 1.x 相同的表结构。
// 参数与 SQL 分开绑定，避免名称中的引号改变 SQL。
#[link(name = "winsqlite3")]
extern "C" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut Ptr, flags: i32, vfs: *const c_char) -> i32;
    fn sqlite3_close(db: Ptr) -> i32;
    fn sqlite3_busy_timeout(db: Ptr, ms: i32) -> i32;
    fn sqlite3_prepare_v2(
        db: Ptr,
        sql: *const c_char,
        n: i32,
        q: *mut Ptr,
        tail: *mut *const c_char,
    ) -> i32;
    fn sqlite3_bind_text16(
        q: Ptr,
        i: i32,
        data: *const u16,
        n: i32,
        free: Option<unsafe extern "C" fn(Ptr)>,
    ) -> i32;
    fn sqlite3_step(q: Ptr) -> i32;
    fn sqlite3_column_text(q: Ptr, i: i32) -> *const c_char;
    fn sqlite3_column_int64(q: Ptr, i: i32) -> i64;
    fn sqlite3_finalize(q: Ptr) -> i32;
    fn sqlite3_errmsg(db: Ptr) -> *const c_char;
}

pub struct Db(Ptr);
pub struct Row(Ptr);
impl Drop for Db {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}
impl Drop for Row {
    fn drop(&mut self) {
        unsafe {
            sqlite3_finalize(self.0);
        }
    }
}
impl Row {
    pub fn number(&self, i: i32) -> i64 {
        unsafe { sqlite3_column_int64(self.0, i) }
    }
    pub fn text(&self, i: i32) -> String {
        unsafe {
            let p = sqlite3_column_text(self.0, i);
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
}

impl Db {
    pub fn open(folder: &Path, readonly: bool) -> Result<Self> {
        unsafe {
            let path = folder.join("counts.db");
            let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "统计目录无效")?;
            let mut handle = null_mut();
            let rc = sqlite3_open_v2(
                c.as_ptr(),
                &mut handle,
                if readonly { 1 } else { 2 | 4 },
                null(),
            );
            if handle.is_null() {
                return Err("无法打开 counts.db".into());
            }
            let db = Self(handle);
            db.check(rc)?;
            db.check(sqlite3_busy_timeout(
                handle,
                if readonly { 500 } else { 200 },
            ))?;
            db.exec("PRAGMA cache_size=-128", &[])?;
            if !readonly {
                db.exec("PRAGMA temp_store=MEMORY", &[])?;
                db.transaction(true, || {
                    db.exec(
                        "CREATE TABLE IF NOT EXISTS info(\
                         id INTEGER PRIMARY KEY,started TEXT NOT NULL)",
                        &[],
                    )?;
                    db.exec(
                        "CREATE TABLE IF NOT EXISTS icons(\
                         name TEXT PRIMARY KEY,firstSeen TEXT NOT NULL,\
                         present INTEGER NOT NULL) WITHOUT ROWID",
                        &[],
                    )?;
                    db.exec(
                        "CREATE TABLE IF NOT EXISTS daily(\
                         name TEXT,day TEXT,hits INTEGER NOT NULL,last TEXT NOT NULL,\
                         PRIMARY KEY(name,day)) WITHOUT ROWID",
                        &[],
                    )?;
                    db.exec("INSERT OR IGNORE INTO info VALUES(1,?1)", &[&crate::now()])
                })?;
            }
            Ok(db)
        }
    }
    fn check(&self, rc: i32) -> Result<()> {
        unsafe {
            if rc == 0 {
                Ok(())
            } else {
                let p = sqlite3_errmsg(self.0);
                Err(if p.is_null() {
                    format!("SQLite 错误 {rc}")
                } else {
                    CStr::from_ptr(p).to_string_lossy().into_owned()
                })
            }
        }
    }
    pub fn query(&self, sql: &str, args: &[&str], mut read: impl FnMut(&Row)) -> Result<()> {
        unsafe {
            let sql = CString::new(sql).map_err(|_| "SQL 语句无效")?;
            // 所有缓冲区的寿命覆盖整个语句；先释放语句，再释放参数。
            let strings: Vec<_> = args.iter().map(|s| wide(s)).collect();
            let mut ptr = null_mut();
            self.check(sqlite3_prepare_v2(
                self.0,
                sql.as_ptr(),
                -1,
                &mut ptr,
                null_mut(),
            ))?;
            let q = Row(ptr);
            for (index, s) in strings.iter().enumerate() {
                self.check(sqlite3_bind_text16(
                    ptr,
                    index as i32 + 1,
                    s.as_ptr(),
                    -1,
                    None,
                ))?;
            }
            loop {
                match sqlite3_step(ptr) {
                    100 => read(&q),
                    101 => return Ok(()),
                    rc => return self.check(rc),
                }
            }
        }
    }
    fn exec(&self, sql: &str, args: &[&str]) -> Result<()> {
        self.query(sql, args, |_| {})
    }
    pub fn transaction(&self, write: bool, body: impl FnOnce() -> Result<()>) -> Result<()> {
        self.exec(if write { "BEGIN IMMEDIATE" } else { "BEGIN" }, &[])?;
        let res = body().and_then(|_| self.exec("COMMIT", &[]));
        if res.is_err() {
            let _ = self.exec("ROLLBACK", &[]);
        }
        res
    }
    fn observe(&self, name: &str, time: &str) -> Result<()> {
        self.exec(
            "INSERT OR IGNORE INTO icons(name,firstSeen,present) VALUES(?1,substr(?2,1,10),1)",
            &[name, time],
        )
    }
    pub fn inventory(&self, names: &[String], time: &str) -> Result<()> {
        self.transaction(true, || {
            self.exec(
                "CREATE TEMP TABLE IF NOT EXISTS visible(name TEXT PRIMARY KEY) WITHOUT ROWID",
                &[],
            )?;
            self.exec("DELETE FROM visible", &[])?;
            for name in names {
                self.observe(name, time)?;
                self.exec("INSERT OR IGNORE INTO visible VALUES(?1)", &[name])?;
            }
            self.exec(
                "UPDATE icons SET present=1 WHERE present=0 AND name IN visible",
                &[],
            )?;
            self.exec(
                "UPDATE icons SET present=0 WHERE present=1 AND name NOT IN visible",
                &[],
            )
        })
    }
    pub fn count(&self, name: &str, time: &str) -> Result<()> {
        self.transaction(true, || {
            self.observe(name, time)?;
            self.exec(
                "INSERT OR IGNORE INTO daily VALUES(?1,substr(?2,1,10),0,?2)",
                &[name, time],
            )?;
            self.exec(
                "UPDATE daily SET hits=hits+1,last=?2 WHERE name=?1 AND day=substr(?2,1,10)",
                &[name, time],
            )
        })
    }
}
