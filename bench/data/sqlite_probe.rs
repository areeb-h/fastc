//! Throwaway probe for bench/data/sqlite-size.sh (DB0, ADR 0083). Copied
//! into a scratch copy of crates/cli as src/sqlite_probe.rs; never part of
//! the shipped compiler. It calls the SQLite entry points a `fastc check`
//! that applies migrations and describes statements would call, so the
//! linker keeps the same code. With FASTC_SQLITE_PROBE set, `fastc` runs
//! it and prints what it found; otherwise it does nothing.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;

#[repr(C)]
pub struct Db { _p: [u8; 0] }
#[repr(C)]
pub struct Stmt { _p: [u8; 0] }

type Auth = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char, *const c_char, *const c_char) -> c_int;
type Progress = unsafe extern "C" fn(*mut c_void) -> c_int;

extern "C" {
    fn sqlite3_config(op: c_int, ...) -> c_int;
    fn sqlite3_libversion() -> *const c_char;
    fn sqlite3_open_v2(name: *const c_char, db: *mut *mut Db, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_db_config(db: *mut Db, op: c_int, ...) -> c_int;
    fn sqlite3_limit(db: *mut Db, id: c_int, value: c_int) -> c_int;
    fn sqlite3_set_authorizer(db: *mut Db, f: Option<Auth>, arg: *mut c_void) -> c_int;
    fn sqlite3_progress_handler(db: *mut Db, n: c_int, f: Option<Progress>, arg: *mut c_void);
    fn sqlite3_hard_heap_limit64(n: i64) -> i64;
    fn sqlite3_exec(db: *mut Db, sql: *const c_char, cb: *mut c_void, arg: *mut c_void, err: *mut *mut c_char) -> c_int;
    fn sqlite3_prepare_v3(db: *mut Db, sql: *const c_char, n: c_int, flags: u32, stmt: *mut *mut Stmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_column_count(s: *mut Stmt) -> c_int;
    fn sqlite3_column_name(s: *mut Stmt, i: c_int) -> *const c_char;
    fn sqlite3_column_decltype(s: *mut Stmt, i: c_int) -> *const c_char;
    #[cfg(sqlite_colmeta)]
    fn sqlite3_column_table_name(s: *mut Stmt, i: c_int) -> *const c_char;
    #[cfg(sqlite_colmeta)]
    fn sqlite3_column_origin_name(s: *mut Stmt, i: c_int) -> *const c_char;
    #[cfg(sqlite_colmeta)]
    fn sqlite3_column_database_name(s: *mut Stmt, i: c_int) -> *const c_char;
    #[cfg(sqlite_colmeta)]
    fn sqlite3_table_column_metadata(db: *mut Db, d: *const c_char, t: *const c_char, c: *const c_char,
        ty: *mut *const c_char, coll: *mut *const c_char, nn: *mut c_int, pk: *mut c_int, ai: *mut c_int) -> c_int;
    fn sqlite3_bind_parameter_count(s: *mut Stmt) -> c_int;
    fn sqlite3_bind_parameter_name(s: *mut Stmt, i: c_int) -> *const c_char;
    fn sqlite3_stmt_readonly(s: *mut Stmt) -> c_int;
    fn sqlite3_finalize(s: *mut Stmt) -> c_int;
    fn sqlite3_errmsg(db: *mut Db) -> *const c_char;
    fn sqlite3_close(db: *mut Db) -> c_int;
}

unsafe extern "C" fn authorize(_: *mut c_void, code: c_int, a: *const c_char, b: *const c_char, _: *const c_char, _: *const c_char) -> c_int {
    let name = |p: *const c_char| if p.is_null() { "" } else { CStr::from_ptr(p).to_str().unwrap_or("") };
    match code {
        24 | 25 => 1,                                                           // ATTACH, DETACH
        19 if !matches!(name(a), "foreign_keys" | "table_info" | "table_xinfo") => 1, // PRAGMA
        31 if name(b) == "load_extension" => 1,                                 // FUNCTION
        _ => 0,
    }
}

unsafe extern "C" fn progress(_: *mut c_void) -> c_int { 0 }

fn text(p: *const c_char) -> String {
    if p.is_null() { "-".into() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

pub fn run() {
    unsafe {
        sqlite3_config(9, 1 as c_int); // SQLITE_CONFIG_MEMSTATUS: the heap limit needs it
        println!("sqlite {}", text(sqlite3_libversion()));
        let mut db = ptr::null_mut();
        let name = CString::new("file:/check?vfs=memdb").unwrap();
        if sqlite3_open_v2(name.as_ptr(), &mut db, 0x2 | 0x4 | 0x40, ptr::null()) != 0 {
            println!("open: {}", text(sqlite3_errmsg(db)));
            return;
        }
        sqlite3_db_config(db, 1010, 1 as c_int, ptr::null_mut::<c_int>()); // DEFENSIVE
        sqlite3_db_config(db, 1017, 0 as c_int, ptr::null_mut::<c_int>()); // TRUSTED_SCHEMA off
        sqlite3_db_config(db, 1013, 0 as c_int, ptr::null_mut::<c_int>()); // DQS_DML off
        sqlite3_db_config(db, 1014, 0 as c_int, ptr::null_mut::<c_int>()); // DQS_DDL off
        sqlite3_limit(db, 7, 0); // ATTACHED
        sqlite3_hard_heap_limit64(256 << 20);
        sqlite3_set_authorizer(db, Some(authorize), ptr::null_mut());
        sqlite3_progress_handler(db, 1000, Some(progress), ptr::null_mut());
        let migration = CString::new("CREATE TABLE books(id INTEGER PRIMARY KEY, title TEXT NOT NULL, meta TEXT) STRICT;").unwrap();
        sqlite3_exec(db, migration.as_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        let sql = CString::new("SELECT id, title, json_extract(meta, '$.a') AS a FROM books WHERE id = :id").unwrap();
        let mut st = ptr::null_mut();
        if sqlite3_prepare_v3(db, sql.as_ptr(), -1, 0x01, &mut st, ptr::null_mut()) != 0 {
            println!("prepare: {}", text(sqlite3_errmsg(db)));
        } else {
            println!("readonly {} params {} {}", sqlite3_stmt_readonly(st), sqlite3_bind_parameter_count(st), text(sqlite3_bind_parameter_name(st, 1)));
            for i in 0..sqlite3_column_count(st) {
                #[cfg(sqlite_colmeta)]
                let origin = format!("{}.{}.{}", text(sqlite3_column_database_name(st, i)), text(sqlite3_column_table_name(st, i)), text(sqlite3_column_origin_name(st, i)));
                #[cfg(not(sqlite_colmeta))]
                let origin = String::from("(no column metadata)");
                println!("column {} {} {}", text(sqlite3_column_name(st, i)), text(sqlite3_column_decltype(st, i)), origin);
            }
            sqlite3_finalize(st);
        }
        #[cfg(sqlite_colmeta)]
        {
            let (mut ty, mut coll, mut nn, mut pk, mut ai) = (ptr::null(), ptr::null(), 0, 0, 0);
            let (t, c) = (CString::new("books").unwrap(), CString::new("title").unwrap());
            sqlite3_table_column_metadata(db, ptr::null(), t.as_ptr(), c.as_ptr(), &mut ty, &mut coll, &mut nn, &mut pk, &mut ai);
            println!("books.title {} notnull {nn} pk {pk}", text(ty));
        }
        sqlite3_close(db);
    }
}
