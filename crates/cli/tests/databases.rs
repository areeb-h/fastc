//! ADR 0083 DB3: named databases in `fastc.toml`, statements described
//! against the schema their migrations make, `fastc explain sql`,
//! `sqlite_minimum` and `EngineVersion`, migrations with checksums,
//! `require_schema`'s drift and `fastc db`. Each test builds a project
//! in a folder of its own.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").current_dir(dir).args(args).output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

/// A project folder with `files` written into it.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-databases-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, body) in files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, body).unwrap();
    }
    dir
}

const MANIFEST: &str = "[package]\nname = \"books\"\n\n[database.main]\nmigrations = \"migrations/main\"\n";

const BOOKS: &str = "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL, year INTEGER NOT NULL, cover BLOB, note TEXT) STRICT;
CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL) STRICT;
";

#[test]
fn blocks_are_checked_against_the_schema_the_migrations_make() {
    let app = r#"import std.sqlite.{Db, open, one, all, run}

type Book(id: int, title: str)
type Titled(id: int, title: int)
type Extra(id: int)
type Missing(id: int, title: str, author: str)

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    title = "Dune"
    _a: [Book] = db.all(sql { SELECT id, titel FROM books }) catch _ {
        return
    }
    _b: [Titled] = db.all(sql { SELECT id, title FROM books }) catch _ {
        return
    }
    _c: [Extra] = db.all(sql { SELECT id, note FROM books }) catch _ {
        return
    }
    _d: [Missing] = db.all(sql { SELECT id, title FROM books }) catch _ {
        return
    }
    _e = db.run(sql { UPDATE books SET cover = $title }) catch _ {
        return
    }
    _f: str = db.one(sql { SELECT count(*) FROM books }) catch _ {
        return
    }
    _g: [Book] = db.all(sql { SELECT id, title FROM nope }) catch _ {
        return
    }
}
"#;
    let dir = project("check", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", app)]);
    let out = fastc(&dir, &["check", "app.fc"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    for needle in [
        "no such column: titel: the migrations of database `main` make no `titel`",
        "column `title` can never be read into field `title` (int): it holds TEXT, which isn't read as int",
        "column `note` has no field in Extra",
        "field `author` of Missing has no column in the result",
        "`title` meets column `books.cover`, but a str can't go into a BLOB column of a STRICT table",
        "column `count(*)` can never be read into a str: it holds INTEGER, which isn't read as str",
        "no such table: nope: the migrations of database `main` make no `nope`",
    ] {
        assert!(t.contains(needle), "missing {needle:?} in:\n{t}");
    }
}

#[test]
fn explain_sql_gives_levels_and_minimum() {
    let app = r#"import std.sqlite.{Db, open, all, run}

type Book(id: int, title: str)
type Note(id: int, note: str?)

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    _a: [Book] = db.all(sql { SELECT b.id, b.title FROM books b LEFT JOIN authors a ON a.id = b.id }) catch _ {
        return
    }
    _b: [Note] = db.all(sql { SELECT id, note FROM books UNION SELECT id, name FROM authors }) catch _ {
        return
    }
    title = "Dune"
    _c = db.run(sql { INSERT INTO books (title, year) VALUES ($title, 1965) RETURNING id }) catch _ {
        return
    }
    transaction snapshot db as tx lock_timeout 2s {
        _d = tx.run(sql { DELETE FROM books WHERE year < 1900 })?
        transaction tx as sp {
            _e = sp.run(sql { DELETE FROM books WHERE year < 1800 })?
        }
    } catch _ {
        return
    }
}
"#;
    let dir = project("explain", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", app)]);
    let out = fastc(&dir, &["explain", "sql", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    // Acceptance 1: an outer join's column is unknown.
    assert!(t.contains("column title -> title: str: type proven; not null unknown, checked on every row: the statement has an outer join"), "{t}");
    assert!(t.contains("the statement is a compound"), "{t}");
    assert!(t.contains("database main: SQLite 3.37.0 or newer (STRICT tables, migrations/main/0001_books.sql), 1 migration"), "{t}");
    assert!(t.contains("uses: RETURNING (SQLite 3.35.0)"), "{t}");
    assert!(t.contains("?1 = $title (str, bound as TEXT)"), "{t}");
    let json = fastc(&dir, &["explain", "sql", "app.fc", "--json"]);
    let j = String::from_utf8_lossy(&json.stdout);
    assert!(j.starts_with("{\"schema\":\"fastc.explain.sql.v1\""), "{j}");
    assert!(j.contains("\"minimum\":\"3.37.0\""), "{j}");
    // The engine, and what each statement does as the engine reports it.
    assert!(j.contains("{\"name\":\"main\",\"engine\":\"sqlite\","), "{j}");
    assert!(j.contains("\"engine\":\"sqlite\",\"number\":1,"), "{j}");
    assert!(j.contains("\"run_as\":\"all\",\"effect\":\"read\",\"transaction\":null"), "{j}");
    assert!(j.contains("\"effect\":\"write\",\"transaction\":null,\"isolation\":null,\"locks\":[],\"lock_timeout_ms\":null,\"statement_timeout_ms\":null,\"text\":\"INSERT"), "{j}");
    // A block's form, and what the engine runs for it (ADR 0084 Revision 2):
    // SQLite has one writer, so `snapshot` begins as `transaction` does.
    assert!(t.contains("  in a `transaction snapshot` block, begun with BEGIN IMMEDIATE"), "{t}");
    // A nested block is a savepoint.
    assert!(t.contains(" block, begun with SAVEPOINT fastc_1"), "{t}");
    assert!(j.contains("\"isolation\":\"SAVEPOINT fastc_1\""), "{j}");
    // Its `lock_timeout` (ADR 0084 PG3c), SQLite's busy timeout there.
    assert!(t.contains("  limits: lock_timeout 2000ms (until the block ends)"), "{t}");
    assert!(j.contains("\"transaction\":\"snapshot\",\"isolation\":\"BEGIN IMMEDIATE\",\"locks\":[],\"lock_timeout_ms\":2000,\"statement_timeout_ms\":null,\"text\":\"DELETE"), "{j}");
}

#[test]
fn migrations_that_reach_outside_fail_within_the_limits() {
    // Acceptance 2: ATTACH, load_extension and an endless query fail
    // when compiling, naming the file, within the schema database's limits.
    let cases = [
        ("ATTACH DATABASE 'stolen.db' AS x;", "not authorized"),
        ("SELECT load_extension('evil');", "no such function: load_extension"),
        ("PRAGMA writable_schema = ON;", "not authorized"),
        ("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n;", "stopped after 10 seconds"),
    ];
    for (i, (sql, needle)) in cases.iter().enumerate() {
        let dir = project(&format!("hostile-{i}"), &[("fastc.toml", MANIFEST), ("migrations/main/0001_bad.sql", sql),
            ("app.fc", "fn main() {\n}\n")]);
        let started = Instant::now();
        let out = fastc(&dir, &["check", "app.fc"]);
        let t = text(&out);
        assert!(!out.status.success(), "{sql}: {t}");
        assert!(t.contains("migrations/main/0001_bad.sql") && t.contains(needle), "{sql}: {t}");
        assert!(started.elapsed() < Duration::from_secs(30), "{sql} took {:?}", started.elapsed());
        assert!(!dir.join("stolen.db").exists(), "ATTACH made a file");
    }
}

/// A program that migrates the file it is given, checks the schema, or
/// drops a column by hand, by its second argument.
const APP: &str = r#"import std.sqlite.{open, exec, migrate, require_schema}
import std.sql.{SqlError, trusted}
import std.process.{args}

fn go(path: str, mode: str) fails SqlError {
    db = open(path)?
    if mode == "migrate" {
        migrate(db)?
    }
    if mode == "drop" {
        exec(db, trusted("ALTER TABLE books DROP COLUMN note", "a test drops a column by hand"))?
    }
    require_schema(db)?
    print("schema ok")
}

fn main() {
    a: [str] = args() catch []
    go(a[0], a[1]) catch e {
        print("error: {e}")
    }
}
"#;

#[test]
fn require_schema_finds_a_column_dropped_by_hand() {
    let dir = project("drift", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", APP)]);
    assert!(fastc(&dir, &["build", "app.fc", "-o", "app"]).status.success());
    let run = |mode: &str| String::from_utf8_lossy(&Command::new(dir.join("app")).current_dir(&dir).args(["app.db", mode]).output().unwrap().stdout).into_owned();
    assert!(run("check").contains("migration 0001 (books) isn't applied"), "{}", run("check"));
    assert_eq!(run("migrate"), "schema ok\n");
    assert_eq!(run("migrate"), "schema ok\n", "migrating twice applies nothing");
    // Acceptance 3.
    assert_eq!(run("drop"), "error: SchemaDrift(differences: [\"missing: column books.note TEXT\"])\n");
    let status = fastc(&dir, &["db", "status", "main", "app.db"]);
    let t = text(&status);
    assert!(!status.status.success());
    assert!(t.contains("applied  migrations/main/0001_books.sql") && t.contains("drift    missing: column books.note TEXT"), "{t}");
}

#[test]
fn a_migration_changed_after_it_was_applied_is_drift() {
    let dir = project("changed", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", APP)]);
    let first = fastc(&dir, &["run", "app.fc", "app.db", "migrate"]);
    assert_eq!(String::from_utf8_lossy(&first.stdout), "schema ok\n", "{}", text(&first));
    std::fs::write(dir.join("migrations/main/0001_books.sql"), format!("{BOOKS}CREATE INDEX books_year ON books (year);\n")).unwrap();
    // The program is rebuilt with the changed migration, not taken from
    // the cache of the first build.
    let second = fastc(&dir, &["run", "app.fc", "app.db", "check"]);
    let t = String::from_utf8_lossy(&second.stdout);
    assert!(t.contains("migration 0001 (books) changed after it was applied"), "{t}");
    assert!(t.contains("missing: index books.books_year c (year)"), "{t}");
    let migrate = fastc(&dir, &["run", "app.fc", "app.db", "migrate"]);
    assert!(String::from_utf8_lossy(&migrate.stdout).contains("SchemaDrift"), "a changed history applies nothing");
}

#[test]
fn an_older_library_is_refused_at_open() {
    // Acceptance 4. unistr() is SQLite 3.50; the system's library may be
    // older or newer, so the program first asks it.
    let app = r#"import std.sqlite.{open, one}

fn main() {
    db = open(":memory:") catch e {
        print("error: {e}")
        return
    }
    s: str = db.one(sql { SELECT unistr('café') }) catch e {
        print("error: {e}")
        return
    }
    print(s)
}
"#;
    let probe = r#"import std.sqlite.{query, open}

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    rows = query(db, "SELECT sqlite_version()") catch _ {
        return
    }
    print("{rows}")
}
"#;
    let dir = project("version", &[("app.fc", app), ("probe.fc", probe)]);
    let found = String::from_utf8_lossy(&fastc(&dir, &["run", "probe.fc"]).stdout).into_owned();
    let version = found.split('"').nth(1).expect("a version").to_string();
    let n: Vec<i32> = version.split('.').map(|p| p.parse().unwrap()).collect();
    let out = String::from_utf8_lossy(&fastc(&dir, &["run", "app.fc"]).stdout).into_owned();
    if (n[0], n[1]) < (3, 50) {
        assert_eq!(out, format!("error: EngineVersion(found: \"{version}\", needed: \"3.50.0\")\n"));
    } else {
        assert_eq!(out, "café\n");
    }
    let explain = text(&fastc(&dir, &["explain", "sql", "app.fc"]));
    assert!(explain.contains("database main: SQLite 3.50.0 or newer (unistr(), main #1)"), "{explain}");
}

#[test]
fn sqlite_minimum_is_a_promise_the_checker_keeps() {
    let manifest = format!("{MANIFEST}sqlite_minimum = \"3.31\"\n");
    let dir = project("floor", &[("fastc.toml", &manifest), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", "fn main() {\n}\n")]);
    let t = text(&fastc(&dir, &["check", "app.fc"]));
    assert!(t.contains("it uses STRICT tables, which needs SQLite 3.37.0, but fastc.toml's sqlite_minimum is 3.31.0"), "{t}");
    let plain = "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL);\n";
    let app = r#"import std.sqlite.{open, run}

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    t = "x"
    _n = db.run(sql { INSERT INTO books (title) VALUES ($t) RETURNING id }) catch _ {
        return
    }
}
"#;
    let dir = project("floor-statement", &[("fastc.toml", &manifest), ("migrations/main/0001_books.sql", plain), ("app.fc", app)]);
    let t = text(&fastc(&dir, &["check", "app.fc"]));
    assert!(t.contains("this statement uses RETURNING, which needs SQLite 3.35.0, but fastc.toml's sqlite_minimum for `main` is 3.31.0"), "{t}");
}

#[test]
fn destructive_migrations_are_marked() {
    let drop = "ALTER TABLE books DROP COLUMN note;\n";
    let dir = project("destructive", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS),
        ("migrations/main/0002_drop.sql", drop), ("app.fc", "fn main() {\n}\n")]);
    let t = text(&fastc(&dir, &["check", "app.fc"]));
    assert!(t.contains("migrations/main/0002_drop.sql") && t.contains("`DROP COLUMN` destroys data"), "{t}");
    std::fs::write(dir.join("migrations/main/0002_drop.sql"), format!("-- fastc: destructive (notes moved to their own table)\n{drop}")).unwrap();
    let out = fastc(&dir, &["check", "app.fc"]);
    assert!(out.status.success(), "{}", text(&out));
}

const TWO: &str = "[package]\nname = \"two\"\n\n[database.main]\nmigrations = \"m/main\"\n\n[database.logs]\nmigrations = \"m/logs\"\n";

#[test]
fn several_databases_are_named_and_checked() {
    let app = r#"import std.sqlite.{open, run, migrate}

database logs

fn main() {
    logs = open(":memory:", database: "logs") catch e {
        print("error: {e}")
        return
    }
    migrate(logs) catch e {
        print("error: {e}")
        return
    }
    what = "started"
    n = logs.run(sql { INSERT INTO events (what) VALUES ($what) }) catch e {
        print("error: {e}")
        return
    }
    print("logged {n}")
    _m = logs.run(sql main { INSERT INTO books (title) VALUES ($what) }) catch e {
        print("error: {e}")
        return
    }
}
"#;
    let bad = r#"import std.sqlite.{open, run}

fn main() {
    _a = open(":memory:") catch _ {
        return
    }
    _b = open(":memory:", database: "ledger") catch _ {
        return
    }
}
"#;
    let dir = project("two", &[("fastc.toml", TWO), ("m/main/0001_books.sql", "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL);\n"),
        ("m/logs/0001_events.sql", "CREATE TABLE events (id INTEGER PRIMARY KEY, what TEXT NOT NULL);\n"), ("app.fc", app), ("bad.fc", bad),
        ("decl.fc", "database ledger\n\nfn main() {\n}\n"), ("twice.fc", "database main\ndatabase logs\n\nfn main() {\n}\n")]);
    assert_eq!(String::from_utf8_lossy(&fastc(&dir, &["run", "app.fc"]).stdout),
        "logged 1\nerror: WrongDatabase(statement: \"main\", handle: \"logs\")\n");
    let t = text(&fastc(&dir, &["check", "bad.fc"]));
    assert!(t.contains("this `open` doesn't say which database it opens, and the project has several"), "{t}");
    assert!(t.contains("there is no database `ledger`"), "{t}");
    assert!(text(&fastc(&dir, &["check", "decl.fc"])).contains("there is no database `ledger`"));
    assert!(text(&fastc(&dir, &["check", "twice.fc"])).contains("this module already names its database"));
}

#[test]
fn predicates_resolve_columns_where_they_are_spliced() {
    let app = r#"import std.sqlite.{open, one, migrate}

predicate long(pages: int) {
    pages > $pages
}

predicate titled(t: str) {
    title = $t
}

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    migrate(db) catch _ {
        return
    }
    _a: int = db.one(sql { SELECT count(*) FROM books WHERE @{long(300)} }) catch _ {
        return
    }
    n: int = db.one(sql { SELECT count(*) FROM books WHERE @{titled("Dune")} AND year > $(1900) }) catch _ {
        return
    }
    print(n)
}
"#;
    let dir = project("predicates", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", app)]);
    let t = text(&fastc(&dir, &["check", "app.fc"]));
    assert!(t.contains("no such column: pages: the migrations of database `main` make no `pages`"), "{t}");
    assert!(t.contains("the statement includes predicate `long` (line 3)"), "{t}");
    assert!(!t.contains("titled"), "{t}");
    let two = r#"import std.sqlite.{open, one}

database logs

predicate started(what: str) {
    what = $what
}

predicate recent(day: int) {
    day > $day
}

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    _n: int = db.one(sql main { SELECT count(*) FROM books WHERE @{started("x")} }) catch _ {
        return
    }
}
"#;
    let none = "predicate any(n: int) {\n    id > $n\n}\n\nfn main() {\n}\n";
    let dir = project("predicates-two", &[("fastc.toml", TWO), ("m/main/0001_books.sql", "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL);\n"),
        ("m/logs/0001_events.sql", "CREATE TABLE events (id INTEGER PRIMARY KEY, what TEXT NOT NULL);\n"), ("two.fc", two), ("none.fc", none)]);
    let t = text(&fastc(&dir, &["check", "two.fc"]));
    assert!(t.contains("predicate `started` belongs to database `logs`, but this block runs on `main`"), "{t}");
    let t = text(&fastc(&dir, &["check", "none.fc"]));
    assert!(t.contains("this module's predicates have no database, and the project has several"), "{t}");
}

#[test]
fn fastc_db_validates_shows_and_migrates() {
    let dir = project("db-command", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS)]);
    let validate = fastc(&dir, &["db", "validate"]);
    assert!(validate.status.success());
    assert_eq!(String::from_utf8_lossy(&validate.stdout), "database main: 1 migration, 9 schema lines, SQLite 3.37.0 or newer\n");
    let schema = String::from_utf8_lossy(&fastc(&dir, &["db", "schema", "main"]).stdout).into_owned();
    assert!(schema.contains("table books strict\n") && schema.contains("column books.title TEXT not null\n"), "{schema}");
    let status = fastc(&dir, &["db", "status", "main", "app.db"]);
    assert!(!status.status.success());
    assert_eq!(String::from_utf8_lossy(&status.stdout), "database main, at app.db\npending  migrations/main/0001_books.sql\n");
    let migrate = fastc(&dir, &["db", "migrate", "main", "app.db"]);
    assert!(migrate.status.success(), "{}", text(&migrate));
    assert_eq!(String::from_utf8_lossy(&migrate.stdout), "database main, at app.db\napplied  migrations/main/0001_books.sql\nup to date\n");
    assert!(text(&fastc(&dir, &["db", "status", "nope", "app.db"])).contains("there is no database `nope`"));
    assert_eq!(fastc(&dir, &["db"]).status.code(), Some(2));
}

/// ADR 0084 PG3c: a block's `lock_timeout` is SQLite's busy timeout while
/// it is open, and the connection's own (5 seconds) is back after it.
/// `statement_timeout` is refused: SQLite stops no statement.
#[test]
fn a_blocks_lock_timeout_is_the_busy_timeout_while_it_is_open() {
    let app = r#"import std.sqlite.{Db, open}
import std.sql.{SqlError}
import std.time.{monotonic, elapsed, as_millis}

fn wait(other: Db, limited: bool) -> int {
    start = monotonic()
    if limited {
        transaction other as b lock_timeout 200ms {
            _n = b.run(sql { INSERT INTO books (title, year) VALUES ('b', 2) })?
        } catch e {
            print("b: {e}")
        }
    } else {
        transaction other as b {
            _n = b.run(sql { INSERT INTO books (title, year) VALUES ('b', 2) })?
        } catch e {
            print("b: {e}")
        }
    }
    as_millis(elapsed(start))
}

fn work() fails SqlError {
    db = open("busy.db")?
    other = open("busy.db")?
    db.exec(sql { CREATE TABLE IF NOT EXISTS books (id INTEGER PRIMARY KEY, title TEXT NOT NULL, year INTEGER NOT NULL, cover BLOB, note TEXT) STRICT })?
    transaction db as a {
        _n = a.run(sql { INSERT INTO books (title, year) VALUES ('a', 1) })?
        limited = wait(other, true)
        print("limited wait under 2s: {limited >= 150 and limited < 2000}")
        plain = wait(other, false)
        print("default wait over 4s: {plain >= 4000}")
    }
}

fn main() {
    work() catch e => print("failed: {e}")
}
"#;
    let dir = project("busy", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", app)]);
    let out = fastc(&dir, &["run", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).lines().collect::<Vec<_>>(), [
        "b: Busy(message: \"database is locked\")",
        "limited wait under 2s: true",
        "b: Busy(message: \"database is locked\")",
        "default wait over 4s: true",
    ], "{t}");

    let refused = "import std.sqlite.{Db}\nimport std.sql.{SqlError}\n\nfn work(db: Db) fails SqlError {\n    transaction db as tx statement_timeout 2s {\n        _n = tx.run(sql { DELETE FROM books })?\n    }\n}\n\nfn main() {}\n";
    let dir = project("busy-refused", &[("fastc.toml", MANIFEST), ("migrations/main/0001_books.sql", BOOKS), ("app.fc", refused)]);
    let t = text(&fastc(&dir, &["check", "app.fc"]));
    assert!(t.contains("SQLite has no `statement_timeout`: a statement there runs until it ends"), "{t}");
    assert!(t.contains("(transaction.statement_timeout)"), "{t}");
}
