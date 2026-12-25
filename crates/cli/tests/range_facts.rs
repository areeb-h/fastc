//! The checks ADR 0012's range facts leave out (`FASTC_RANGE_FACTS`:
//! intervals, non-negative subtraction, `abs`, float comparisons, the
//! recurrence worker) and the range loops checked once
//! (`FASTC_RANGE_LOOPS`: plain indices and counters): behaviour is the same
//! with and without them, the checks go only where the facts hold, and
//! debug builds report a fact the sabotage value `all` makes wrong as a
//! compiler bug.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SWITCHES: [&str; 2] = ["FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], vars: &[(&str, &str)], cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env("FASTC_CACHE", cache).env("FASTC_STRICT", "1").env_remove("FASTC_OPT_PROFILE");
    for name in SWITCHES {
        cmd.env_remove(name);
    }
    cmd.envs(vars.iter().copied()).output().unwrap()
}

fn cache(name: &str) -> PathBuf {
    let dir = root().join("target").join(format!("range-facts-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn program(dir: &Path, name: &str, source: &str) -> String {
    let path = dir.join(format!("{name}.fc"));
    std::fs::write(&path, source).unwrap();
    path.to_str().unwrap().to_owned()
}

fn c_of(path: &str, vars: &[(&str, &str)], cache: &Path) -> String {
    let out = fastc(&["explain-c", path], vars, cache);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Every fact in one program that finishes.
const HOLDS: &str = "\
fn fib(n: int) -> int {
    return if n < 2 then n else fib(n - 1) + fib(n - 2)
}

fn below(n: int) -> int {
    if n >= 0 {
        return n - 5
    }
    return 0
}

fn squares() -> int {
    mut ys: [int] = []
    for i in 0..300000 {
        ys.push(i % 1000)
    }
    mut total = 0
    for i in 0..ys.count() {
        total += ys[i] * ys[i]
    }
    return total
}

fn main() {
    mut total = 0
    for i in 0..100 {
        a = i * 3 - 7
        total += a.abs() + a * a
    }
    print(total)
    print(below(0), below(9223372036854775807))
    print(fib(20))
    x = 2.5
    print(x * 2.0 < 5.5)
    xs = [5, 6, 7]
    mut sum = 0
    mut seen = 0
    for i in 0..xs.count() {
        sum = sum + xs[i] * 2
        seen += 1
    }
    print(sum, seen)
    print(squares())
}
";

#[test]
fn programs_behave_the_same_with_and_without_the_switches() {
    let cache = cache("same");
    let path = program(&cache, "holds", HOLDS);
    let want = "2766324\n-5 9223372036854775802\n6765\ntrue\n36 3\n99850050000\n";
    let off = SWITCHES.map(|s| (s, "0"));
    for vars in [&[][..], &off[..1], &off[1..], &off] {
        for mode in [&["run", path.as_str()][..], &["run", "--debug", path.as_str()]] {
            let out = fastc(mode, vars, &cache);
            assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{vars:?} {}", String::from_utf8_lossy(&out.stderr));
            assert!(out.status.success(), "{vars:?}");
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn the_switches_and_the_canonical_profile() {
    let cache = cache("switch");
    let path = program(&cache, "holds", HOLDS);
    let on = c_of(&path, &[], &cache);
    assert_eq!(on, c_of(&path, &SWITCHES.map(|s| (s, "1")), &cache));
    for form in ["FC_RANGE_MUL32(", "FC_RANGE_SUB(", "FC_RANGE_ABS32(", "FC_RANGE_FLOAT(", "FC_RANGE_PART(", "_rec_proven("] {
        assert!(on.contains(form), "{form}\n{on}");
    }
    assert!(on.contains("fc_room("), "{on}");
    let facts = c_of(&path, &[(SWITCHES[0], "0"), (SWITCHES[1], "0")], &cache);
    let canonical = c_of(&path, &[("FASTC_OPT_PROFILE", "canonical")], &cache);
    for c in [&facts, &canonical] {
        assert!(!c.contains("FC_RANGE_") && !c.contains("_rec_proven") && !c.contains("fc_room("), "{c}");
    }
    let loops = c_of(&path, &[(SWITCHES[1], "0")], &cache);
    assert!(loops.contains("FC_RANGE_") && !loops.contains("fc_room("), "{loops}");
    for name in SWITCHES {
        for (value, profile) in [("yes", "auto"), ("all", "canonical")] {
            let bad = fastc(&["explain-c", &path], &[(name, value), ("FASTC_OPT_PROFILE", profile)], &cache);
            assert_eq!(bad.status.code(), Some(2), "{name}={value}");
            assert!(String::from_utf8_lossy(&bad.stderr).contains(name));
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// Where a fact is one short of holding, the check stays: at the edge of
/// the int range, for a literal below zero, a `mut` variable, and a float
/// that may be infinite. The recurrence worker stops at the last value
/// that fits (`fib(92)`).
#[test]
fn checks_go_only_where_the_facts_hold() {
    let cache = cache("edge");
    let kept = |name: &str, body: &str, check: &str| {
        let c = c_of(&program(&cache, name, body), &[], &cache);
        assert!(c.contains(check) && !c.contains("FC_RANGE_"), "{name}: {c}");
    };
    kept("add", "fn f(n: int) -> int {\n    if n >= 0 {\n        return n + 1\n    }\n    return 0\n}\n\nfn main() {\n    print(f(1))\n}\n", "fc_add(");
    kept("below", "fn f(n: int) -> int {\n    if n >= -2 {\n        return n - 9223372036854775807\n    }\n    return 0\n}\n\nfn main() {\n    print(f(1))\n}\n", "fc_sub(");
    kept("mutable", "fn f(k: int) -> int {\n    mut n = k\n    if n >= 0 {\n        n = k\n        return n - 1\n    }\n    return 0\n}\n\nfn main() {\n    print(f(1))\n}\n", "fc_sub(");
    kept("abs", "fn f(n: int) -> int {\n    return n.abs()\n}\n\nfn main() {\n    print(f(1))\n}\n", "fc_iabs(");
    kept("float", "fn main() {\n    x = 1e300\n    y = x * 1e300\n    print(y - y < 1.0)\n}\n", "fc_flt(");
    let fib = c_of(&program(&cache, "fib", "fn fib(n: int) -> int {\n    return if n < 2 then n else fib(n - 1) + fib(n - 2)\n}\n\nfn main() {\n    print(fib(9))\n}\n"), &[], &cache);
    assert!(fib.contains(">= 0 && ") && fib.contains(" <= 92) return "), "{fib}");
    let _ = std::fs::remove_dir_all(cache);
}

/// Sabotage: `all` leaves every check out with no proof. The proven build
/// panics with the language's message; the debug build with the wrong
/// fact reports a compiler bug at the same line, with no sanitizer report.
/// (The recurrence worker has no such program: reaching its bound takes
/// more calls than can run, so its bound is checked in the C above.)
#[test]
fn debug_builds_catch_a_wrong_fact() {
    let cache = cache("sabotage");
    let max = "9223372036854775807";
    let int = "overflow fact violated (compiler bug)";
    let cases: [(&str, &str, String, usize, &str, &str); 8] = [
        ("add", SWITCHES[0], format!("fn f(n: int) -> int {{\n    return n + 1\n}}\n\nfn main() {{\n    print(f({max}))\n}}\n"), 2, "integer overflow", int),
        ("sub", SWITCHES[0], format!("fn f(n: int) -> int {{\n    return n - 2\n}}\n\nfn main() {{\n    print(f(-{max}))\n}}\n"), 2, "integer overflow", int),
        ("mul", SWITCHES[0], format!("fn f(n: int) -> int {{\n    return n * 2\n}}\n\nfn main() {{\n    print(f({max}))\n}}\n"), 2, "integer overflow", int),
        ("abs", SWITCHES[0], format!("fn f(n: int) -> int {{\n    return n.abs()\n}}\n\nfn main() {{\n    print(f(-{max} - 1))\n}}\n"), 2, "integer overflow", int),
        ("nan", SWITCHES[0], "fn f(x: float) -> bool {\n    return x < 1.0\n}\n\nfn main() {\n    z = 0.0\n    print(f(z / z))\n}\n".into(), 2, "NaN", "float fact violated (compiler bug)"),
        ("index", SWITCHES[1], "fn main() {\n    xs = [1, 2, 3]\n    mut s = 0\n    for i in 0..4 {\n        s += xs[i]\n    }\n    print(s)\n}\n".into(), 5, "index 3 out of bounds", "bounds fact violated (compiler bug)"),
        ("counter", SWITCHES[1], format!("fn f(k: int) -> int {{\n    mut n = k\n    for _ in 0..3 {{\n        n += 1\n    }}\n    return n\n}}\n\nfn main() {{\n    print(f({max}))\n}}\n"), 4, "integer overflow", int),
        ("block", SWITCHES[1], "import std.memory\n\nfn main() {\n    mut b = memory.alloc(int, 3)\n    b[0] = 1\n    mut s = 0\n    for i in 0..4 {\n        s += b[i]\n    }\n    print(s)\n    memory.free(b)\n}\n".into(), 8, "out of bounds", "bounds fact violated (compiler bug)"),
    ];
    for (name, switch, source, line, promised, wrong) in &cases {
        let path = program(&cache, name, source);
        for (vars, message) in [(&[][..], promised), (&[(*switch, "all")][..], wrong)] {
            let out = fastc(&["run", "--debug", &path], vars, &cache);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "{name} {vars:?}: {stderr}");
            assert!(stderr.contains(&format!(":{line}: ")) && stderr.contains(message), "{name} {vars:?}: {stderr}");
            assert!(!stderr.contains("Sanitizer"), "{name} {vars:?}: {stderr}");
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}
