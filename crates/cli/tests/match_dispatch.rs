//! A `match` with thousands of literal arms checks and compiles in time
//! that grows with its arms, not their square (crates/check/src/matching.rs,
//! crates/emit_c/src/keyed.rs): the arms are one dispatch on the value, and
//! arms that only yield a literal are a table of the values. Each program here builds and runs within a limit
//! far above what it takes, under GCC and Clang, and prints what the arms
//! say, first match winning.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("fastc-match-dispatch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

/// The C compilers on this machine, of GCC and Clang.
fn compilers() -> Vec<&'static str> {
    ["gcc", "clang"].into_iter().filter(|cc| {
        Command::new(cc).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }).collect()
}

/// `fastc run` of `file` with `cc`, failing past `limit`.
fn run(dir: &Path, file: &str, cc: &str, limit: Duration) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.args(["run", file]).current_dir(dir).env("CC", cc).env("FASTC_STRICT", "1")
        .env("FASTC_CACHE", dir.join(format!("cache-{cc}")))
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out = std::thread::spawn(move || { let mut b = Vec::new(); std::io::Read::read_to_end(&mut so, &mut b).unwrap(); b });
    let err = std::thread::spawn(move || { let mut b = Vec::new(); std::io::Read::read_to_end(&mut se, &mut b).unwrap(); b });
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("`fastc run {file}` with {cc} took more than {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Output { status, stdout: out.join().unwrap(), stderr: err.join().unwrap() }
}

fn check(name: &str, src: String, expected: &str, limit: Duration) {
    let d = dir(name);
    std::fs::write(d.0.join("main.fc"), src).unwrap();
    for cc in compilers() {
        let started = Instant::now();
        let o = run(&d.0, "main.fc", cc, limit);
        assert!(o.status.success(), "{cc}: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(String::from_utf8_lossy(&o.stdout), expected, "{cc}");
        eprintln!("{name} with {cc}: {:.1}s", started.elapsed().as_secs_f64());
    }
}

const ARMS: usize = 16_000;
const LIMIT: Duration = Duration::from_secs(180);

#[test]
fn sixteen_thousand_string_arms_yielding_literals() {
    let mut src = String::from("fn code(word: str) -> int = match word {\n");
    for i in 0..ARMS {
        src += &format!("    \"word{i}\" => {i}\n");
    }
    src += "    _ => -1\n}\n\nfn main() {\n";
    src += "    print(code(\"word0\"), code(\"word9999\"), code(\"word15999\"), code(\"word16000\"), code(\"\"), code(\"word\"))\n}\n";
    check("strings", src, "0 9999 15999 -1 -1 -1\n", LIMIT);
}

/// Distinct arm bodies are code of their own, which the C compiler takes
/// longer over than the dispatch (each a few blocks, in one function).
const BODY_ARMS: usize = 4_000;

#[test]
fn four_thousand_string_arms_with_guards_and_bodies() {
    let mut src = String::from("fn code(word: str, n: int) -> int = match word {\n");
    for i in 0..BODY_ARMS {
        if i % 1000 == 7 {
            src += &format!("    \"word{i}\" if n > 100 => -{i}\n");
        }
        src += &format!("    \"word{i}\" | \"alias{i}\" => n + {i}\n");
    }
    src += "    other => other.count()\n}\n\nfn main() {\n";
    src += "    print(code(\"word7\", 1), code(\"word7\", 500), code(\"alias3999\", 1), code(\"word1007\", 101), code(\"none\", 0))\n}\n";
    check("string-bodies", src, "8 -7 4000 -1007 4\n", LIMIT);
}

#[test]
fn sixteen_thousand_integer_arms_and_ranges() {
    let mut src = String::from("fn bucket(n: int) -> int = match n {\n");
    for i in 0..ARMS as i64 {
        if i % 2 == 0 {
            src += &format!("    {} => {i}\n", i * 10);
        } else {
            src += &format!("    {}..{} => n - {i}\n", i * 10, i * 10 + 5);
        }
    }
    src += "    _ => -1\n}\n\nfn main() {\n";
    src += "    print(bucket(0), bucket(10), bucket(14), bucket(15), bucket(159980), bucket(159990), bucket(159994), bucket(-3))\n}\n";
    check("integers", src, "0 9 13 -1 15998 143991 143995 -1\n", LIMIT);
}
