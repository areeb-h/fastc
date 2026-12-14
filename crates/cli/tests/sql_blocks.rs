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
    let cc = d.join("metered-cc");
    std::fs::write(&cc, "#!/bin/sh\nexec cc -DFC_RESOURCE_METRICS \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
    let src = d.join(format!("q{queries}.fc"));
    std::fs::write(&src, PROGRAM.replace("QUERIES", &queries.to_string())).unwrap();
    let bin = d.join(format!("q{queries}"));
    let built = fastc(&["build", src.to_str().unwrap(), "-o", bin.to_str().unwrap()], &[("CC", cc.to_str().unwrap())], d);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let out = Command::new(&bin).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), format!("{queries}\n"));
    let err = text(&out.stderr);
    assert_eq!(counter(&err, "allocations"), counter(&err, "frees"), "{err}");
    counter(&err, "allocations")
}

#[test]
fn a_direct_block_allocates_twice_per_query() {
    let d = dir("allocations");
    let (few, many) = (allocations(&d, 10), allocations(&d, 1010));
    assert_eq!(many - few, 2 * 1000, "{few} allocations for 10 queries, {many} for 1010");
}
