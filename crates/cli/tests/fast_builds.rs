//! ADR 0099 (NB-A, experimental): `--fast` builds quickest. The program
//! behaves exactly as its release build does, panics and exit status
//! included; it carries no sanitizer; it links the release runtime
//! objects; and `--fast` with `--debug` is refused.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(dir).args(args)
        .env("FASTC_CACHE", dir.join("cache")).env_remove("FASTC_OPT_PROFILE").env_remove("FASTC_STRICT")
        .output().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-fast-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const PROGRAM: &str = r#"type Point(x: int, y: int)

fn total(ps: [Point]) -> int {
    mut t = 0
    for p in ps {
        t += p.x * p.y
    }
    return t
}

fn main() {
    mut ps: [Point] = []
    for i in 0..1000 {
        ps.push(Point(x: i, y: i % 7))
    }
    m = {"a": 1, "b": 2}
    print(total(ps), m["b"], "{ps.count()} points")
    print(1.0 / 3.0)
    big = 4000000000
    print(big * big + total(ps))
}
"#;

/// Same stdout, stderr and exit status as the release build, a panic
/// (with its line) included.
#[test]
fn fast_runs_behave_like_release_runs() {
    let dir = scratch("same");
    std::fs::write(dir.join("app.fc"), PROGRAM).unwrap();
    let release = fastc(&dir, &["run", "app.fc"]);
    let fast = fastc(&dir, &["run", "--fast", "app.fc"]);
    assert_eq!(release.status.code(), Some(101), "{}", String::from_utf8_lossy(&release.stderr));
    assert_eq!(String::from_utf8_lossy(&release.stdout), "1499504 2 1000 points\n0.3333333333333333\n");
    assert!(String::from_utf8_lossy(&release.stderr).contains("app.fc:20: integer overflow: 4000000000 * 4000000000"));
    assert_eq!((fast.status.code(), &fast.stdout, &fast.stderr), (release.status.code(), &release.stdout, &release.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

/// `build --fast` writes a working binary without sanitizer
/// instrumentation, and a build at each level gets its own cache entry.
#[test]
fn fast_builds_carry_no_sanitizer() {
    let dir = scratch("build");
    std::fs::write(dir.join("app.fc"), "fn main() {\n    print(\"hello\")\n}\n").unwrap();
    for (flag, name) in [(Some("--fast"), "fast"), (None, "release"), (Some("--debug"), "debug")] {
        let mut args = vec!["build", "app.fc", "-o", name];
        args.extend(flag);
        let out = fastc(&dir, &args);
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        let run = Command::new(dir.join(name)).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&run.stdout), "hello\n", "{name}");
    }
    let has_asan = |name: &str| {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        bytes.windows(b"__asan_init".len()).any(|w| w == b"__asan_init")
    };
    assert!(!has_asan("fast"), "a --fast build is not sanitized");
    assert!(has_asan("debug"), "the check itself must see a sanitized build");
    let fast = std::fs::read(dir.join("fast")).unwrap();
    assert_ne!(fast, std::fs::read(dir.join("release")).unwrap(), "fast and release are different builds");
    let _ = std::fs::remove_dir_all(dir);
}

/// `--fast` links the release runtime objects: after a release build, a
/// fast build compiles no runtime object of its own.
#[test]
fn fast_builds_share_the_release_runtime() {
    let dir = scratch("runtime");
    std::fs::write(dir.join("app.fc"), "fn main() {\n    print(1)\n}\n").unwrap();
    let objects = |dir: &Path| -> Vec<PathBuf> {
        let mut out = vec![];
        for rt in std::fs::read_dir(dir.join("cache")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("rt-")) {
            out.extend(std::fs::read_dir(rt.path()).unwrap().flatten().map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("obj-")));
        }
        out.sort();
        out
    };
    assert!(fastc(&dir, &["run", "app.fc"]).status.success());
    let after_release = objects(&dir);
    assert_eq!(after_release.len(), 1, "{after_release:?}");
    let fast = fastc(&dir, &["run", "--fast", "app.fc"]);
    assert_eq!(String::from_utf8_lossy(&fast.stdout), "1\n", "{}", String::from_utf8_lossy(&fast.stderr));
    assert_eq!(objects(&dir), after_release);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fast_and_debug_are_refused_together() {
    let dir = scratch("both");
    std::fs::write(dir.join("app.fc"), "fn main() {\n    print(1)\n}\n").unwrap();
    for args in [&["run", "--fast", "--debug", "app.fc"][..], &["build", "app.fc", "--debug", "--fast"]] {
        let out = fastc(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("`--debug` and `--fast` are different builds"), "{args:?}: {err}");
        assert!(out.stdout.is_empty());
    }
    assert!(!dir.join("app").exists());
    let _ = std::fs::remove_dir_all(dir);
}
