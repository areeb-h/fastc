//! ADR 0067 O4: reuse in place. The reuse facts against hand-written
//! expectations; the switch deciding the generated C; the report; the
//! behaviour with the switch on and off; the sabotage showing a wrong fact
//! changes the result; and the debug check catching a loop reading an
//! array without a snapshot while it is reused.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], vars: &[(&str, &str)], cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env_remove("FASTC_OWNERSHIP_REUSE")
        .env_remove("FASTC_OWNERSHIP_BORROW").env("FASTC_STRICT", "1").env("FASTC_CACHE", cache).envs(vars.iter().copied());
    cmd.output().unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn cache(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fastc-reuse-{name}-{}", std::process::id()))
}

const FIXTURE: &str = "tests/reuse/reuse.fc";

#[test]
fn reuse_facts_match_the_hand_written_expectations() {
    let out = fastc(&["explain", "resources", FIXTURE, "--facts"], &[], &cache("facts"));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let got: String = stdout(&out).lines().filter(|l| l.starts_with("  reuse line")).map(|l| format!("{l}\n")).collect();
    assert_eq!(got, std::fs::read_to_string(root().join("tests/reuse/reuse.reuses")).unwrap());
}

#[test]
fn the_fixture_behaves_the_same_reused_and_not() {
    let c = cache("behaviour");
    let mut seen = None;
    for reuse in ["1", "0"] {
        for debug in [false, true] {
            let args = if debug { vec!["run", "--debug", FIXTURE] } else { vec!["run", FIXTURE] };
            let out = fastc(&args, &[("FASTC_OWNERSHIP_REUSE", reuse)], &c);
            assert!(out.status.success() && out.stderr.is_empty(), "reuse={reuse} debug={debug}: {}",
                String::from_utf8_lossy(&out.stderr));
            let got = stdout(&out);
            assert_eq!(seen.get_or_insert_with(|| got.clone()), &got, "reuse={reuse} debug={debug}");
        }
    }
}

#[test]
fn the_switch_decides_the_generated_c() {
    let c = cache("switch");
    let reused = |vars: &[(&str, &str)]| {
        let out = fastc(&["explain-c", FIXTURE], vars, &c);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        stdout(&out).matches("/* reuse:").count()
    };
    // Lines 7 and 8 overwrite their source; 14 and 15 are last uses.
    assert_eq!(reused(&[]), 4);
    assert_eq!(reused(&[("FASTC_OWNERSHIP_REUSE", "0")]), 0);
    assert_eq!(reused(&[("FASTC_OPT_PROFILE", "canonical")]), 0);
    // The unsound setting adds line 20, where `xs` occurs twice.
    assert_eq!(reused(&[("FASTC_OWNERSHIP_REUSE", "all")]), 5);
}

#[test]
fn the_report_names_reuses_and_rejections() {
    let c = cache("report");
    let on = stdout(&fastc(&["explain", "resources", FIXTURE], &[], &c));
    for want in [
        "line 7    reuse          `xs`         writes into `xs`'s storage when it's unshared, not a new array: the statement overwrites `xs`",
        "a new array, only when `xs` is shared or a view",
        "a new array, not reused: `xs` occurs more than once in the statement",
        "a new array, not reused: `names`'s elements need dropping",
        "reused in place: 4",
        "0 arrays by O4",
    ] {
        assert!(on.contains(want), "missing `{want}` in\n{on}");
    }
    let off = stdout(&fastc(&["explain", "resources", FIXTURE], &[("FASTC_OWNERSHIP_REUSE", "0")], &c));
    for want in [
        "a new array, not needed: the statement overwrites `xs` (O4 is switched off) [removable: O4]",
        "a new array, not needed: `ys` isn't used again (O4 is switched off) [removable: O4]",
        "reused in place: 0",
        "4 arrays by O4",
    ] {
        assert!(off.contains(want), "missing `{want}` in\n{off}");
    }
}

/// Reusing an array the lambda reads, which the facts reject, changes the
/// result: the lambda sees elements already written.
#[test]
fn an_unsound_reuse_changes_the_result() {
    let c = cache("sabotage");
    let path = root().join("target").join(format!("reuse-sabotage-{}.fc", std::process::id()));
    std::fs::write(&path, "fn main() {\n    mut xs = [1, 2, 3, 4].repeat(1)\n    xs = xs.map(v => v + xs[0])\n    print(xs)\n}\n").unwrap();
    let p = path.to_str().unwrap();
    for debug in [false, true] {
        let args = if debug { vec!["run", "--debug", p] } else { vec!["run", p] };
        let proven = fastc(&args, &[], &c);
        assert_eq!(stdout(&proven), "[2, 3, 4, 5]\n", "{}", String::from_utf8_lossy(&proven.stderr));
        let unsound = fastc(&args, &[("FASTC_OWNERSHIP_REUSE", "all")], &c);
        assert_eq!(stdout(&unsound), "[2, 4, 5, 6]\n", "{}", String::from_utf8_lossy(&unsound.stderr));
    }
    std::fs::remove_file(path).unwrap();
}

/// A loop over `xs` that writes it keeps a snapshot, so the reuse inside
/// it finds `xs` shared and copies. Dropping the snapshot without proof
/// leaves the loop reading storage the reuse writes, which debug builds
/// catch.
#[test]
fn debug_builds_catch_a_reuse_under_a_loop_without_a_snapshot() {
    let c = cache("borrow");
    let path = root().join("target").join(format!("reuse-borrow-{}.fc", std::process::id()));
    std::fs::write(&path, "fn main() {\n    mut xs = [1, 2, 3, 4]\n    for x in xs {\n        if x == 1 {\n            xs = xs.map(v => v * 2)\n        }\n    }\n    print(xs)\n}\n").unwrap();
    let p = path.to_str().unwrap();
    let kept = fastc(&["run", "--debug", p], &[], &c);
    assert_eq!(stdout(&kept), "[2, 4, 6, 8]\n", "{}", String::from_utf8_lossy(&kept.stderr));
    let unsound = fastc(&["run", "--debug", p], &[("FASTC_OWNERSHIP_BORROW", "all")], &c);
    assert_eq!(unsound.status.code(), Some(101));
    let stderr = String::from_utf8_lossy(&unsound.stderr);
    assert!(stderr.contains("ownership fact violated (compiler bug): an array a loop reads without a snapshot was reused in place"), "{stderr}");
    std::fs::remove_file(path).unwrap();
}
