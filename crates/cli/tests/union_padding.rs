//! Generated value types declare every byte (ADR 0080 amendment): before,
//! GCC's release builds copied an error union through the result's other
//! member and kept only the bytes that member doesn't pad, so `std.http`'s
//! `handle` released half of a pointer (v0.2.0's 422 crash). These tests
//! build `tests/golden/union_padding.fc` in release mode under GCC with
//! AddressSanitizer, which crashed on that program, and compile it with
//! `-Wpadded`, which names any generated struct the C compiler still pads.
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-union-padding-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A `CC` that runs gcc with `flags`, appending its stderr to `log`.
fn wrapper(dir: &Path, flags: &str, log: &Path) -> PathBuf {
    let cc = dir.join("cc");
    std::fs::write(&cc, format!("#!/bin/sh\nexec gcc {flags} \"$@\" 2>>'{}'\n", log.display())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cc, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    cc
}

fn build(dir: &Path, cc: &Path) -> PathBuf {
    let exe = dir.join("app");
    let out = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .current_dir(root())
        .env_remove("FASTC_STRICT")
        .env("CC", cc)
        .env("FASTC_CACHE", dir.join("cache"))
        .args(["build", "tests/golden/union_padding.fc", "-o"])
        .arg(&exe)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    exe
}

fn gcc_present() -> bool {
    Command::new("gcc").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

#[test]
#[cfg(unix)]
fn release_build_under_gcc_and_asan_keeps_errors_whole() {
    assert!(gcc_present(), "gcc is needed: the miscompilation is GCC's");
    let dir = scratch("asan");
    let log = dir.join("cc.log");
    let exe = build(&dir, &wrapper(&dir, "-fsanitize=address -fno-omit-frame-pointer", &log));
    let run = Command::new(&exe).env("ASAN_OPTIONS", "detect_leaks=0").output().unwrap();
    let want = std::fs::read_to_string(root().join("tests/golden/union_padding.out")).unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), want);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn generated_structs_have_no_implicit_padding() {
    assert!(gcc_present(), "gcc is needed for -Wpadded");
    let dir = scratch("wpadded");
    let log = dir.join("cc.log");
    build(&dir, &wrapper(&dir, "-Wpadded", &log));
    let log = std::fs::read_to_string(&log).unwrap_or_default();
    let mut padded = Vec::new();
    // `FILE:LINE:COL: warning: padding …`: only the value types the
    // emitter defines count, each on one line as `struct NAME_t { … };`
    // (or `NAME_vt`, a sum's variant); not their natural twins (`…_nat`),
    // whose gaps the real struct declares, nor the std modules' own C.
    for line in log.lines().filter(|l| l.contains("warning: padding")) {
        let mut parts = line.splitn(3, ':');
        let (Some(file), Some(no)) = (parts.next(), parts.next()) else { continue };
        if !file.ends_with(".c") {
            continue;
        }
        let source = std::fs::read_to_string(file).unwrap();
        let text = source.lines().nth(no.parse::<usize>().unwrap() - 1).unwrap_or("");
        let generated = text.starts_with("struct ") && (text.contains("_t { ") || text.contains("_vt { ")) && text.ends_with("};");
        if generated {
            padded.push(format!("{line}\n    {text}"));
        }
    }
    assert!(padded.is_empty(), "generated structs the C compiler pads:\n{}", padded.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}
