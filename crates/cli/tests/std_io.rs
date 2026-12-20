//! std.io's errors by name: a limit outside 0 to 1 MiB, more input than
//! the limit, and input that isn't UTF-8.
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

const PROGRAM: &str = r#"import std.io.{read_stdin_text, InputError}

fn why(e: InputError) -> str = match e {
    InputInvalidLimit => "limit"
    InputTooLarge => "too large"
    InputInvalidUtf8 => "not utf-8"
}

fn main() {
    bad = read_stdin_text(-1) catch e => why(e)
    text = read_stdin_text(4) catch e => why(e)
    print("{bad}|{text}")
}
"#;

#[test]
fn each_error_has_its_name() {
    let dir = std::env::temp_dir().join(format!("fastc-std-io-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    fs::write(&src, PROGRAM).unwrap();
    let exe = dir.join("app");
    let out = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("build").arg(&src).arg("-o").arg(&exe).env("FASTC_CACHE", dir.join("cache"))
        .output().unwrap();
    assert!(out.status.success(), "{out:?}");
    for (input, want) in [(&b"abc"[..], "limit|abc\n"), (b"hello", "limit|too large\n"), (b"\xff", "limit|not utf-8\n")] {
        let mut child = Command::new(&exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), want);
    }
    let _ = fs::remove_dir_all(&dir);
}
