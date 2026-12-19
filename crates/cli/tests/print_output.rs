//! `print` and `eprint` reach a file or pipe while the program still runs
//! (B2.1, ADR 0081 as amended): stdout's lines are written before the
//! program waits (here on stdin), and within 10 ms of computing when it
//! doesn't; `eprint` writes to stderr, and lines sent to one file keep the
//! order they were printed in. Lines from several programs sharing a pipe
//! are never torn.
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::fs;

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

const PROGRAM: &str = r#"import std.io

fn main() fails io.InputError {
    print("ready", 1)
    eprint("warning:", 2.5, true)
    print([1, 2])
    eprint(7)
    rest = io.read_stdin_text(1024)?
    print("got {rest.count()}")
}
"#;

/// Builds the program, release or debug.
fn build(dir: &Dir, debug: bool) -> std::path::PathBuf {
    build_source(dir, PROGRAM, if debug { "live-debug" } else { "live" }, debug)
}

fn build_source(dir: &Dir, source: &str, name: &str, debug: bool) -> std::path::PathBuf {
    let src = dir.0.join(format!("{name}.fc"));
    fs::write(&src, source).unwrap();
    let exe = dir.0.join(name);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.arg("build").arg(&src).arg("-o").arg(&exe).env("FASTC_CACHE", dir.0.join("cache"));
    if debug { cmd.arg("--debug"); }
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    exe
}

/// Runs `exe` with stdout and stderr to files and stdin held open, waits
/// for the lines printed before it blocks, then lets it finish.
fn lines_before_exit(dir: &Dir, exe: &std::path::Path, stdout: &str, stderr: &str) -> (String, String) {
    let (out_path, err_path) = (dir.0.join(stdout), dir.0.join(stderr));
    let out_file = fs::File::create(&out_path).unwrap();
    let err_file = if stdout == stderr { out_file.try_clone().unwrap() } else { fs::File::create(&err_path).unwrap() };
    let mut child = Command::new(exe).stdin(Stdio::piped()).stdout(out_file).stderr(err_file).spawn().unwrap();
    let want = if stdout == stderr { "7\n" } else { "[1, 2]\n" };
    let deadline = Instant::now() + Duration::from_secs(20);
    let seen = loop {
        let text = fs::read_to_string(&out_path).unwrap();
        if text.ends_with(want) { break text; }
        assert!(child.try_wait().unwrap().is_none(), "exited before reading stdin");
        assert!(Instant::now() < deadline, "after 20 s the file holds only {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    // Still blocked on stdin: what was read came from a running program.
    assert!(child.try_wait().unwrap().is_none());
    child.stdin.take().unwrap().write_all(b"hi\n").unwrap();
    assert!(child.wait().unwrap().success());
    (seen, fs::read_to_string(&err_path).unwrap())
}

#[test]
fn printed_lines_reach_a_file_while_the_program_runs() {
    let dir = Dir(std::env::temp_dir().join(format!("fastc-print-output-{}", std::process::id())));
    fs::create_dir_all(&dir.0).unwrap();
    for debug in [false, true] {
        let exe = build(&dir, debug);
        let (out, err) = lines_before_exit(&dir, &exe, "out.txt", "err.txt");
        assert_eq!(out, "ready 1\n[1, 2]\n", "debug={debug}");
        assert_eq!(fs::read_to_string(dir.0.join("out.txt")).unwrap(), "ready 1\n[1, 2]\ngot 3\n");
        assert_eq!(err, "warning: 2.5 true\n7\n", "debug={debug}");
        // One file for both: the order they were printed in.
        let (both, _) = lines_before_exit(&dir, &exe, "both.txt", "both.txt");
        assert_eq!(both, "ready 1\nwarning: 2.5 true\n[1, 2]\n7\n", "debug={debug}");
    }
}

fn temp_dir(tag: &str) -> Dir {
    let dir = Dir(std::env::temp_dir().join(format!("fastc-print-{tag}-{}", std::process::id())));
    fs::create_dir_all(&dir.0).unwrap();
    dir
}

/// Lines printed together, then a long computation with no print and no
/// call into C: they reach a pipe while it computes, not at exit.
#[test]
fn a_burst_before_a_long_computation_reaches_a_pipe() {
    let dir = temp_dir("burst");
    let source = r#"fn spin(n: int) -> int {
    mut x = 0
    for i in 0..n {
        x = (x * 31 + i) % 1000003
    }
    x
}

fn main() {
    print("one")
    print("two")
    print("three")
    print(spin(100000000000))
}
"#;
    for debug in [false, true] {
        let exe = build_source(&dir, source, if debug { "burst-debug" } else { "burst" }, debug);
        let mut child = Command::new(&exe).stdout(Stdio::piped()).spawn().unwrap();
        let mut out = child.stdout.take().unwrap();
        let mut got = Vec::new();
        let start = Instant::now();
        while got.len() < 14 {
            let mut chunk = [0u8; 64];
            let n = std::io::Read::read(&mut out, &mut chunk).unwrap();
            assert!(n > 0, "the program ended first");
            got.extend_from_slice(&chunk[..n]);
        }
        assert!(child.try_wait().unwrap().is_none(), "the lines came at exit");
        assert_eq!(got, b"one\ntwo\nthree\n", "debug={debug}");
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

/// Many lines through a pipe, stdout and stderr together: every line is
/// there, whole, in the order printed.
#[test]
fn bulk_lines_keep_their_order_with_stderr() {
    let dir = temp_dir("bulk");
    let source = r#"fn main() {
    for i in 0..200000 {
        print("row {i} of the output")
        if i % 25000 == 0 {
            eprint("progress {i}")
        }
    }
}
"#;
    let exe = build_source(&dir, source, "bulk", false);
    let mut want = String::new();
    for i in 0..200000 {
        want.push_str(&format!("row {i} of the output\n"));
        if i % 25000 == 0 { want.push_str(&format!("progress {i}\n")); }
    }
    let both = dir.0.join("both.txt");
    let file = fs::File::create(&both).unwrap();
    let status = Command::new(&exe).stdout(file.try_clone().unwrap()).stderr(file).status().unwrap();
    assert!(status.success());
    assert!(fs::read_to_string(&both).unwrap() == want, "a file holds the lines out of order");
    let out = Command::new("sh").arg("-c").arg(format!("'{}' 2>&1 | cat", exe.display())).output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout).unwrap() == want, "a pipe holds the lines out of order");
}

/// Four programs writing to one pipe: no line is cut by another's.
#[test]
fn programs_sharing_a_pipe_never_tear_a_line() {
    let dir = temp_dir("shared");
    let source = r#"fn main() {
    for i in 0..100000 {
        print("writer line {i} with a tail of text that makes it longer")
    }
}
"#;
    let exe = build_source(&dir, source, "shared", false);
    let e = exe.display();
    let out = Command::new("sh").arg("-c").arg(format!("('{e}' & '{e}' & '{e}' & '{e}' & wait) | cat")).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let mut count = 0;
    for line in text.lines() {
        let n = line.strip_prefix("writer line ").and_then(|r| r.strip_suffix(" with a tail of text that makes it longer"));
        assert!(n.is_some_and(|n| n.parse::<u32>().is_ok()), "torn line: {line:?}");
        count += 1;
    }
    assert_eq!(count, 400000);
}

/// `eprint()` and `print()` with no arguments each write an empty line
/// (ADR 0081: they take what `print` takes, any number of values).
#[test]
fn no_arguments_write_an_empty_line() {
    let dir = temp_dir("empty-lines");
    let source = "fn main() {\n    eprint(\"a\")\n    eprint()\n    eprint(\"b\")\n    print()\n}\n";
    for debug in [false, true] {
        let exe = build_source(&dir, source, if debug { "empty-debug" } else { "empty" }, debug);
        let out = Command::new(&exe).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8(out.stderr).unwrap(), "a\n\nb\n", "debug={debug}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "\n", "debug={debug}");
    }
}
