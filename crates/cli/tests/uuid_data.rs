//! ADR 0100 U4: std.uuid's `Uuid` in SQLite: bound as its 16 bytes, read
//! from a 16-byte BLOB or a TEXT column of canonical text, checked against
//! the migrations' schema, and as a `table` record's key, with v7 keys in
//! time order. PostgreSQL's `uuid` is in tests/postgres.rs.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").current_dir(dir).args(args).output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

const MANIFEST: &str = "[package]\nname = \"orders\"\n\n[database.main]\nmigrations = \"migrations/main\"\n";

const SCHEMA: &str = "CREATE TABLE orders (id BLOB PRIMARY KEY NOT NULL, item TEXT NOT NULL, legacy TEXT, n INTEGER) STRICT;
CREATE TABLE loose (id UUID PRIMARY KEY NOT NULL, item TEXT NOT NULL);
CREATE TABLE texts (id TEXT PRIMARY KEY NOT NULL, item TEXT NOT NULL) STRICT;
CREATE TABLE numbers (id INTEGER PRIMARY KEY, other INTEGER NOT NULL);
";

/// A project of the orders schema and `app`, in a folder named `name`.
fn project(name: &str, app: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-uuid-data-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("migrations/main")).unwrap();
    std::fs::write(dir.join("fastc.toml"), MANIFEST).unwrap();
    std::fs::write(dir.join("migrations/main/0001_orders.sql"), SCHEMA).unwrap();
    std::fs::write(dir.join("app.fc"), app).unwrap();
    dir
}

fn ran(name: &str, app: &str) -> String {
    let dir = project(name, app);
    let out = fastc(&dir, &["run", "app.fc"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8(out.stdout).unwrap()
}

fn refused(name: &str, app: &str) -> String {
    let dir = project(name, app);
    let out = fastc(&dir, &["check", "app.fc"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!out.status.success(), "{name} was accepted");
    text(&out)
}

#[test]
fn v7_keys_round_trip_and_keep_their_order() {
    let out = ran("keys", r#"import std.sqlite.{Db, open}
import std.sql.{SqlError}
import std.uuid.{Uuid, v7, time_v7}

type Order(id: Uuid, item: str, legacy: str?, n: int?) table orders

type Loose(id: Uuid, item: str) table loose

type Pair(id: Uuid, item: str)

fn main() fails SqlError {
    db = open(":memory:")?
    db.migrate()?
    mut ids: [Uuid] = []
    # Made out of order in time, so the BLOB order is what sorts them.
    for ms in [5000, 1000, 3000, 2000, 4000] {
        u = time_v7(ms) catch v7()
        ids.push(db.insert[Order](id: u, item: "at {ms}", legacy: none, n: none)?)
    }
    first = db.require[Order](ids[0])?
    print(first.item, first.id == ids[0], db.get[Order](v7())?)
    sorted = db.all[Pair](sql { SELECT id, item FROM orders ORDER BY id })?
    print(sorted.map(it.item))
    print(sorted.map(it.id) == ids.sort_by(it))
    later = db.one[int](sql { SELECT count(*) FROM orders WHERE id > $(ids[2]) })?
    print(later)
    print(db.update[Order](ids[1], item: "moved")?, db.require[Order](ids[1])?.item)
    print(db.delete[Order](ids[4])?, db.get[Order](ids[4])?)
    # A column declared UUID has NUMERIC affinity, which keeps a BLOB.
    k = db.insert[Loose](id: ids[0], item: "loose")?
    print(db.require[Loose](k)?.item, k == ids[0])
    # The key a `$` value is, bound in an optional too.
    some: Uuid? = ids[0]
    print(db.one[str](sql { SELECT item FROM orders WHERE id = $some })?)
}
"#);
    assert_eq!(out, "at 5000 true none\n\
        [\"at 1000\", \"at 2000\", \"at 3000\", \"at 4000\", \"at 5000\"]\n\
        true\n\
        2\n\
        true moved\n\
        true none\n\
        loose true\n\
        at 5000\n");
}

#[test]
fn text_columns_holding_canonical_text_are_read_and_others_refused_naming_the_column() {
    let out = ran("text", r#"import std.sqlite.{Db, open}
import std.sql.{SqlError}
import std.uuid.{Uuid, v7}

type Legacy(id: Uuid, legacy: Uuid?)

fn read(db: Db, legacy: str) {
    db.run(sql { UPDATE orders SET legacy = $legacy }) catch _ {
        print("update failed")
        return
    }
    rows = db.all[Legacy](sql { SELECT id, legacy FROM orders }) catch e {
        print("refused: {e}")
        return
    }
    print(rows.map(it.legacy))
}

fn main() fails SqlError {
    db = open(":memory:")?
    db.migrate()?
    db.run(sql { INSERT INTO orders (id, item) VALUES ($(v7()), 'x') })?
    read(db, "018F6E2C-1F3A-7B4C-9D2E-3F4A5B6C7D8E")
    read(db, "018f6e2c-1f3a-7b4c-9d2e-3f4a5b6c7d8")
    read(db, "{{018f6e2c-1f3a-7b4c-9d2e-3f4a5b6c7d8e}}")
    db.run(sql { UPDATE orders SET legacy = NULL })?
    print(db.one[Uuid?](sql { SELECT legacy FROM orders })?)
    short = db.one[Uuid](sql { SELECT zeroblob(15) }) catch e {
        print("refused: {e}")
        return
    }
    print(short)
}
"#);
    assert_eq!(out, "[018f6e2c-1f3a-7b4c-9d2e-3f4a5b6c7d8e]\n\
        refused: Column(name: \"legacy\", message: \"is TEXT, not a Uuid (a BLOB of 16 bytes, or its canonical text)\")\n\
        refused: Column(name: \"legacy\", message: \"is TEXT, not a Uuid (a BLOB of 16 bytes, or its canonical text)\")\n\
        none\n\
        refused: Column(name: \"zeroblob(15)\", message: \"is a BLOB of 15 bytes, not a Uuid (16 bytes, or its canonical text)\")\n");
}

#[test]
fn columns_a_uuid_can_never_be_or_be_written_to_are_refused() {
    let errors = refused("schema", r#"import std.sqlite.{Db, open}
import std.sql.{SqlError}
import std.uuid.{Uuid, v7}

type Text(id: Uuid, item: str) table texts

type Number(id: int, other: Uuid) table numbers

type Wrong(n: Uuid)

fn main() fails SqlError {
    db = open(":memory:")?
    print(db.all[Wrong](sql { SELECT n FROM orders })?)
    db.run(sql { INSERT INTO texts (id, item) VALUES ($(v7()), 'x') })?
}
"#);
    for want in [
        "field `id` of Text meets column `texts.id`, but a Uuid is written as its 16 bytes, which a TEXT column doesn't keep for comparing",
        "field `other` of Number meets column `numbers.other`, but a Uuid is written as its 16 bytes, which a INTEGER column doesn't keep",
        "column `n` can never be read into field `n` (Uuid): it holds INTEGER, which isn't read as Uuid",
        "a Uuid, bound as a 16-byte BLOB, can't go into a TEXT column of a STRICT table",
    ] {
        assert!(errors.contains(want), "missing {want:?} in\n{errors}");
    }
}

#[test]
fn explain_sql_shows_what_is_checked_on_every_row() {
    let dir = project("explain", r#"import std.sqlite.{Db, open}
import std.sql.{SqlError}
import std.uuid.{Uuid}

type Pair(id: Uuid, legacy: Uuid?)

fn main() fails SqlError {
    db = open(":memory:")?
    print(db.all[Pair](sql { SELECT id, legacy FROM orders })?)
}
"#);
    let out = fastc(&dir, &["explain", "sql", "app.fc"]);
    let _ = std::fs::remove_dir_all(&dir);
    let shown = text(&out);
    assert!(out.status.success(), "{shown}");
    assert!(shown.contains("a BLOB may be other than 16 bytes"), "{shown}");
    assert!(shown.contains("TEXT may be other than a UUID's canonical text"), "{shown}");
}
