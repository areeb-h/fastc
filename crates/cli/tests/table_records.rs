//! ADR 0083 DB6: `table` records and their key operations. Each test
//! builds a project with migrations in a folder of its own, since a
//! `table` record is checked against the schema they make.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").current_dir(dir).args(args).output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

const MANIFEST: &str = "[package]\nname = \"books\"\n\n[database.main]\nmigrations = \"migrations/main\"\n";

const BOOKS: &str = "CREATE TABLE books (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  author TEXT NOT NULL,
  year INTEGER NOT NULL DEFAULT 2000,
  note TEXT,
  slug TEXT GENERATED ALWAYS AS (lower(title)) VIRTUAL
) STRICT;
CREATE TABLE pairs (a INTEGER NOT NULL, b INTEGER NOT NULL, PRIMARY KEY (a, b)) STRICT;
CREATE TABLE loose (code TEXT PRIMARY KEY, name TEXT);
CREATE TABLE nokey (name TEXT);
CREATE TABLE codes (code TEXT PRIMARY KEY, name TEXT NOT NULL, extra TEXT NOT NULL) STRICT;
";

/// A project of the books schema and `app`, in a folder named `name`.
fn project(name: &str, app: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-tables-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("migrations/main")).unwrap();
    std::fs::write(dir.join("fastc.toml"), MANIFEST).unwrap();
    std::fs::write(dir.join("migrations/main/0001_books.sql"), BOOKS).unwrap();
    std::fs::write(dir.join("app.fc"), app).unwrap();
    dir
}

const BOOK: &str = "type Book(id: int, title: str, author: str, year: int, note: str?, slug: str?) table books\n";

#[test]
fn key_operations_read_and_write_by_key() {
    let app = format!(r#"import std.sqlite.{{Db, open, migrate, one}}
import std.sql.{{SqlError}}

{BOOK}
fn go() fails SqlError {{
    db = open(":memory:")?
    migrate(db)?
    title = "Dune"
    id = db.insert[Book](title:, author: "Herbert", note: none)?
    other = db.insert[Book](title: "Emma", author: "Austen", year: 1815, note: none)?
    print("keys {{id}} {{other}}")
    b = db.require[Book](id)?
    print("{{b.title}} {{b.author}} {{b.year}} {{b.slug catch "-"}}")
    print("updated {{db.update[Book](id, year: 1965, note: "classic")?}}")
    if let g = db.get[Book](id)? {{
        print("{{g.title}} {{g.year}} {{g.note catch "-"}}")
    }}
    print("deleted {{db.delete[Book](other)?}} {{db.delete[Book](other)?}}")
    print("updated a missing key {{db.update[Book](other, year: 1)?}}")
    if let _ = db.get[Book](other)? {{
        print("still there")
    }}
    n: int = db.one(sql {{ SELECT count(*) FROM books }})?
    print("count {{n}}")
    _ = db.require[Book](other) catch e {{
        print("require: {{e}}")
        return
    }}
}}

fn main() {{
    go() catch e {{
        print("error {{e}}")
    }}
}}
"#);
    let dir = project("run", &app);
    let out = fastc(&dir, &["run", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert!(t.starts_with("keys 1 2\nDune Herbert 2000 dune\nupdated true\nDune 1965 classic\ndeleted true false\nupdated a missing key false\n"), "{t}");
    assert!(t.contains("count 1\nrequire: NoRow\n"), "{t}");
}

#[test]
fn two_concurrent_field_updates_survive() {
    // Acceptance (ADR 0083 DB6): an update writes only the fields it
    // names, so two connections changing different fields of one row
    // both keep their change.
    let app = format!(r#"import std.sqlite.{{Db, open, migrate}}
import std.sql.{{SqlError}}

{BOOK}
fn go(path: str) fails SqlError {{
    a = open(path)?
    migrate(a)?
    b = open(path)?
    id = a.insert[Book](title: "Dune", author: "Herbert", note: none)?
    first = a.require[Book](id)?
    second = b.require[Book](id)?
    a.update[Book](id, title: "{{first.title}}, revised")?
    b.update[Book](id, year: second.year + 1)?
    now = a.require[Book](id)?
    print("{{now.title}} {{now.year}}")
}}

fn main() {{
    go("concurrent.db") catch e {{
        print("error {{e}}")
    }}
}}
"#);
    let dir = project("concurrent", &app);
    let out = fastc(&dir, &["run", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert_eq!(t, "Dune, revised 2001\n");
}

#[test]
fn update_evaluates_the_key_first_as_written() {
    let app = format!(r#"import std.sqlite.{{Db, open, migrate}}
import std.sql.{{SqlError}}

{BOOK}
fn key(id: int) -> int {{
    print("key")
    id
}}

fn year() -> int {{
    print("year")
    1965
}}

fn go() fails SqlError {{
    db = open(":memory:")?
    migrate(db)?
    id = db.insert[Book](title: "Dune", author: "Herbert", note: none)?
    db.update[Book](key(id), year: year())?
    print("{{db.require[Book](id)?.year}}")
}}

fn main() {{
    go() catch e {{
        print("error {{e}}")
    }}
}}
"#);
    let dir = project("order", &app);
    let out = fastc(&dir, &["run", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert_eq!(t, "key\nyear\n1965\n");
}

#[test]
fn key_operations_work_in_transactions() {
    let app = format!(r#"import std.sqlite.{{Db, open, migrate, one}}
import std.sql.{{SqlError}}

{BOOK}
type Stop = Refused

fn go() fails SqlError {{
    db = open(":memory:")?
    migrate(db)?
    transaction db as tx {{
        id = tx.insert[Book](title: "Dune", author: "Herbert", note: none)?
        tx.update[Book](id, year: 1965)?
    }}
    _ = transaction db as tx {{
        tx.insert[Book](title: "Emma", author: "Austen", note: none)?
        fail Refused
    }} catch e {{
        print("undone: {{e}}")
    }}
    n: int = db.one(sql {{ SELECT count(*) FROM books }})?
    year = transaction read db as tx {{
        tx.require[Book](1)?.year
    }}
    print("{{n}} {{year}}")
}}

fn main() {{
    go() catch e {{
        print("error {{e}}")
    }}
}}
"#);
    let dir = project("transactions", &app);
    let out = fastc(&dir, &["run", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert_eq!(t, "undone: Refused\n1 1965\n");
}

#[test]
fn explain_sql_lists_each_key_operation() {
    let app = format!(r#"import std.sqlite.{{Db, open}}
import std.sql.{{SqlError}}

{BOOK}
fn go(db: Db) fails SqlError {{
    id = db.insert[Book](title: "Dune", author: "Herbert", note: none)?
    _ = db.get[Book](id)?
    _ = db.update[Book](id, title: "Dune, revised")?
    _ = db.delete[Book](id)?
}}

fn main() {{
}}
"#);
    let dir = project("explain", &app);
    let out = fastc(&dir, &["explain", "sql", "app.fc"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    for needle in [
        "main #1 (line 7), run as insert\n  INSERT INTO \"books\" (\"title\", \"author\", \"note\") VALUES (?1, ?2, ?3) RETURNING \"id\"",
        "run as get\n  SELECT \"id\", \"title\", \"author\", \"year\", \"note\", \"slug\" FROM \"books\" WHERE \"id\" = ?1",
        "run as update\n  UPDATE \"books\" SET \"title\" = ?1 WHERE \"id\" = ?2",
        "run as delete\n  DELETE FROM \"books\" WHERE \"id\" = ?1",
        "uses: RETURNING (SQLite 3.35.0)",
    ] {
        assert!(t.contains(needle), "missing {needle:?} in:\n{t}");
    }
}

#[test]
fn records_that_dont_fit_their_table_are_refused() {
    let app = r#"import std.sqlite.{Db, open}

type Pair(a: int, b: int) table pairs
type Loose(code: str, name: str?) table loose
type Nameless(name: str?) table nokey
type Missing(id: int, title: str) table nope
type Extra(id: int, title: str, pages: int) table books
type Wrong(id: int, title: int) table books
type Keyless(title: str) table books
type Shape = Round | Square table books

fn main() {
}
"#;
    let dir = project("declarations", app);
    let out = fastc(&dir, &["check", "app.fc"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    for needle in [
        "table `pairs`'s primary key has 2 columns, `a` and `b`, and a `table` record's key is one column",
        "table `loose`'s primary key `code` may be NULL",
        "table `nokey` has no primary key, so a record has no key to get, update or delete by",
        "the migrations of database `main` make no table `nope`",
        "field `pages` of Extra has no column in table `books`",
        "field `title` of Wrong meets column `books.title`, but",
        "Keyless has no field for table `books`'s key `id`",
        "only a record is a `table` row",
    ] {
        assert!(t.contains(needle), "missing {needle:?} in:\n{t}");
    }
}

#[test]
fn key_operations_refuse_what_they_cant_write() {
    let app = format!(r#"import std.sqlite.{{Db, open}}
import std.sql.{{SqlError}}

{BOOK}type Code(code: str, name: str) table codes
type Plain(id: int)

fn go(db: Db) fails SqlError {{
    _ = db.update[Book](1)?
    _ = db.update[Book](1, slug: "x")?
    _ = db.update[Book](1, id: 2)?
    _ = db.update[Book](1, title: "a", title: "b")?
    _ = db.update[Book](1, pages: 3)?
    _ = db.insert[Book](title: "Dune")?
    _ = db.insert[Book](title: "Dune", author: "Herbert", note: none, slug: "dune")?
    _ = db.insert[Code](code: "a", name: "b")?
    _ = db.insert[Book]("Dune")?
    _ = db.get[Book](1, title: "x")?
    _ = db.get[Book]("one")?
    _ = db.get[Plain](1)?
    _ = db.update[Book](1, year: "soon")?
}}

fn read(db: Db) fails SqlError {{
    transaction read db as tx {{
        tx.delete[Book](1)?
    }}
}}

fn main() {{
}}
"#);
    let dir = project("calls", &app);
    let out = fastc(&dir, &["check", "app.fc"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    for needle in [
        "`update[Book]` sets no field",
        "(sql.empty_update)",
        "`slug` is a generated column of table `books`, which the database computes",
        "`update[Book]` can't change the key `id`",
        "`update[Book]` names `title` twice",
        "Book has no field `pages`",
        "`insert[Book]` doesn't give `author` and `note`",
        "`insert[Code]` doesn't give `extra`",
        "it is NOT NULL without a DEFAULT and Code has no field for it",
        "`insert[Book]` takes its fields by name",
        "`get[Book]` takes only the key",
        "the key `id` of table `books`",
        "`.get[Plain]` takes a `table` record, and Plain isn't one",
        "field `year` of Book",
        "this statement changes the database, inside a `read` transaction block",
    ] {
        assert!(t.contains(needle), "missing {needle:?} in:\n{t}");
    }
}

#[test]
fn a_table_record_needs_a_schema() {
    let dir = std::env::temp_dir().join(format!("fastc-tables-noschema-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.fc"), format!("import std.sqlite.{{Db}}\n\n{BOOK}\nfn main() {{\n}}\n")).unwrap();
    let out = fastc(&dir, &["check", "app.fc"]);
    let t = text(&out);
    assert!(!out.status.success(), "{t}");
    assert!(t.contains("`table books` needs database `main`'s schema, and it has no migrations"), "{t}");
}

#[test]
fn symbols_name_a_records_table() {
    let dir = project("symbols", &format!("{BOOK}\nfn main() {{\n}}\n"));
    let out = fastc(&dir, &["symbols", "app.fc", "--json"]);
    let t = text(&out);
    assert!(out.status.success(), "{t}");
    assert!(t.contains("\"table\":{\"database\":\"main\",\"name\":\"books\",\"key\":\"id\"}"), "{t}");
}
