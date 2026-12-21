//! Counting the values types hold in place stops at a ceiling for the
//! whole program; a program reaching it is refused, even when it is
//! reached before a later round of checking bodies (one inferring a
//! `fails` set), whose diagnostics replace the earlier rounds', and a
//! type too large after it is not taken as fitting. Release builds
//! only: in a debug build, counting to the ceiling takes long.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("fastc-slot-ceiling-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn check(dir: &Path, file: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).args(["check", file]).current_dir(dir)
        .env("FASTC_CACHE", dir.join("cache")).output().unwrap()
}

/// `n` variables of types counted exactly, each near the budget of one
/// count, then (`big`) one too large; and (`grew`) a function whose
/// inferred `fails` set grows, so bodies are checked in two rounds.
fn program(n: usize, grew: bool, big: bool, import: bool) -> String {
    let mut s = String::new();
    if import {
        s.push_str("import util\n");
    }
    let mut ks = Vec::new();
    for a in 0..11 {
        for b in 0..11 - a {
            let held: Vec<String> = (0..a).map(|j| format!("a{j}: A")).chain((0..b).map(|j| format!("b{j}: B")))
                .chain((0..10 - a - b).map(|j| format!("c{j}: C"))).collect();
            ks.push(format!("K{}({})", ks.len(), held.join(", ")));
        }
    }
    s.push_str(&format!("type K[A, B, C] = {}\n", ks.join(" | ")));
    let w = 64;
    let mut vs: Vec<String> = (0..=w).map(|i| {
        let held: Vec<String> = (0..i).map(|j| format!("a{j}: A")).chain((0..w - i).map(|j| format!("b{j}: B"))).collect();
        format!("V{i}({})", held.join(", "))
    }).collect();
    vs.extend((1..=100).map(|j| format!("E{j}(k: K[({}), int, int])", vec!["int"; j + 1].join(", "))));
    s.push_str(&format!("type M[A, B] = {}\n", vs.join(" | ")));
    let (hi, lo) = (10_000 / w, 10_000 / (2 * w) + 1);
    for p in (lo - 1..=hi).chain([200]) {
        let fields: Vec<String> = (0..p - 1).map(|j| format!("x{j}: int")).collect();
        s.push_str(&format!("type R{p}({})\n", fields.join(", ")));
    }
    let pairs: Vec<(usize, usize)> = (lo..hi - 1).flat_map(|p| (lo..hi - 1).map(move |q| (p, q)))
        .filter(|&(p, q)| w * (p + q) + 2 > 10_000).take(n).collect();
    s.push_str("type Oops(n: int)\n");
    s.push_str(if grew { "fn a() -> int fails = b()?\nfn b() -> int fails {\n    fail Oops(1)\n}\n" } else { "fn a() -> int = 1\nfn b() -> int = 2\n" });
    s.push_str("fn main() {\n");
    for (j, (p, q)) in pairs.iter().enumerate() {
        s.push_str(&format!("    x{j}: [M[R{p}, R{q}]] = []\n    print(x{j}.count())\n"));
    }
    if big {
        s.push_str("    y: [M[R200, R200]] = []\n    print(y.count())\n");
    }
    s.push_str(if grew { "    print(a() catch 0)\n" } else { "    print(a() + b())\n" });
    s.push_str("}\n");
    s
}

const STOPPED: &str = "this program's types are too large to check";

#[test]
#[cfg_attr(debug_assertions, ignore = "release builds only: counting to the ceiling takes long in a debug build")]
fn reaching_the_ceiling_before_a_later_round_refuses_the_program() {
    let d = dir("file");
    std::fs::write(d.0.join("app.fc"), program(40, true, true, false)).unwrap();
    let o = check(&d.0, "app.fc");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{err}");
    assert_eq!(err.matches(STOPPED).count(), 1, "{err}");
    // Without the later round too.
    std::fs::write(d.0.join("app.fc"), program(40, false, true, false)).unwrap();
    let o = check(&d.0, "app.fc");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && err.contains(STOPPED), "{err}");
    // One count, far from the ceiling: the type too large is refused.
    std::fs::write(d.0.join("app.fc"), program(1, true, true, false)).unwrap();
    let o = check(&d.0, "app.fc");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && err.contains("a value of this type is too large") && !err.contains(STOPPED), "{err}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "release builds only: counting to the ceiling takes long in a debug build")]
fn reaching_the_ceiling_in_a_module_program_refuses_it() {
    let d = dir("modules");
    std::fs::write(d.0.join("util.fc"), "export fn one() -> int = 1\n").unwrap();
    std::fs::write(d.0.join("main.fc"), program(40, true, true, true)).unwrap();
    let o = check(&d.0, "main.fc");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success(), "{err}");
    assert_eq!(err.matches(STOPPED).count(), 1, "{err}");
}
