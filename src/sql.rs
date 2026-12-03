//! A small, safe layer over the SQLite that comes with Windows (winsqlite3.dll).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "C" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_exec(db: *mut c_void, sql: *const c_char, cb: *const c_void, arg: *mut c_void, err: *mut *mut c_char) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, n: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
    fn sqlite3_changes(db: *mut c_void) -> c_int;
    fn sqlite3_last_insert_rowid(db: *mut c_void) -> i64;
    fn sqlite3_bind_null(st: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_bind_int64(st: *mut c_void, i: c_int, v: i64) -> c_int;
    fn sqlite3_bind_text(st: *mut c_void, i: c_int, p: *const c_char, n: c_int, free: isize) -> c_int;
    fn sqlite3_bind_blob(st: *mut c_void, i: c_int, p: *const c_void, n: c_int, free: isize) -> c_int;
    fn sqlite3_column_type(st: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_column_int64(st: *mut c_void, i: c_int) -> i64;
    fn sqlite3_column_text(st: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_blob(st: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(st: *mut c_void, i: c_int) -> c_int;
}

const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
const NULL: c_int = 5;
/// SQLite copies the value before the call returns.
const COPY: isize = -1;

#[derive(Debug)]
pub struct Error(pub String);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
pub type Result<T> = std::result::Result<T, Error>;

pub enum Val<'a> {
    Null,
    Int(i64),
    Text(&'a str),
    Blob(&'a [u8]),
}
impl From<i64> for Val<'_> {
    fn from(v: i64) -> Self {
        Val::Int(v)
    }
}
impl From<u32> for Val<'_> {
    fn from(v: u32) -> Self {
        Val::Int(v as i64)
    }
}
impl From<bool> for Val<'_> {
    fn from(v: bool) -> Self {
        Val::Int(v as i64)
    }
}
impl From<Option<i64>> for Val<'_> {
    fn from(v: Option<i64>) -> Self {
        v.map_or(Val::Null, Val::Int)
    }
}
impl<'a> From<&'a str> for Val<'a> {
    fn from(v: &'a str) -> Self {
        Val::Text(v)
    }
}
impl<'a> From<&'a String> for Val<'a> {
    fn from(v: &'a String) -> Self {
        Val::Text(v)
    }
}
impl<'a> From<&'a Option<Vec<u8>>> for Val<'a> {
    fn from(v: &'a Option<Vec<u8>>) -> Self {
        v.as_deref().map_or(Val::Null, Val::Blob)
    }
}

/// `vals![a, b]` – the values for ?1, ?2…
#[macro_export]
macro_rules! vals {
    ($($v:expr),* $(,)?) => { &[$($crate::sql::Val::from($v)),*][..] };
}

pub struct Db(*mut c_void);
// Only ever used behind a lock, one thread at a time.
unsafe impl Send for Db {}

pub struct Row(*mut c_void);

impl Row {
    pub fn int(&self, i: i32) -> i64 {
        unsafe { sqlite3_column_int64(self.0, i) }
    }
    pub fn opt_int(&self, i: i32) -> Option<i64> {
        (unsafe { sqlite3_column_type(self.0, i) } != NULL).then(|| self.int(i))
    }
    pub fn text(&self, i: i32) -> String {
        unsafe {
            let p = sqlite3_column_text(self.0, i);
            if p.is_null() {
                return String::new();
            }
            let n = sqlite3_column_bytes(self.0, i) as usize;
            String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned()
        }
    }
    pub fn blob(&self, i: i32) -> Option<Vec<u8>> {
        unsafe {
            if sqlite3_column_type(self.0, i) == NULL {
                return None;
            }
            let p = sqlite3_column_blob(self.0, i);
            let n = sqlite3_column_bytes(self.0, i) as usize;
            Some(if p.is_null() { vec![] } else { std::slice::from_raw_parts(p, n).to_vec() })
        }
    }
}

struct Stmt(*mut c_void);
impl Drop for Stmt {
    fn drop(&mut self) {
        unsafe { sqlite3_finalize(self.0) };
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        Self::open_name(&path.to_string_lossy())
    }
    pub fn memory() -> Result<Db> {
        Self::open_name(":memory:")
    }
    fn open_name(name: &str) -> Result<Db> {
        let c = CString::new(name).map_err(|e| Error(e.to_string()))?;
        let mut p = null_mut();
        // Read, write, create; safe to hand between threads.
        let r = unsafe { sqlite3_open_v2(c.as_ptr(), &mut p, 0x2 | 0x4 | 0x10000, null()) };
        let db = Db(p);
        if r != OK {
            return Err(db.err());
        }
        unsafe { sqlite3_busy_timeout(db.0, 3000) };
        Ok(db)
    }

    fn err(&self) -> Error {
        unsafe {
            if self.0.is_null() {
                return Error("out of memory".into());
            }
            Error(CStr::from_ptr(sqlite3_errmsg(self.0)).to_string_lossy().into_owned())
        }
    }

    /// Several statements without values.
    pub fn batch(&self, sql: &str) -> Result<()> {
        let c = CString::new(sql).map_err(|e| Error(e.to_string()))?;
        match unsafe { sqlite3_exec(self.0, c.as_ptr(), null(), null_mut(), null_mut()) } {
            OK => Ok(()),
            _ => Err(self.err()),
        }
    }

    fn prepare(&self, sql: &str, v: &[Val]) -> Result<Stmt> {
        unsafe {
            let mut st = null_mut();
            if sqlite3_prepare_v2(self.0, sql.as_ptr() as _, sql.len() as c_int, &mut st, null_mut()) != OK {
                return Err(self.err());
            }
            let st = Stmt(st);
            for (i, v) in v.iter().enumerate() {
                let i = i as c_int + 1;
                let r = match v {
                    Val::Null => sqlite3_bind_null(st.0, i),
                    Val::Int(n) => sqlite3_bind_int64(st.0, i, *n),
                    Val::Text(s) => sqlite3_bind_text(st.0, i, s.as_ptr() as _, s.len() as c_int, COPY),
                    Val::Blob(b) => sqlite3_bind_blob(st.0, i, b.as_ptr() as _, b.len() as c_int, COPY),
                };
                if r != OK {
                    return Err(self.err());
                }
            }
            Ok(st)
        }
    }

    /// How many rows changed.
    pub fn run(&self, sql: &str, v: &[Val]) -> Result<usize> {
        self.rows(sql, v, |_| ())?;
        Ok(unsafe { sqlite3_changes(self.0) } as usize)
    }

    pub fn rows<T>(&self, sql: &str, v: &[Val], f: impl Fn(&Row) -> T) -> Result<Vec<T>> {
        let st = self.prepare(sql, v)?;
        let mut out = vec![];
        loop {
            match unsafe { sqlite3_step(st.0) } {
                ROW => out.push(f(&Row(st.0))),
                DONE => return Ok(out),
                _ => return Err(self.err()),
            }
        }
    }

    pub fn one<T>(&self, sql: &str, v: &[Val], f: impl Fn(&Row) -> T) -> Result<Option<T>> {
        Ok(self.rows(sql, v, f)?.into_iter().next())
    }

    pub fn last_id(&self) -> i64 {
        unsafe { sqlite3_last_insert_rowid(self.0) }
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { sqlite3_close_v2(self.0) };
    }
}
