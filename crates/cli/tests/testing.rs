//! `fastc test` (ADR 0052): what it finds, how each test is judged, and
//! that it never passes by running nothing.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fastc-testing-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Exit code, stdout with the closing time as `(…)`, and stderr.
    fn fastc(&self, dir: &str, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_fastc")).args(args).current_dir(self.0.join(dir))
            .env("FASTC_CACHE", self.0.join(".cache")).env_remove("FASTC_STRICT").output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).lines().map(|l| match l.rfind(" (") {
            Some(i) if l.ends_with(" s)") => format!("{} (…)", &l[..i]),
            _ => l.to_string(),
        }).collect::<Vec<_>>().join("\n");
        (out.status.code().unwrap_or(-1), stdout, String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const PRICES: &str = r#"type BadPrice(text: str)

fn parse_price(s: str) -> int fails BadPrice {
    if s.contains(".") {
        fail BadPrice(text: s)
    }
    return 120
}

test "reads whole euros" {
    assert parse_price("12")? == 1200
}

test "rejects dots" {
    v = parse_price("1.5")?
    print(v)
}

test "reading past the end panics" panics "out of bounds" {
    xs = [1, 2, 3]
    print(xs[xs.count()])
}

test "should have panicked" panics "boom" {
    assert true
}
"#;

#[test]
fn failures_are_reported_in_file_and_line_order() {
    let f = Fixture::new("order");
    f.write("prices.fc", PRICES);
    f.write("add.fc", "fn add(a: int, b: int) -> int = a + b\n\ntest \"adds\" {\n    assert add(1, 2) == 3\n}\n");
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "\
FAIL prices.fc:10 reads whole euros
  panic at prices.fc:11: assert parse_price(\"12\")? == 1200
    left:  120
    right: 1200
FAIL prices.fc:14 rejects dots
  failed with an error
  error: BadPrice(text: \"1.5\")
    at prices.fc:5
    at prices.fc:15
FAIL prices.fc:24 should have panicked
  finished, but should have panicked with \"boom\"
2 passed, 3 failed, in 2 files (…)");
    let (code, out, _) = f.fastc(".", &["test", "add.fc"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"));
    let (code, out, _) = f.fastc(".", &["test", "--filter", "panics", "--release"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"));
    let (code, out, _) = f.fastc(".", &["test", "--json", "add.fc"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"schema_version\":1,\"status\":\"ok\",\"passed\":1,\"failed\":0,\"tests\":[{\"file\":\"add.fc\",\"line\":3,\"name\":\"adds\",\"result\":\"pass\",\"time_ms\":"), "{out}");
    assert!(out.ends_with(",\"output\":\"\"}]}"), "{out}");
}

#[test]
fn a_crash_or_a_hang_fails_only_its_test() {
    let f = Fixture::new("isolation");
    f.write("t.fc", r#"extern "stdlib.h" {
    fn abort()
}

test "crashes" {
    abort()
}

test "never ends" {
    mut i = 0
    while i >= 0 {
        i = (i + 1) % 10
    }
}

test "still runs" {
    assert 1 + 1 == 2
}
"#);
    let (code, out, err) = f.fastc(".", &["test", "--timeout", "1"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "\
FAIL t.fc:5 crashes
  crashed (signal 6)
FAIL t.fc:9 never ends
  timed out after 1 s
1 passed, 2 failed, in 1 file (…)");
}

/// A leak fails its test in the default debug mode, through LeakSanitizer
/// (ADR 0052): `strlen` as the handle's drop doesn't free what `strdup`
/// allocated. Release mode has no sanitizer, so the same test passes.
#[test]
fn a_leak_fails_its_test_in_debug_mode() {
    let f = Fixture::new("leak");
    f.write("t.fc", r#"extern "string.h" {
    type Copy = ptr char drop strlen
    fn strdup(s: cstr) -> Copy?
}

test "leaks" {
    _c = strdup("kept") catch panic("no memory")
}

test "still runs" {
    assert 1 + 1 == 2
}
"#);
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{err}");
    assert!(out.starts_with("FAIL t.fc:6 leaks\n  leaked memory\n"), "{out}");
    assert!(out.contains("LeakSanitizer: detected memory leaks"), "{out}");
    assert!(out.ends_with("1 passed, 1 failed, in 1 file (…)"), "{out}");
    let (code, out, err) = f.fastc(".", &["test", "--release"]);
    assert_eq!((code, out.as_str()), (0, "2 passed, 0 failed, in 1 file (…)"), "{err}");
}

#[test]
fn nothing_ran_is_a_failure() {
    let f = Fixture::new("nothing");
    f.write("app.fc", "fn main() {\n    print(1)\n}\n");
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("error: no tests in this folder\nhelp: write one beside the code"), "{err}");
    f.write("t.fc", "test \"one\" {\n    assert true\n}\n");
    let (code, _, err) = f.fastc(".", &["test", "--filter", "two"]);
    assert_eq!((code, err.as_str()), (1, "error: no test in this folder has a name containing \"two\"\n"));
    let (code, _, err) = f.fastc(".", &["test", "--timeout", "0"]);
    assert_eq!(code, 2, "{err}");
    let (code, _, err) = f.fastc(".", &["test", "missing.fc"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn every_file_is_found_once() {
    let f = Fixture::new("found");
    f.write("lib/util.fc", "export fn double(x: int) -> int = helper(x) * 2\n\nfn helper(x: int) -> int = x\n\ntest \"private functions can be tested\" {\n    assert helper(4) == 4\n}\n");
    f.write("main.fc", "import lib.util\n\nfn main() {\n    print(util.double(3))\n}\n\ntest \"double\" {\n    assert util.double(2) == 4\n}\n");
    // Hidden folders and other projects aren't searched.
    f.write(".hidden/t.fc", "test \"hidden\" {\n    assert false\n}\n");
    f.write("other/fastc.toml", "[package]\nname = \"other\"\nversion = \"0.1.0\"\n");
    f.write("other/t.fc", "test \"other project\" {\n    assert false\n}\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink(f.0.join("main.fc"), f.0.join("again.fc")).unwrap();
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!((code, out.as_str()), (0, "2 passed, 0 failed, in 2 files (…)"), "{err}");
    let (code, out, _) = f.fastc(".", &["run", "main.fc"]);
    assert_eq!((code, out.as_str()), (0, "6"));
    #[cfg(unix)]
    {
        let outside = Fixture::new("outside");
        outside.write("t.fc", "test \"outside\" {\n    assert true\n}\n");
        std::os::unix::fs::symlink(outside.0.join("t.fc"), f.0.join("lib/linked.fc")).unwrap();
        let (code, _, err) = f.fastc(".", &["test"]);
        assert_eq!(code, 2);
        assert!(err.contains("links to a file outside"), "{err}");
    }
}

#[test]
fn programs_leave_tests_out() {
    let f = Fixture::new("programs");
    let program = "fn main() {\n    print(\"hi\")\n}\n";
    f.write("app.fc", program);
    let (_, without, _) = f.fastc(".", &["explain-c", "app.fc"]);
    f.write("app.fc", &format!("{program}\ntest \"greets\" {{\n    assert 1 == 1\n}}\n"));
    let (_, with, _) = f.fastc(".", &["explain-c", "app.fc"]);
    assert!(without.contains("hi"), "{without}");
    assert_eq!(without, with);
    // `check` checks them; `run` doesn't need them to be right.
    f.write("app.fc", &format!("{program}\ntest \"broken\" {{\n    assert missing() == 1\n}}\n"));
    let (code, _, err) = f.fastc(".", &["check", "app.fc"]);
    assert_eq!(code, 1);
    assert!(err.contains("`missing` is not a known function"), "{err}");
    let (code, out, _) = f.fastc(".", &["run", "app.fc"]);
    assert_eq!((code, out.as_str()), (0, "hi"));
}
