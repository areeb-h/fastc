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
