//! A project's databases (ADR 0083 section 2, DB3): each one's name,
//! engine, migrations, the schema database they build when compiling,
//! the schema fingerprint the program checks at run time, and the
//! oldest engine library it accepts.
//!
//! With no `[database…]` table there is one database, `main`, of engine
//! `sqlite`, with no schema: every column is unknown, and a statement
//! is checked up to the first name it can't resolve.

use crate::engine::{Described, Engine};
use crate::shape;
use crate::sqlite_schema::{MigrationError, SchemaDb};
use std::sync::Mutex;

/// One migration file: `migrations/main/0001_create_books.sql`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Migration {
    pub version: u32,
    /// `create_books`.
    pub name: String,
    /// The file, relative to the project, for messages.
    pub file: String,
    pub text: String,
    /// The SHA-256 of `text`, in hex.
    pub sha256: String,
    /// `-- fastc: destructive (reason)`.
    pub destructive: Option<String>,
}

pub struct Database {
    pub name: String,
    pub engine: &'static dyn Engine,
    pub migrations: Vec<Migration>,
    /// Built from the migrations; None without any.
    pub schema: Option<Mutex<SchemaDb>>,
    /// The normalized schema the migrations make (section 12), one
    /// `table<TAB>line` per line, and the query that reads it.
    pub fingerprint: String,
    pub fingerprint_sql: String,
    /// The oldest library the migrations need, as SQLite numbers it: the
    /// newest feature they use, at least `floor` and std.sqlite's own
    /// minimum. The program's statements can raise it.
    pub minimum: i32,
    /// `sqlite_minimum` from fastc.toml: the oldest library the project
    /// says it supports, so a feature newer than it is an error.
    pub floor: Option<i32>,
    /// The features the migrations use, with the file and version of each.
    pub features: Vec<(String, i32, String)>,
    /// `exclusive = true`: objects the migrations don't make are drift.
    pub exclusive: bool,
}

impl Database {
    /// The implicit `main` database of a program without a manifest.
    pub fn implicit() -> Database {
        Database {
            name: "main".into(),
            engine: &crate::sqlite::Sqlite,
            migrations: Vec::new(),
            schema: None,
            fingerprint: String::new(),
            fingerprint_sql: String::new(),
            minimum: crate::shape::BASE_MINIMUM,
            floor: None,
            features: Vec::new(),
            exclusive: false,
        }
    }

    /// Describes a statement on the schema database, or without one on an
    /// empty database (so names are unresolved, not errors).
    pub fn describe(&self, text: &str) -> Described {
        match &self.schema {
            Some(s) => s.lock().unwrap_or_else(|e| e.into_inner()).describe(text),
            None => match SchemaDb::open() {
                Ok(empty) => empty.describe(text),
                Err(_) => Described::NotAvailable,
            },
        }
    }

    /// A table of the schema, for a `table` record (ADR 0083 section 10);
    /// None without a schema or without that table.
    pub fn table(&self, name: &str) -> Option<crate::engine::TableDescription> {
        self.schema.as_ref()?.lock().unwrap_or_else(|e| e.into_inner()).table(name)
    }

    /// A column's declared type, whether it can't be NULL, and whether
    /// its table is STRICT.
    pub fn column(&self, table: &str, column: &str) -> Option<(String, bool, bool)> {
        self.schema.as_ref()?.lock().unwrap_or_else(|e| e.into_inner()).column(table, column)
    }
}

/// The project's databases, in the order the manifest names them.
pub struct Databases {
    pub list: Vec<Database>,
    /// Whether they come from a manifest; otherwise `main` is implicit.
    pub declared: bool,
}

impl Default for Databases {
    fn default() -> Self {
        Databases { list: vec![Database::implicit()], declared: false }
    }
}

impl Databases {
    pub fn named(&self, name: &str) -> Option<&Database> {
        self.list.iter().find(|d| d.name == name)
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.list.iter().position(|d| d.name == name)
    }

    pub fn names(&self) -> Vec<&str> {
        self.list.iter().map(|d| d.name.as_str()).collect()
    }
}

/// A migration that didn't run, or a migrations folder that's wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub file: String,
    pub message: String,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.file, self.message)
    }
}

/// Reads `0001_name.sql` files (name and text, in any order) into
/// migrations ordered by version.
pub fn migrations(dir: &str, files: Vec<(String, String)>) -> Result<Vec<Migration>, LoadError> {
    let mut out: Vec<Migration> = Vec::new();
    for (file, text) in files {
        let path = format!("{dir}/{file}");
        let err = |message: String| LoadError { file: path.clone(), message };
        let Some(stem) = file.strip_suffix(".sql") else { continue };
        let (digits, name) = stem.split_once('_').unwrap_or((stem, ""));
        let version: u32 = match digits.parse() {
            Ok(v) if v > 0 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => v,
            _ => return Err(err("a migration's file is named by its version and a name: `0001_create_books.sql`".into())),
        };
        if let Some(other) = out.iter().find(|m| m.version == version) {
            return Err(err(format!("version {version} is also {}: each migration has its own version", other.file)));
        }
        let destructive = text.lines().find_map(|l| l.trim().strip_prefix("-- fastc: destructive"))
            .map(|r| r.trim().trim_start_matches('(').trim_end_matches(')').trim().to_string());
        out.push(Migration { version, name: name.to_string(), file: path, sha256: crate::sha256::hex(text.as_bytes()), text, destructive });
    }
    out.sort_by_key(|m| m.version);
    Ok(out)
}

/// Statements that destroy data: they need `-- fastc: destructive
/// (reason)` in the file (ADR 0083 section 12).
pub fn destructive_statement(m: &Migration, engine: &dyn Engine) -> Option<String> {
    let toks = shape::tokens(&m.text, &engine.quoting());
    let words = |i: usize| toks.get(i).map(|t| match &t.tok {
        shape::Tok::Word { upper, .. } => upper.as_str(),
        _ => "",
    }).unwrap_or("");
    (0..toks.len()).find_map(|i| match (words(i), words(i + 1)) {
        ("DROP", "TABLE") => Some("DROP TABLE"),
        ("DROP", "COLUMN") => Some("DROP COLUMN"),
        _ => None,
    }).map(str::to_string)
}

/// Builds a database's schema by running its migrations on a closed-off
/// schema database, and records its fingerprint.
pub fn build(name: &str, engine: &'static dyn Engine, migrations: Vec<Migration>, floor: Option<i32>, exclusive: bool)
    -> Result<Database, LoadError> {
    let mut features = Vec::new();
    for m in &migrations {
        let toks = crate::shape::tokens(&m.text, &engine.quoting());
        for (feature, version) in crate::shape::sqlite_features(&toks) {
            if let Some(floor) = floor.filter(|f| version > *f) {
                return Err(LoadError { file: m.file.clone(), message: format!(
                    "it uses {feature}, which needs SQLite {}, but fastc.toml's sqlite_minimum is {} (sql.engine_version)",
                    crate::shape::version_text(version), crate::shape::version_text(floor)) });
            }
            features.push((feature, version, m.file.clone()));
        }
    }
    let mut minimum = features.iter().map(|f| f.1).chain(floor).fold(crate::shape::BASE_MINIMUM, i32::max);
    if migrations.is_empty() {
        return Ok(Database { name: name.into(), engine, migrations, schema: None, fingerprint: String::new(),
            fingerprint_sql: String::new(), minimum, floor, features, exclusive });
    }
    minimum = minimum.max(crate::shape::MIGRATIONS_MINIMUM);
    let mut db = SchemaDb::open().map_err(|m| LoadError { file: name.into(), message: m })?;
    for m in &migrations {
        if let (Some(what), None) = (destructive_statement(m, engine), &m.destructive) {
            return Err(LoadError { file: m.file.clone(), message: format!(
                "`{what}` destroys data: mark the file `-- fastc: destructive (why)` (migration.destructive)") });
        }
        db.migrate(&m.text).map_err(|e| LoadError { file: m.file.clone(), message: match e {
            MigrationError::Sql(s) => s,
            other => other.to_string(),
        } })?;
    }
    let modern = minimum >= 3_037_000;
    let fingerprint = fingerprint(&db, modern).map_err(|m| LoadError { file: name.into(), message: m })?;
    Ok(Database { name: name.into(), engine, migrations, schema: Some(Mutex::new(db)), fingerprint,
        fingerprint_sql: fingerprint_sql(modern), minimum, floor, features, exclusive })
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

static PROJECT: std::sync::OnceLock<Databases> = std::sync::OnceLock::new();

/// Everything about the project's databases that a compiled program
/// depends on beyond its source (ADR 0083 section 2): a cache keyed on
/// source alone must also key on this, or a changed migration would
/// reuse a program built with the old one.
pub fn identity() -> String {
    let mut out = String::new();
    for d in &get().list {
        out.push_str(&format!("database {} {:?} {:?} {}\n", d.name, d.engine.kind(), d.floor, d.exclusive));
        for m in &d.migrations {
            out.push_str(&format!("migration {} {} {}\n", m.version, m.file, m.sha256));
        }
    }
    out
}

/// Sets the databases of the project being compiled, once, before
/// checking: the command line reads them from `fastc.toml`.
pub fn set(databases: Databases) {
    let _ = PROJECT.set(databases);
}

/// The project's databases: those set, or the implicit `main`.
pub fn get() -> &'static Databases {
    PROJECT.get_or_init(Databases::default)
}
