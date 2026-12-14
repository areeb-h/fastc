//! ADR 0083 DB3: the schema database inside the compiler is closed off
//! from the machine, stops endless work, and describes statements.
use fastc_data::engine::Described;
use fastc_data::sqlite_schema::{MigrationError, SchemaDb};
use std::time::Instant;

fn books() -> SchemaDb {
    let mut db = SchemaDb::open().unwrap();
    db.migrate("CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL, note TEXT) STRICT;
                CREATE TABLE loose (code TEXT PRIMARY KEY, name TEXT NOT NULL);").unwrap();
    db
}

#[test]
fn attach_and_files_are_refused() {
    let dir = std::env::temp_dir().join(format!("fastc-schema-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut db = SchemaDb::open().unwrap();
    for sql in [
        format!("ATTACH '{}' AS x;", dir.join("a.db").display()),
        format!("ATTACH 'file:{}?vfs=memdb' AS x;", dir.join("b.db").display()),
        format!("VACUUM INTO '{}';", dir.join("c.db").display()),
        "PRAGMA writable_schema = ON;".into(),
    ] {
        let e = db.migrate(&sql).unwrap_err();
        assert!(matches!(e, MigrationError::Refused(_) | MigrationError::Sql(_)), "{sql}: {e:?}");
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "a file was created");
    // Extensions are compiled out: the function doesn't exist.
    let e = db.migrate("SELECT load_extension('/tmp/x');").unwrap_err();
    assert!(matches!(&e, MigrationError::Sql(m) if m.contains("no such function")), "{e:?}");
    // The defensive setting protects the schema table.
    db.migrate("CREATE TABLE t (x INTEGER);").unwrap();
    assert!(db.migrate("UPDATE sqlite_schema SET sql = 'x';").is_err());
}

#[test]
fn endless_work_stops_at_the_deadline() {
    let mut db = SchemaDb::open().unwrap();
    let start = Instant::now();
    let e = db.migrate_within("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c;", 0.5).unwrap_err();
    assert_eq!(e, MigrationError::Deadline);
    assert!(start.elapsed().as_secs_f64() < 5.0, "{:?}", start.elapsed());
}

#[test]
fn memory_is_limited() {
    let mut db = SchemaDb::open().unwrap();
    let e = db.migrate_within("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c LIMIT 400000) \
        SELECT length(group_concat(hex(zeroblob(500)), '')) FROM c;", 30.0).unwrap_err();
    assert!(matches!(e, MigrationError::Memory | MigrationError::Sql(_)), "{e:?}");
}

#[test]
fn statements_are_described() {
    let db = books();
    let Described::Ok(d) = db.describe("SELECT id, title, note FROM books WHERE id = ?1") else { panic!() };
    assert!(d.read_only);
    assert_eq!(d.parameters.len(), 1);
    let facts: Vec<_> = d.columns.iter().map(|c| (c.name.as_str(), c.not_null_at_origin, c.enforced)).collect();
    assert_eq!(facts, [("id", true, true), ("title", true, true), ("note", false, true)]);
    let Described::Ok(d) = db.describe("SELECT code, name AS n FROM loose") else { panic!() };
    let facts: Vec<_> = d.columns.iter().map(|c| (c.name.as_str(), c.not_null_at_origin, c.enforced)).collect();
    // A TEXT primary key of a rowid table may be NULL; not STRICT.
    assert_eq!(facts, [("code", false, false), ("n", true, false)]);
    let Described::Ok(d) = db.describe("SELECT count(*) FROM books") else { panic!() };
    assert_eq!(d.columns[0].origin, None);
    let Described::Ok(d) = db.describe("UPDATE books SET note = ?1") else { panic!() };
    assert!(!d.read_only);
    assert!(matches!(db.describe("SELECT nope FROM books"), Described::Unresolved { name, .. } if name == "nope"));
    assert!(matches!(db.describe("SELEC 1"), Described::SyntaxError { .. }));
}

#[test]
fn without_a_schema_names_are_unresolved() {
    let db = SchemaDb::open().unwrap();
    assert!(matches!(db.describe("SELECT id FROM books"), Described::Unresolved { name, .. } if name == "books"));
    assert!(matches!(db.describe("SELECT FROM"), Described::SyntaxError { .. }));
}
