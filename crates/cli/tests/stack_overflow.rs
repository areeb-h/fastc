//! A stack overflow names itself (next-batches 6.8): release and `--fast`
//! builds panic with "stack overflow" and exit status 101 after the lines
//! already printed (runtime/src/stack.c); debug builds leave it to
//! AddressSanitizer; `fastc test` says which in both.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const DEEP: &str = "fn d(n: int) -> int {\n    if n == 0 { return 0 }\n    return 1 + d(n - 1)\n}\n\nfn main() {\n    print(\"before\")\n    print(d(100000000))\n}\n";

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fastc-stack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn fastc(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_fastc")).args(args).current_dir(&self.0)
            .env_remove("FASTC_STRICT").output().unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn release_and_fast_builds_name_a_stack_overflow() {
    let dir = Dir::new("release");
    fs::write(dir.0.join("deep.fc"), DEEP).unwrap();
    for mode in [None, Some("--fast")] {
        let mut args = vec!["run"];
        args.extend(mode);
        args.push("deep.fc");
        let out = dir.fastc(&args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "{mode:?}: {stderr}");
        assert!(stderr.contains("panic: stack overflow"), "{mode:?}: {stderr}");
        // Lines printed before the overflow are written, not lost in the buffer.
        assert_eq!(String::from_utf8_lossy(&out.stdout), "before\n", "{mode:?}");
    }
}

#[test]
fn debug_builds_and_fastc_test_name_a_stack_overflow() {
    let dir = Dir::new("debug");
    fs::write(dir.0.join("deep.fc"), DEEP).unwrap();
    let out = dir.fastc(&["run", "--debug", "deep.fc"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("stack-overflow"), "{stderr}");
    fs::write(dir.0.join("deep_test.fc"), DEEP.replace("fn main() {\n    print(\"before\")\n    print(d(100000000))\n}\n",
        "test \"deep\" {\n    assert d(100000000) == 100000000\n}\n")).unwrap();
    for mode in [None, Some("--release")] {
        let mut args = vec!["test", "deep_test.fc"];
        args.extend(mode);
        let out = dir.fastc(&args);
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(1), "{mode:?}: {text}");
        assert!(text.contains("stack overflow"), "{mode:?}: {text}");
        assert!(!text.contains("crashed") && !text.contains("memory error"), "{mode:?}: {text}");
    }
}

/// On Linux every C compile gets `-fstack-clash-protection` when the
/// compiler accepts it cleanly, and none gets it when the compiler only
/// warns about it (Clang for a target it can't protect), so a strict
/// build (`-Werror`) still succeeds there.
#[test]
#[cfg(target_os = "linux")]
fn stack_clash_protection_where_the_compiler_takes_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("clash");
    fs::write(dir.0.join("hello.fc"), "fn main() {\n    print(\"hi\")\n}\n").unwrap();
    let log = dir.0.join("calls.log");
    // `takes` passes everything to cc; `warns` drops the flag and warns
    // about it, as Clang does where it can't protect the stack.
    let takes = format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec cc \"$@\"\n", log.display());
    let warns = format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nfor a; do shift; if [ \"$a\" = -fstack-clash-protection ]; then echo \"warning: argument unused during compilation: '$a'\" >&2; [ -n \"$W\" ] && exit 1; else set -- \"$@\" \"$a\"; fi; case \"$a\" in -Werror) W=1;; esac; done\nexec cc \"$@\"\n", log.display());
    for (name, body, expect) in [("takes", takes, true), ("warns", warns, false)] {
        let cc = dir.0.join(name);
        fs::write(&cc, body).unwrap();
        fs::set_permissions(&cc, fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_file(&log);
        for strict in ["0", "1"] {
            let out = Command::new(env!("CARGO_BIN_EXE_fastc")).args(["run", "hello.fc"]).current_dir(&dir.0)
                .env("CC", &cc).env("FASTC_STRICT", strict).env("FASTC_CACHE", dir.0.join(format!("cache-{name}-{strict}")))
                .output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), "hi\n", "{name} strict={strict}: {}", String::from_utf8_lossy(&out.stderr));
        }
        let calls = fs::read_to_string(&log).unwrap();
        let compiles: Vec<&str> = calls.lines().filter(|l| l.contains("-std=gnu11")).collect();
        assert!(!compiles.is_empty(), "{calls}");
        for call in compiles {
            assert_eq!(call.contains("-fstack-clash-protection"), expect, "{name}: {call}");
        }
    }
}
