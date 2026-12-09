//! Process-level checks for the agent-facing diagnostic contract.
use std::{fs, path::PathBuf, process::{Command, Output}};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = std::env::temp_dir();
        for i in 0..1000 {
            let path = base.join(format!("fastc-check-contract-{}-{i}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture creation: {e}"),
            }
        }
        panic!("fixture directory budget exhausted");
    }
    fn check(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_fastc"))
            .current_dir(&self.0).arg("check").args(args).output().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[test]
fn versioned_check_contract() {
    let f = Fixture::new();
    fs::write(f.0.join("ok.fc"), "fn main() {}\n").unwrap();
    fs::write(f.0.join("bad.fc"), "fn main() { print(unknown_name) }\n").unwrap();
    let ok = f.check(&["ok.fc", "--json-v1"]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(ok.stdout, b"{\"schema_version\":1,\"status\":\"ok\",\"diagnostics\":[]}\n");
    assert!(ok.stderr.is_empty());

    let legacy = f.check(&["bad.fc", "--json"]);
    let versioned = f.check(&["bad.fc", "--json-v1"]);
    assert_eq!(legacy.status.code(), Some(1));
    assert_eq!(versioned.status.code(), Some(1));
    assert!(legacy.stderr.is_empty() && versioned.stderr.is_empty());
    let payload = String::from_utf8(legacy.stdout).unwrap();
    assert!(payload.contains("unknown_name"));
    let expected = format!("{{\"schema_version\":1,\"status\":\"source_error\",\"diagnostics\":{}}}\n", payload.trim_end());
    assert_eq!(versioned.stdout, expected.as_bytes());

    for args in [&["--json-v1"][..], &["ok.fc", "--json-v1", "--unknown"][..],
        &["ok.fc", "bad.fc", "--json-v1"][..]] {
        let out = f.check(args);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout, b"{\"schema_version\":1,\"status\":\"invocation_error\",\"diagnostics\":[],\"error_code\":\"FC_INVALID_CHECK_ARGUMENTS\"}\n");
        assert!(!out.stderr.is_empty());
    }
    let missing = f.check(&["missing.fc", "--json-v1"]);
    assert_eq!(missing.status.code(), Some(3));
    assert_eq!(missing.stdout, b"{\"schema_version\":1,\"status\":\"io_error\",\"diagnostics\":[],\"error_code\":\"FC_SOURCE_READ_FAILED\"}\n");
    assert!(!missing.stderr.is_empty());
    let legacy_missing = f.check(&["missing.fc", "--json"]);
    assert_eq!(legacy_missing.status.code(), Some(1));
    assert!(legacy_missing.stdout.is_empty());
}
