//! Every golden program, with every record, sum, tuple, optional and error
//! set wiped as if it held a `Secret` (FASTC_FORCE_SECRET), prints what it
//! prints otherwise. A value wiped while something still reads it, or a
//! block still tracked at exit, shows in one of them, in a feature nobody
//! thought to combine with a secret. A wipe left out changes no output, so
//! none of this finds one: secret_zeroization.rs does, in its own cases.
//! The C compiler is `CC`'s.
//!
//! The control is a research one, so this file is built only with them
//! (Cargo.toml `required-features`).

#[path = "support/goldens.rs"]
mod goldens;
#[path = "support/session.rs"]
mod session;
use goldens::{cc, goldens, matches, parallel, root, run};
use session::test_cache;
use std::process::{Command, Output};
use std::time::Duration;

fn fastc(args: &[&str], cc: &str, resumable: &str) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    // Not strict: GCC warns of values that a wipe and a branch it can't
    // relate leave unset, in code no ordinary build has.
    cmd.args(args).env("CC", cc).env("FASTC_STRICT", "0").env("FASTC_CACHE", test_cache())
        .env("FASTC_FORCE_SECRET", "1").env("FASTC_FORCE_RESUMABLE", resumable)
        .env_remove("FASTC_CANCEL_AT").env_remove("FASTC_CANCEL_SITE");
    run(cmd, Duration::from_secs(120))
}

/// Runs each golden program in `mode` (a `fastc run` flag, or none).
fn check(mode: Option<&str>, resumable: &str) {
    let goldens = goldens();
    assert!(goldens.len() > 150, "expected the golden suite");
    let cc = cc();
    let label = format!("{cc} {}, resumable {resumable}", mode.unwrap_or("release"));
    let failures = parallel(&goldens, |g| {
        let rel = format!("tests/golden/{}.fc", g.name);
        let args: Vec<&str> = ["run"].into_iter().chain(mode).chain([rel.as_str()]).collect();
        matches(g, &label, &fastc(&args, &cc, resumable))
    });
    assert!(failures.is_empty(), "{} failure(s) under FASTC_FORCE_SECRET=1:\n\n{}", failures.len(), failures.join("\n\n"));
}

/// Release code, where a wiped value is read as zeros.
#[test]
fn every_golden_prints_the_same_in_release_builds() {
    check(None, "0");
}

/// AddressSanitizer, UBSan, the leak tracker, and no block still tracked as
/// secret at exit.
#[test]
fn every_golden_is_clean_in_debug_builds() {
    check(Some("--debug"), "0");
}

/// Frames too: each call suspends once, so a secret crosses every one.
#[test]
fn every_golden_prints_the_same_in_stackless_frames() {
    check(None, "yield");
}

/// The control reaches the generated code, or the tests above prove nothing.
#[test]
fn the_control_wipes_a_plain_record() {
    let wipes = |force: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["explain-c", "tests/golden/records.fc"]).env("FASTC_FORCE_SECRET", force);
        let out = run(cmd, Duration::from_secs(60));
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).matches("fc_wipe(").count()
    };
    assert_eq!(wipes("0"), 0);
    assert!(wipes("1") > 0);
}
