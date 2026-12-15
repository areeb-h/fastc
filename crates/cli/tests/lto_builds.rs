//! ADR 0104 (NB-B): a large release build optimizes at link time, which
//! GCC spreads over the cores. These tests force it on a small program
//! (`FASTC_LTO=on`, a research control) and check that the program
//! behaves exactly as its plain build does, that a failing LTO build falls
//! back to the plain one, and that other modes never use it.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fastc(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(dir).args(args)
        .env("FASTC_CACHE", dir.join("cache")).env("FASTC_TIMING_FILE", dir.join("timing"))
        .env_remove("FASTC_OPT_PROFILE").env_remove("FASTC_STRICT").env_remove("FASTC_LTO");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-lto-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The phases the last builds recorded, and clears the record.
fn phases(dir: &Path) -> Vec<String> {
    let path = dir.join("timing");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(path);
    text.lines().filter_map(|l| l.split('\t').nth(1)).map(String::from).collect()
}

fn gcc() -> bool {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    Command::new(cc).arg("--version").output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Free Software Foundation"))
}

const PROGRAM: &str = r#"type Shape = Circle(r: float) | Rect(w: float, h: float)

fn area(s: Shape) -> float {
    return match s {
        Circle(r) => 3.14159 * r * r
        Rect(w, h) => w * h
    }
}

fn main() {
    mut shapes: [Shape] = []
    for i in 0..200 {
        shapes.push(Circle(r: i.to_float() / 7.0))
        shapes.push(Rect(w: i.to_float(), h: 0.1 + i.to_float()))
    }
    mut total = 0.0
    for s in shapes {
        total += area(s)
    }
    words = {"a": 1, "bb": 22}
    print(total, words["bb"], "{shapes.count()} shapes")
    big = 3037000500
    print(big * big)
}
"#;

/// Forced on, a release build optimizes at link time and gives the same
/// stdout, stderr and exit status as the plain build, a panic included.
#[test]
fn lto_builds_behave_like_plain_builds() {
    let dir = scratch("same");
    std::fs::write(dir.join("app.fc"), PROGRAM).unwrap();
    let plain = fastc(&dir, &["run", "app.fc"], &[("FASTC_LTO", "off")]);
    assert!(!phases(&dir).iter().any(|p| p.starts_with("native_lto")));
    let lto = fastc(&dir, &["build", "app.fc", "-o", "app-lto"], &[("FASTC_LTO", "on")]);
    assert!(lto.status.success(), "{}", String::from_utf8_lossy(&lto.stderr));
    let ran = phases(&dir);
    if gcc() {
        assert!(ran.iter().any(|p| p == "native_lto"), "{ran:?}");
    }
    let lto = Command::new(dir.join("app-lto")).output().unwrap();
    assert_eq!(plain.status.code(), Some(101), "{}", String::from_utf8_lossy(&plain.stderr));
    assert!(String::from_utf8_lossy(&plain.stderr).contains("app.fc:23: integer overflow"), "{}", String::from_utf8_lossy(&plain.stderr));
    assert_eq!((lto.status.code(), &lto.stdout, &lto.stderr), (plain.status.code(), &plain.stdout, &plain.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

/// A compiler that refuses `-flto=auto` gets the plain build, which then
/// succeeds as it always did.
#[cfg(unix)]
#[test]
fn a_failing_lto_build_falls_back_to_the_plain_build() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("fallback");
    std::fs::write(dir.join("app.fc"), PROGRAM).unwrap();
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let wrapper = dir.join("cc-no-lto");
    std::fs::write(&wrapper, format!("#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = -flto=auto ] && {{ echo 'no LTO here' >&2; exit 1; }}; done\nexec {cc} \"$@\"\n")).unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let built = fastc(&dir, &["build", "app.fc", "-o", "app"], &[("FASTC_LTO", "on"), ("CC", wrapper.to_str().unwrap())]);
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(!String::from_utf8_lossy(&built.stderr).contains("no LTO here"));
    assert!(phases(&dir).iter().any(|p| p == "native_lto_fallback"));
    let ran = Command::new(dir.join("app")).output().unwrap();
    assert_eq!(ran.status.code(), Some(101));
    let _ = std::fs::remove_dir_all(dir);
}

/// `--fast` and `--debug` builds never optimize at link time, even forced.
#[test]
fn other_modes_never_use_lto() {
    let dir = scratch("modes");
    std::fs::write(dir.join("app.fc"), PROGRAM).unwrap();
    for mode in ["--fast", "--debug"] {
        let built = fastc(&dir, &["build", "app.fc", "-o", "app", mode], &[("FASTC_LTO", "on")]);
        if mode == "--debug" && !built.status.success() {
            // Sanitizer runtimes may be missing from this machine's compiler.
            continue;
        }
        assert!(built.status.success(), "{mode}: {}", String::from_utf8_lossy(&built.stderr));
        let ran = phases(&dir);
        assert!(!ran.iter().any(|p| p.starts_with("native_lto")), "{mode}: {ran:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
