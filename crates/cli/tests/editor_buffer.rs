use std::io::Write;
use std::process::{Command, Stdio};

fn check(source: &[u8]) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("fastc-editor-test-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("editor-test.fc"), "").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .current_dir(&dir).args(["check-buffer", "editor-test.fc"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn editor_buffer_protocol() {
    let (code, json) = check(b"fn main() { print(42) }");
    assert_eq!(code, 0, "{json}");
    assert_eq!(json.trim(), r#"{"schema_version":1,"status":"ok","diagnostics":[]}"#);
    let (code, json) = check(b"fn main() { print(unknown) }");
    assert_eq!(code, 1, "{json}");
    assert!(json.contains(r#""status":"source_error""#));
    assert!(json.contains("editor-test.fc"));
    let (code, json) = check(&[255]);
    assert_eq!(code, 3);
    assert!(json.contains(r#""status":"io_error""#));
}

#[test]
fn editor_buffer_requires_entry_path() {
    let out = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("check-buffer").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stdout).unwrap().contains("invocation_error"));
}

#[test]
fn reusable_modules_do_not_require_main() {
    for source in [
        "export fn show(total: int) { print(total) }",
        "fn show(total: int) { print(total) }",
        "type Item(value: int)",
        "",
    ] {
        let (code, json) = check(source.as_bytes());
        assert_eq!(code, 0, "{source}: {json}");
    }
    let (code, json) = check(b"export fn show(total: int) { print(unknown) }");
    assert_eq!(code, 1, "{json}");
    assert!(json.contains("unknown"));
}
