//! ADR 0083 DB1: a `sql { … }` block run straight away makes no `Sql`
//! value of its own. The runtime's allocations per query are the bound
//! values' array and the statement handle, two in all, against six for
//! v0.2.4's `query(db, text, [Value…])`. SQLite's own allocations are not
//! counted here. Running with no allocation at all is DB7's work.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fastc-sql-blocks-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fastc(args: &[&str], vars: &[(&str, &str)], dir: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE")
        .env("FASTC_STRICT", "1").env("FASTC_CACHE", dir.join("cache")).envs(vars.iter().copied());
    cmd.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The counter named `key` in a `fastc_resources` line.
fn counter(stderr: &str, key: &str) -> u64 {
    let line = stderr.lines().rev().find_map(|l| l.strip_prefix("fastc_resources "))
        .unwrap_or_else(|| panic!("no fastc_resources line in {stderr:?}"));
    let at = line.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("no {key} in {line}")) + key.len() + 3;
    line[at..].split([',', '}']).next().unwrap().parse().unwrap()
}

const PROGRAM: &str = r#"import std.sqlite.{open, exec, one, run}

fn main() {
    db = open(":memory:") catch e => panic("{e}")
    exec(db, "CREATE TABLE t (n INTEGER PRIMARY KEY, s TEXT NOT NULL)") catch e => panic("{e}")
    run(db, sql { INSERT INTO t (n, s) VALUES (1, 'a') }) catch e => panic("{e}")
    mut total = 0
    for i in 0..QUERIES {
        v: int = one(db, sql { SELECT n FROM t WHERE n = $(i % 1 + 1) }) catch e => panic("{e}")
        total += v
    }
    print(total)
}
"#;

fn allocations(d: &Path, queries: u64) -> u64 {
    metered(d, &PROGRAM.replace("QUERIES", &queries.to_string()), &format!("q{queries}"), &format!("{queries}\n"))
}

/// The runtime's allocations for `program`, built with the resource
/// counters on, checked to print `expect` and to free all it allocates.
fn metered(d: &Path, program: &str, name: &str, expect: &str) -> u64 {
    let cc = d.join("metered-cc");
    std::fs::write(&cc, "#!/bin/sh\nexec cc -DFC_RESOURCE_METRICS \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
    let src = d.join(format!("{name}.fc"));
    std::fs::write(&src, program).unwrap();
    let bin = d.join(name);
    let built = fastc(&["build", src.to_str().unwrap(), "-o", bin.to_str().unwrap()], &[("CC", cc.to_str().unwrap())], d);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let out = Command::new(&bin).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), expect);
    let err = text(&out.stderr);
    assert_eq!(counter(&err, "allocations"), counter(&err, "frees"), "{err}");
    counter(&err, "allocations")
}

/// ADR 0083 DB2: a `rows` loop decodes each row straight into the record,
/// with no `Value` per row, so a record of ints costs the same
/// allocations however many rows the loop reads.
const ROWS: &str = r#"import std.sqlite.{Db, open, exec, run, rows}
import std.sql.{SqlError}

type Pair(a: int, b: int)

fn sum(db: Db) -> int fails SqlError {
    mut total = 0
    for p in db.rows[Pair](sql { SELECT n AS a, n * 2 AS b FROM t })? {
        total += p.a + p.b
    }
    total
}

fn main() {
    db = open(":memory:") catch e => panic("{e}")
    exec(db, "CREATE TABLE t (n INTEGER PRIMARY KEY)") catch e => panic("{e}")
    run(db, sql { WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < COUNT) INSERT INTO t (n) SELECT x FROM c }) catch e => panic("{e}")
    print(sum(db) catch e => panic("{e}"))
}
"#;

#[test]
fn a_rows_loop_allocates_nothing_per_row() {
    let d = dir("rows");
    let run = |n: u64| metered(&d, &ROWS.replace("COUNT", &n.to_string()), &format!("r{n}"), &format!("{}\n", 3 * n * (n + 1) / 2));
    let (few, many) = (run(10), run(5000));
    assert_eq!(few, many, "{few} allocations for 10 rows, {many} for 5000");
}

#[test]
fn a_direct_block_allocates_twice_per_query() {
    let d = dir("allocations");
    let (few, many) = (allocations(&d, 10), allocations(&d, 1010));
    assert_eq!(many - few, 2 * 1000, "{few} allocations for 10 queries, {many} for 1010");
}

#[test]
fn what_every_engine_shares_is_std_sqls() {
    // ADR 0083 Revision 4: `Sql`, `SqlError` and the rest moved to std.sql.
    let d = dir("moved");
    let app = d.join("moved.fc");
    std::fs::write(&app, "import std.sqlite.{Db, SqlError}\n\nfn main() {}\n").unwrap();
    let out = fastc(&["check", app.to_str().unwrap()], &[], &d);
    let e = text(&out.stderr);
    assert!(!out.status.success());
    assert!(e.contains("std.sqlite has no `SqlError`: it is std.sql's, shared by every database engine"), "{e}");
    assert!(e.contains("import it from std.sql: `import std.sql.{SqlError}`"), "{e}");
    // An engine's own code is text, in `Engine`.
    std::fs::write(&app, r#"import std.sqlite.{open, run}
import std.sql.{SqlError}

fn main() {
    db = open(":memory:") catch _ {
        return
    }
    _n = db.run(sql { SELECT nope }) catch e => match e {
        Engine(code, message) => {
            print(code, message)
            0
        }
        _ => 0
    }
}
"#).unwrap();
    let out = fastc(&["run", app.to_str().unwrap()], &[], &d);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "1 no such column: nope\n");
}
