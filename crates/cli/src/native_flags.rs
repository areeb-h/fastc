//! Hardening flags the C compiler may not accept everywhere.
//!
//! `-fstack-clash-protection` makes a frame larger than a page probe it
//! page by page, so it faults on a thread's guard page instead of passing
//! it (ADR 0117: std.par's pool threads have glibc's one-page guard). GCC 8
//! and Clang 11 accept it, but Clang only warns ("argument unused during
//! compilation") on targets it can't protect, such as riscv64, which
//! `FASTC_STRICT=1`'s `-Werror` turns into a failed build, and older
//! compilers reject it. So the driver asks the compiler once, with
//! `-Werror`, and passes the flag only where it is accepted cleanly. The
//! answer is cached like tool discovery: for each driver installation,
//! working directory and toolchain environment.
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub(crate) const STACK_CLASH: &str = "-fstack-clash-protection";

/// Whether `cc` compiles a C file with `-fstack-clash-protection` and no
/// diagnostic at all.
pub(crate) fn accepts_stack_clash(cc: &str) -> bool {
    let child = Command::new(cc)
        .args([STACK_CLASH, "-Werror", "-x", "c", "-c", "-", "-o", "/dev/null"])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
    let Ok(mut child) = child else { return false };
    let wrote = child.stdin.take().is_some_and(|mut input| input.write_all(b"int fc_probe(void) { return 0; }\n").is_ok());
    match child.wait_with_output() {
        Ok(out) => wrote && out.status.success() && out.stderr.is_empty(),
        Err(_) => false,
    }
}

/// `-fstack-clash-protection` when the C compiler accepts it, on Linux.
/// A failed lookup leaves it out; the build then fails on the same cache
/// in `native_identity`, which reports why.
pub(crate) fn stack_clash_flag() -> Option<&'static str> {
    static ACCEPTED: OnceLock<bool> = OnceLock::new();
    if !cfg!(target_os = "linux") {
        return None;
    }
    let accepted = *ACCEPTED.get_or_init(|| {
        #[cfg(unix)]
        {
            super::executable_cache::native_fact(b"native-stack-clash-v1", || {
                Ok(if accepts_stack_clash(&super::cc()) { b"1".to_vec() } else { b"0".to_vec() })
            }).is_ok_and(|v| v == b"1")
        }
        #[cfg(not(unix))]
        { false }
    });
    accepted.then_some(STACK_CLASH)
}

#[cfg(test)]
mod tests {
    use super::accepts_stack_clash;

    fn script(dir: &std::path::Path, name: &str, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_str().unwrap().to_owned()
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn stack_clash_probe_wants_a_clean_compile() {
        let dir = std::env::temp_dir().join(format!("fastc-native-flags-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A compiler that rejects the flag, one that only warns, and a
        // missing one: none gets it.
        assert!(!accepts_stack_clash(&script(&dir, "rejects", "echo 'unrecognized option' >&2; exit 1")));
        assert!(!accepts_stack_clash(&script(&dir, "warns", "cat >/dev/null; echo 'warning: argument unused' >&2; exit 0")));
        assert!(!accepts_stack_clash(dir.join("missing").to_str().unwrap()));
        assert!(accepts_stack_clash(&script(&dir, "clean", "cat >/dev/null; exit 0")));
        for cc in ["gcc", "clang"] {
            if std::process::Command::new(cc).arg("--version").output().is_ok_and(|o| o.status.success()) {
                assert!(accepts_stack_clash(cc), "{cc} on this host accepts the flag");
            }
        }
        // Clang for a target it can't protect warns, and -Werror fails it.
        if std::process::Command::new("clang").arg("--version").output().is_ok_and(|o| o.status.success()) {
            let riscv = script(&dir, "riscv", "exec clang --target=riscv64-linux-gnu \"$@\"");
            assert!(!accepts_stack_clash(&riscv));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
