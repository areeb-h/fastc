//! `print` and `eprint` reach a file while the program still runs (B2.1):
//! stdout is line-buffered, so a server writing to a log file shows each
//! line when it is printed, not when the program exits; `eprint` writes to
//! stderr, and lines sent to one file keep the order they were printed in.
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
    let src = dir.0.join("live.fc");
    fs::write(&src, PROGRAM).unwrap();
    let exe = dir.0.join(if debug { "live-debug" } else { "live" });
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
