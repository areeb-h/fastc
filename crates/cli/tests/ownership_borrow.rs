//! ADR 0067 O2: loops that read their array without a snapshot. The
//! behaviour is the same with the switch on and off, in debug builds
//! (sanitizers, leak tracker) and release builds; debug builds catch a
//! wrong fact at the operation that would invalidate the array.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], borrow: Option<&str>, cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env("FASTC_STRICT", "1").env("FASTC_CACHE", cache);
    match borrow {
        Some(mode) => cmd.env("FASTC_OWNERSHIP_BORROW", mode),
        None => cmd.env_remove("FASTC_OWNERSHIP_BORROW"),
    };
    cmd.output().unwrap()
}

fn cache(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fastc-borrow-{name}-{}", std::process::id()))
}

#[test]
fn programs_behave_the_same_with_and_without_snapshots() {
    let cache = cache("same");
    let want = std::fs::read(root().join("tests/golden/borrow_loops.out")).unwrap();
    for program in ["tests/golden/borrow_loops.fc", "tests/ownership/borrow.fc"] {
        let mut outputs = Vec::new();
        for mode in [None, Some("1"), Some("0")] {
            for debug in [true, false] {
                let args: Vec<&str> = ["run"].into_iter().chain(debug.then_some("--debug")).chain([program]).collect();
                let out = fastc(&args, mode, &cache);
                assert!(out.status.success(), "{program} {mode:?} debug={debug}: {}", String::from_utf8_lossy(&out.stderr));
                assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
                outputs.push(out.stdout);
            }
        }
        assert!(outputs.windows(2).all(|w| w[0] == w[1]), "{program}");
        if program.contains("golden") {
            assert_eq!(outputs[0], want);
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn the_switch_changes_only_the_loops_the_facts_prove() {
    let cache = cache("switch");
    let c = |mode| String::from_utf8(fastc(&["explain-c", "tests/ownership/borrow.fc"], mode, &cache).stdout).unwrap();
    let (on, off) = (c(None), c(Some("0")));
    assert_eq!(on, c(Some("1")));
    // sum, field_sum and both loops of nested.
    assert_eq!(on.matches("/* borrowed: nothing in the loop writes").count(), 4, "{on}");
    assert_eq!(on.matches("/* snapshot: the loop sees the array as it was */").count(), 6, "{on}");
    assert_eq!(off.matches("/* borrowed:").count(), 0, "{off}");
    assert_eq!(off.matches("/* snapshot: the loop sees the array as it was */").count(), 10, "{off}");
    assert_eq!(on.matches("fc_borrow_begin(").count(), on.matches("/* borrowed:").count());
    // The canonical profile moves nothing either.
    let off = String::from_utf8(Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(root())
        .args(["explain-c", "tests/ownership/borrow.fc"]).env_remove("FASTC_OPT_PROFILE")
        .env("FASTC_OWNERSHIP_BORROW", "0").env("FASTC_OWNERSHIP_MOVE", "0").output().unwrap().stdout).unwrap();
    let canonical = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(root())
        .args(["explain-c", "tests/ownership/borrow.fc"]).env("FASTC_OPT_PROFILE", "canonical")
        .env_remove("FASTC_OWNERSHIP_BORROW").output().unwrap();
    assert_eq!(String::from_utf8(canonical.stdout).unwrap(), off);
    let bad = fastc(&["explain-c", "tests/ownership/borrow.fc"], Some("yes"), &cache);
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("FASTC_OWNERSHIP_BORROW"));
}

/// With the switch off, `explain resources` marks the snapshots O2 would
/// remove; with it on, it reports each loop without one.
#[test]
fn explain_shows_both_settings() {
    let cache = cache("explain");
    let report = |mode| String::from_utf8(fastc(&["explain", "resources", "tests/ownership/explain.fc"], mode, &cache).stdout).unwrap();
    let on = report(None);
    assert!(on.contains("no snapshot    `xs`         the loop reads the array without a snapshot: nothing in the loop writes `xs`"), "{on}");
    assert!(on.contains("removable: 0 snapshots by O2"), "{on}");
    let off = report(Some("0"));
    assert!(off.contains("retain         `xs`         loop snapshot, not needed: nothing in the loop writes `xs` (O2 is switched off) [removable: O2]"), "{off}");
    assert!(off.contains("removable: 1 snapshots by O2"), "{off}");
}

/// Sabotage: `all` drops snapshots the facts don't prove. A debug build
/// stops at the operation that would invalidate the array, before any
/// read of freed or moved storage; the sanitizers report nothing first.
#[test]
fn debug_builds_catch_a_wrong_fact_where_it_does_harm() {
    let cache = cache("sabotage");
    let dir = cache.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("grow", "mut xs = [1, 2, 3].repeat(2)\n    for x in xs {\n        xs.push(x)\n    }\n    print(xs.count())", "changed in place"),
        ("replace", "mut xs = [1, 2, 3].repeat(2)\n    for x in xs {\n        xs = [x]\n    }\n    print(xs.count())", "freed"),
        ("record", "mut b = Bag(items: [1, 2].repeat(2))\n    for x in b.items {\n        b = Bag(items: [x])\n    }\n    print(b.items.count())", "freed"),
    ];
    for (name, body, what) in cases {
        let path = dir.join(format!("{name}.fc"));
        std::fs::write(&path, format!("type Bag(items: [int])\n\nfn main() {{\n    {body}\n}}\n")).unwrap();
        let path = path.to_str().unwrap();
        let proven = fastc(&["run", "--debug", path], None, &cache);
        assert!(proven.status.success(), "{name}: {}", String::from_utf8_lossy(&proven.stderr));
        let out = fastc(&["run", "--debug", path], Some("all"), &cache);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{name}");
        assert!(stderr.contains(&format!("ownership fact violated (compiler bug): an array a loop reads without a snapshot was {what}")), "{name}: {stderr}");
        assert!(!stderr.contains("AddressSanitizer"), "{name}: {stderr}");
    }
    let _ = std::fs::remove_dir_all(cache);
}
