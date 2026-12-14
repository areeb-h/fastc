//! ADR 0067's ownership facts and `fastc explain resources`, against the fixtures
//! in `tests/ownership/`. Expectations are written by hand:
//!   NAME.facts      the exact output of `fastc explain resources NAME.fc --facts`
//!   NAME.resources  lines that must appear in the report, in order, each
//!                   as part of one line
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(root()).env_remove("FASTC_STRICT")
        .args(args).output().unwrap()
}

fn stdout(args: &[&str]) -> String {
    let out = fastc(args);
    assert!(out.status.success(), "fastc {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Every fixture, by its path from the repository root.
fn fixtures() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root().join("tests/ownership")).unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".fc")).map(|n| format!("tests/ownership/{n}")).collect();
    names.sort();
    assert!(names.len() >= 9, "fixtures missing: {names:?}");
    names
}

fn expectation(fixture: &str, ext: &str) -> Option<String> {
    std::fs::read_to_string(root().join(fixture.replace(".fc", ext))).ok()
}

#[test]
fn facts_match_the_hand_written_expectations() {
    let mut failures = Vec::new();
    for f in fixtures() {
        let want = expectation(&f, ".facts").unwrap_or_else(|| panic!("{f} has no .facts"));
        let got = stdout(&["explain", "resources", &f, "--facts"]);
        if got != want {
            failures.push(format!("{f}\n--- want\n{want}--- got\n{got}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn reports_name_each_operation_and_its_reason() {
    let mut checked = 0;
    for f in fixtures() {
        let Some(want) = expectation(&f, ".resources") else { continue };
        let got = stdout(&["explain", "resources", &f]);
        let mut lines = got.lines();
        for w in want.lines().filter(|w| !w.is_empty()) {
            assert!(lines.any(|l| l.contains(w)), "{f}: `{w}` missing or out of order in\n{got}");
        }
        checked += 1;
    }
    assert!(checked >= 2);
}

/// Each fixture is a valid program that runs: the facts describe real code.
#[test]
fn fixtures_build_and_run() {
    let cache = std::env::temp_dir().join(format!("fastc-ownership-{}", std::process::id()));
    for f in fixtures() {
        let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(root()).env_remove("FASTC_STRICT")
            .env("FASTC_CACHE", &cache).args(["run", &f]).output().unwrap();
        assert!(out.status.success(), "{f}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn reports_are_deterministic() {
    for f in fixtures() {
        for flag in [None, Some("--json"), Some("--facts")] {
            let args: Vec<&str> = ["explain", "resources", f.as_str()].into_iter().chain(flag).collect();
            assert_eq!(stdout(&args), stdout(&args), "{f} {flag:?}");
        }
    }
}

#[test]
fn the_json_report_is_versioned_and_marks_what_later_slices_remove() {
    let json = stdout(&["explain", "resources", "tests/ownership/explain.fc", "--json"]);
    assert!(json.starts_with("{\"schema\":\"fastc.resources.v1\",\"experimental\":true,"), "{json}");
    assert_eq!(json.lines().count(), 1);
    assert_eq!(json.matches("\"removable\":\"O2\"").count(), 0, "{json}");
    assert_eq!(json.matches("\"removable\":\"O3\"").count(), 0, "{json}");
    assert_eq!(json.matches("\"kind\":\"no snapshot\"").count(), 1, "{json}");
    assert_eq!(json.matches("\"kind\":\"move\"").count(), 1, "{json}");
    assert_eq!(json.matches("\"kind\":\"retain\"").count(), 1, "{json}");
    assert_eq!(json.matches("\"kind\":\"release\"").count(), 4, "{json}");
    assert!(json.contains("{\"name\":\"xs\",\"mode\":\"read\",\"mutated\":false,\"invalidated\":false,\"borrow\":false,\"mut\":false}"), "{json}");
}


/// Explaining changes nothing: the C is what `explain-c` prints, before and after.
#[test]
fn explaining_leaves_the_generated_c_unchanged() {
    let f = "tests/ownership/explain.fc";
    let before = stdout(&["explain-c", f]);
    stdout(&["explain", "resources", f]);
    assert_eq!(before, stdout(&["explain-c", f]));
}

#[test]
fn usage_errors() {
    for args in [&["explain"][..], &["explain", "costs", "tests/ownership/explain.fc"],
                 &["explain", "resources", "tests/ownership/explain.fc", "--yaml"]] {
        let out = fastc(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("usage: fastc explain resources"), "{args:?}");
    }
}
