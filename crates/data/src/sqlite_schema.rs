//! SQLite's schema database (ADR 0083 section 7, DB3): an in-memory
//! database inside the compiler that a database's migrations are run
//! on, closed off from the machine (`sqlite/fastc_schema.c`), and that
//! statements are prepared on to describe them.
//!
//! SQLite is built single-threaded, so every call into it holds
//! [`LOCK`]; a [`SchemaDb`] may still move between threads.

use crate::engine::{ColumnDescription, Described, Description, EngineType, TableColumn, TableDescription};
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::sync::Mutex;

#[allow(non_camel_case_types)]
enum sqlite3 {}
#[allow(non_camel_case_types)]
enum sqlite3_stmt {}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_NOMEM: c_int = 7;
const SQLITE_INTERRUPT: c_int = 9;
const SQLITE_AUTH: c_int = 23;

extern "C" {
    fn fastc_schema_open(out: *mut *mut sqlite3) -> c_int;
    fn fastc_schema_arm(db: *mut sqlite3, seconds: c_double);
    fn fastc_schema_stopped(db: *mut sqlite3) -> c_int;
    fn fastc_schema_close(db: *mut sqlite3);
    fn sqlite3_libversion() -> *const c_char;
    fn sqlite3_libversion_number() -> c_int;
    fn sqlite3_exec(db: *mut sqlite3, sql: *const c_char, cb: *const c_void, arg: *mut c_void, err: *mut *mut c_char) -> c_int;
    fn sqlite3_free(p: *mut c_void);
    fn sqlite3_errmsg(db: *mut sqlite3) -> *const c_char;
    fn sqlite3_error_offset(db: *mut sqlite3) -> c_int;
    fn sqlite3_extended_errcode(db: *mut sqlite3) -> c_int;
    fn sqlite3_prepare_v3(db: *mut sqlite3, sql: *const c_char, n: c_int, flags: u32, out: *mut *mut sqlite3_stmt, tail: *mut *const c_char) -> c_int;
    fn sqlite3_finalize(s: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_step(s: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_stmt_readonly(s: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_bind_parameter_count(s: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_bind_text(s: *mut sqlite3_stmt, i: c_int, v: *const c_char, n: c_int, destructor: isize) -> c_int;
    fn sqlite3_column_count(s: *mut sqlite3_stmt) -> c_int;
    fn sqlite3_column_name(s: *mut sqlite3_stmt, i: c_int) -> *const c_char;
    fn sqlite3_column_decltype(s: *mut sqlite3_stmt, i: c_int) -> *const c_char;
    fn sqlite3_column_table_name(s: *mut sqlite3_stmt, i: c_int) -> *const c_char;
    fn sqlite3_column_origin_name(s: *mut sqlite3_stmt, i: c_int) -> *const c_char;
    fn sqlite3_column_text(s: *mut sqlite3_stmt, i: c_int) -> *const c_char;
    fn sqlite3_column_int64(s: *mut sqlite3_stmt, i: c_int) -> i64;
    fn sqlite3_column_type(s: *mut sqlite3_stmt, i: c_int) -> c_int;
    fn sqlite3_table_column_metadata(db: *mut sqlite3, schema: *const c_char, table: *const c_char, column: *const c_char,
        decl: *mut *const c_char, coll: *mut *const c_char, not_null: *mut c_int, primary: *mut c_int, autoinc: *mut c_int) -> c_int;
}

/// Held around every call into SQLite, which is built single-threaded.
static LOCK: Mutex<()> = Mutex::new(());

fn locked() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// How long one migration file, or one statement's description, may
/// run (ADR 0083 section 7).
pub const DEADLINE_SECONDS: f64 = 10.0;

/// The SQLite inside the compiler: `3.55.0` and `3055000`.
pub fn version() -> (String, i32) {
    let _g = locked();
    // SAFETY: both return static data.
    unsafe { (text(sqlite3_libversion()).unwrap_or_default(), sqlite3_libversion_number()) }
}

/// A NUL-terminated string from SQLite, or None for a null pointer.
/// SAFETY: `p` is null or a valid C string that outlives the call.
unsafe fn text(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
}

/// Why a migration failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationError {
    /// Stopped at the deadline: an endless or very long statement.
    Deadline,
    /// Over the schema database's memory limit.
    Memory,
    /// Refused by the closed-off database: `ATTACH`, a PRAGMA outside
    /// the list, a path, an extension.
    Refused(String),
    /// SQLite's own error.
    Sql(String),
}

impl std::fmt::Display for MigrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrationError::Deadline => write!(f, "stopped after {DEADLINE_SECONDS} seconds"),
            MigrationError::Memory => write!(f, "used more than the schema database's 256 MiB"),
            MigrationError::Refused(m) => write!(f, "refused when compiling: {m}: a migration may change only its own database, so ATTACH, DETACH and pragmas other than the schema-reading ones are refused"),
            MigrationError::Sql(m) => write!(f, "{m}"),
        }
    }
}

/// One closed-off schema database.
pub struct SchemaDb {
    db: *mut sqlite3,
}

// SAFETY: the handle is only used while holding LOCK.
unsafe impl Send for SchemaDb {}

impl crate::engine::Schema for SchemaDb {
    fn describe(&self, text: &str) -> Described {
        SchemaDb::describe(self, text)
    }

    fn table(&self, name: &str) -> Option<TableDescription> {
        SchemaDb::table(self, name)
    }

    fn column(&self, table: &str, column: &str) -> Option<(String, bool, bool)> {
        SchemaDb::column(self, table, column)
    }
}

impl SchemaDb {
    /// A new, empty schema database.
    pub fn open() -> Result<SchemaDb, String> {
        let _g = locked();
        let mut db = std::ptr::null_mut();
        // SAFETY: fastc_schema_open sets `db` to a connection or null.
        let rc = unsafe { fastc_schema_open(&mut db) };
        if rc != SQLITE_OK || db.is_null() {
            return Err(format!("the schema database could not be opened (SQLite code {rc})"));
        }
        Ok(SchemaDb { db })
    }

    /// Runs one migration file's statements, within the limits.
    pub fn migrate(&mut self, sql: &str) -> Result<(), MigrationError> {
        self.migrate_within(sql, DEADLINE_SECONDS)
    }

    /// [`SchemaDb::migrate`] with its own deadline, for tests.
    pub fn migrate_within(&mut self, sql: &str, seconds: f64) -> Result<(), MigrationError> {
        let _g = locked();
        let c = CString::new(sql).map_err(|_| MigrationError::Sql("the file holds a NUL byte".into()))?;
        let mut err: *mut c_char = std::ptr::null_mut();
        // SAFETY: a valid connection and C string; the message is freed.
        unsafe {
            fastc_schema_arm(self.db, seconds);
            let rc = sqlite3_exec(self.db, c.as_ptr(), std::ptr::null(), std::ptr::null_mut(), &mut err);
            let message = text(err).unwrap_or_else(|| text(sqlite3_errmsg(self.db)).unwrap_or_default());
            sqlite3_free(err as *mut c_void);
            if rc == SQLITE_OK {
                return Ok(());
            }
            Err(match rc & 0xff {
                _ if fastc_schema_stopped(self.db) != 0 => MigrationError::Deadline,
                SQLITE_INTERRUPT => MigrationError::Deadline,
                SQLITE_NOMEM => MigrationError::Memory,
                SQLITE_AUTH => MigrationError::Refused(message),
                // Opening a path fails in the file system that opens nothing.
                14 => MigrationError::Refused(message),
                _ => MigrationError::Sql(message),
            })
        }
    }

    /// Describes a statement by preparing it (ADR 0083 section 7).
    pub fn describe(&self, sql: &str) -> Described {
        let _g = locked();
        let Ok(c) = CString::new(sql) else {
            return Described::SyntaxError { offset: None, message: "the statement holds a NUL byte".into() };
        };
        let mut stmt = std::ptr::null_mut();
        // SAFETY: valid connection, text and out pointer; finalized below.
        unsafe {
            fastc_schema_arm(self.db, DEADLINE_SECONDS);
            let rc = sqlite3_prepare_v3(self.db, c.as_ptr(), -1, 0, &mut stmt, std::ptr::null_mut());
            if rc == SQLITE_OK && stmt.is_null() {
                return Described::SyntaxError { offset: None, message: "the text holds no statement".into() };
            }
            if rc != SQLITE_OK {
                let message = text(sqlite3_errmsg(self.db)).unwrap_or_default();
                let offset = usize::try_from(sqlite3_error_offset(self.db)).ok();
                let _ = sqlite3_extended_errcode(self.db);
                sqlite3_finalize(stmt);
                return match unresolved(&message) {
                    Some(name) => Described::Unresolved { name, message },
                    None => Described::SyntaxError { offset, message },
                };
            }
            let mut columns = Vec::new();
            for i in 0..sqlite3_column_count(stmt) {
                let name = text(sqlite3_column_name(stmt, i)).unwrap_or_default();
                let table = text(sqlite3_column_table_name(stmt, i));
                let origin = text(sqlite3_column_origin_name(stmt, i));
                let declared = text(sqlite3_column_decltype(stmt, i)).map(EngineType);
                let (not_null_at_origin, enforced) = match (&table, &origin) {
                    (Some(t), Some(o)) => self.column_facts(t, o),
                    _ => (false, false),
                };
                columns.push(ColumnDescription { name, origin: table.zip(origin), declared, not_null_at_origin, enforced });
            }
            let parameters = vec![None; sqlite3_bind_parameter_count(stmt).max(0) as usize];
            let read_only = sqlite3_stmt_readonly(stmt) != 0;
            sqlite3_finalize(stmt);
            Described::Ok(Description { columns, parameters, read_only })
        }
    }

    /// Whether a table's column can't be NULL, and whether its type is
    /// enforced (`STRICT`). Called with LOCK held.
    unsafe fn column_facts(&self, table: &str, column: &str) -> (bool, bool) {
        let (Ok(t), Ok(c)) = (CString::new(table), CString::new(column)) else { return (false, false) };
        let main = c"main";
        let (mut decl, mut coll) = (std::ptr::null(), std::ptr::null());
        let (mut not_null, mut primary, mut autoinc) = (0, 0, 0);
        let rc = sqlite3_table_column_metadata(self.db, main.as_ptr(), t.as_ptr(), c.as_ptr(),
            &mut decl, &mut coll, &mut not_null, &mut primary, &mut autoinc);
        if rc != SQLITE_OK {
            return (false, false);
        }
        let decl = text(decl).unwrap_or_default();
        let (strict, without_rowid, key_columns) = self.table_kind(table);
        // In a STRICT or WITHOUT ROWID table a primary key can't be NULL;
        // in a rowid table only an INTEGER PRIMARY KEY (the rowid) can't.
        let rowid = primary != 0 && key_columns == 1 && decl.eq_ignore_ascii_case("INTEGER") && !without_rowid;
        let key_not_null = primary != 0 && (strict || without_rowid || rowid);
        (not_null != 0 || key_not_null, strict)
    }

    /// Whether a table is STRICT and WITHOUT ROWID, and how many columns
    /// its primary key has. Called with LOCK held.
    unsafe fn table_kind(&self, table: &str) -> (bool, bool, i64) {
        let sql = c"SELECT strict, wr, (SELECT count(*) FROM pragma_table_info(?1) WHERE pk > 0) FROM pragma_table_list WHERE schema = 'main' AND name = ?1";
        let mut stmt = std::ptr::null_mut();
        if sqlite3_prepare_v3(self.db, sql.as_ptr(), -1, 0, &mut stmt, std::ptr::null_mut()) != SQLITE_OK {
            sqlite3_finalize(stmt);
            return (false, false, 0);
        }
        // SQLITE_TRANSIENT: SQLite copies the text.
        sqlite3_bind_text(stmt, 1, table.as_ptr() as *const c_char, table.len() as c_int, -1);
        let found = if sqlite3_step(stmt) == SQLITE_ROW {
            (sqlite3_column_int64(stmt, 0) != 0, sqlite3_column_int64(stmt, 1) != 0, sqlite3_column_int64(stmt, 2))
        } else {
            (false, false, 0)
        };
        sqlite3_finalize(stmt);
        found
    }

    /// A table column's declared type, whether it can't be NULL, and
    /// whether its table is STRICT; None for a column that isn't there.
    pub fn column(&self, table: &str, column: &str) -> Option<(String, bool, bool)> {
        let _g = locked();
        let (Ok(t), Ok(c)) = (CString::new(table), CString::new(column)) else { return None };
        let (mut decl, mut coll) = (std::ptr::null(), std::ptr::null());
        let (mut not_null, mut primary, mut autoinc) = (0, 0, 0);
        // SAFETY: valid connection and C strings.
        unsafe {
            if sqlite3_table_column_metadata(self.db, c"main".as_ptr(), t.as_ptr(), c.as_ptr(),
                &mut decl, &mut coll, &mut not_null, &mut primary, &mut autoinc) != SQLITE_OK {
                return None;
            }
            let declared = text(decl).unwrap_or_default();
            let (null_free, strict) = self.column_facts(table, column);
            Some((declared, null_free, strict))
        }
    }

    /// A table's columns, key, defaults and generated columns, or None
    /// when no table (a view, say) has that name (ADR 0083 section 10).
    pub fn table(&self, table: &str) -> Option<TableDescription> {
        let quoted = table.replace('\'', "''");
        let kind = self.rows(&format!("SELECT strict, wr FROM pragma_table_list WHERE schema = 'main' AND type = 'table' AND name = '{quoted}'")).ok()?;
        let [row] = kind.as_slice() else { return None };
        let enforced = row[0].as_deref() == Some("1");
        let without_rowid = row[1].as_deref() == Some("1");
        let columns = self.rows(&format!("SELECT name, type, \"notnull\", dflt_value IS NOT NULL, pk, hidden FROM pragma_table_xinfo('{quoted}') ORDER BY cid")).ok()?;
        let keys = columns.iter().filter(|c| c[4].as_deref() != Some("0")).count();
        let out = columns.into_iter().map(|c| {
            let get = |i: usize| c[i].clone().unwrap_or_default();
            let (name, declared) = (get(0), get(1));
            let key: u32 = get(4).parse().unwrap_or(0);
            let generated = matches!(get(5).as_str(), "2" | "3");
            // The rowid: a lone INTEGER PRIMARY KEY of a rowid table.
            let assigned = key == 1 && keys == 1 && declared.eq_ignore_ascii_case("INTEGER") && !without_rowid;
            let key_not_null = key > 0 && (enforced || without_rowid || assigned);
            TableColumn { not_null: get(2) == "1" || key_not_null, key, default: get(3) == "1", generated, assigned, name, declared: EngineType(declared) }
        }).collect();
        Some(TableDescription { name: table.to_string(), columns: out, enforced })
    }

    /// Rows of a query run on the schema database, each column as text
    /// (NULL as None): for the schema fingerprint.
    pub fn rows(&self, sql: &str) -> Result<Vec<Vec<Option<String>>>, String> {
        let _g = locked();
        let c = CString::new(sql).map_err(|e| e.to_string())?;
        let mut stmt = std::ptr::null_mut();
        // SAFETY: valid connection and text; finalized below.
        unsafe {
            fastc_schema_arm(self.db, DEADLINE_SECONDS);
            if sqlite3_prepare_v3(self.db, c.as_ptr(), -1, 0, &mut stmt, std::ptr::null_mut()) != SQLITE_OK {
                let m = text(sqlite3_errmsg(self.db)).unwrap_or_default();
                sqlite3_finalize(stmt);
                return Err(m);
            }
            let mut out = Vec::new();
            let n = sqlite3_column_count(stmt);
            loop {
                match sqlite3_step(stmt) {
                    SQLITE_ROW => out.push((0..n).map(|i| {
                        if sqlite3_column_type(stmt, i) == 5 { None } else { text(sqlite3_column_text(stmt, i)) }
                    }).collect()),
                    101 => break,
                    _ => {
                        let m = text(sqlite3_errmsg(self.db)).unwrap_or_default();
                        sqlite3_finalize(stmt);
                        return Err(m);
                    }
                }
            }
            sqlite3_finalize(stmt);
            Ok(out)
        }
    }
}

impl Drop for SchemaDb {
    fn drop(&mut self) {
        let _g = locked();
        // SAFETY: the connection is closed once.
        unsafe { fastc_schema_close(self.db) }
    }
}

/// The query, run on the schema database when compiling and on the live
/// database by `require_schema`, whose rows are the schema's normalized
/// description (section 12), each the table it belongs to and a line:
/// each table, its columns (name, declared type, not-null, default,
/// primary key, hidden or generated), its indexes with their columns and
/// uniqueness, and its foreign keys. `sqlite_` and `fastc_` tables are
/// left out. `modern` (a minimum of 3.37 or newer) reads
/// `pragma_table_list`, which also tells STRICT and WITHOUT ROWID tables;
/// older libraries lack it, so their fingerprint can't see those two.
pub fn fingerprint_sql(modern: bool) -> String {
    let tables = if modern {
        "(SELECT name, strict, wr FROM pragma_table_list WHERE schema = 'main' AND type = 'table')"
    } else {
        "(SELECT name, 0 AS strict, 0 AS wr FROM sqlite_master WHERE type = 'table')"
    };
    let own = "t.name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND t.name NOT LIKE 'fastc\\_%' ESCAPE '\\'";
    format!("\
SELECT t.name AS owner, 'table ' || t.name || CASE WHEN t.strict THEN ' strict' ELSE '' END || CASE WHEN t.wr THEN ' without rowid' ELSE '' END AS line \
  FROM {tables} t WHERE {own} \
UNION ALL \
SELECT t.name, 'column ' || t.name || '.' || c.name || ' ' || c.type || CASE WHEN c.\"notnull\" THEN ' not null' ELSE '' END \
  || CASE WHEN c.dflt_value IS NOT NULL THEN ' default ' || c.dflt_value ELSE '' END \
  || CASE WHEN c.pk > 0 THEN ' key ' || c.pk ELSE '' END || CASE WHEN c.hidden > 0 THEN ' generated ' || c.hidden ELSE '' END \
  FROM {tables} t, pragma_table_xinfo(t.name) c WHERE {own} \
UNION ALL \
SELECT t.name, 'index ' || t.name || '.' || i.name || CASE WHEN i.\"unique\" THEN ' unique' ELSE '' END || ' ' || i.origin || ' (' \
  || (SELECT group_concat(coalesce(x.name, '<expr>'), ', ') FROM pragma_index_info(i.name) x) || ')' \
  FROM {tables} t, pragma_index_list(t.name) i WHERE {own} \
UNION ALL \
SELECT t.name, 'foreign key ' || t.name || '.' || f.\"from\" || ' -> ' || f.\"table\" || '.' || coalesce(f.\"to\", '') \
  || ' on update ' || f.on_update || ' on delete ' || f.on_delete \
  FROM {tables} t, pragma_foreign_key_list(t.name) f WHERE {own} \
ORDER BY 2")
}

/// The fingerprint: the query's rows, one `table<TAB>line` per line.
pub fn fingerprint(db: &SchemaDb, modern: bool) -> Result<String, String> {
    let rows = db.rows(&fingerprint_sql(modern))?;
    Ok(rows.into_iter().map(|r| {
        let mut r = r.into_iter();
        let table = r.next().flatten().unwrap_or_default();
        let line = r.next().flatten().unwrap_or_default();
        format!("{table}\t{line}\n")
    }).collect())
}

/// The table, column or other name SQLite couldn't resolve, when that is
/// what stopped it (`no such table: books`).
pub fn unresolved(message: &str) -> Option<String> {
    ["no such table: ", "no such column: ", "no such view: ", "no such index: "].iter()
        .find_map(|p| message.strip_prefix(p).map(|n| n.trim().to_string()))
}
