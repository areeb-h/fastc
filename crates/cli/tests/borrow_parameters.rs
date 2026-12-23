//! ADR 0067 O2b: `borrow` parameters. Removing the annotation from a
//! program the checker accepts changes no generated C; a method in a
//! type's module is checked and refused there; `symbols`, `explain
//! resources` and its facts show which parameters carry it.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(dir).args(args)
        .env("FASTC_CACHE", dir.join("cache")).env_remove("FASTC_OPT_PROFILE").output().unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-borrow-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The C of `tests/golden/borrow.fc`, compiled from the same path with
/// and without every `borrow`, is byte-identical.
#[test]
fn removing_borrow_changes_no_generated_c() {
    let dir = scratch("identity");
    let source = std::fs::read_to_string(root().join("tests/golden/borrow.fc")).unwrap();
    let without = source.replace(": borrow ", ": ");
    assert_eq!(source.matches(": borrow ").count(), 11);
    let mut c = Vec::new();
    for text in [&source, &without] {
        std::fs::write(dir.join("app.fc"), text).unwrap();
        let out = fastc(&dir, &["explain-c", "app.fc"]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        c.push(stdout(&out));
    }
    assert_eq!(c[0], c[1]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A method in a type's module is checked like any function, and its
/// refusal names the module's file.
#[test]
fn methods_in_a_type_module_are_checked() {
    let dir = scratch("module");
    std::fs::write(dir.join("main.fc"), "import shelf.{Shelf, size, titles}\n\nfn main() {\n    s = Shelf(books: [\"a\", \"b\"])\n    print(s.size(), s.titles())\n}\n").unwrap();
    let module = "export type Shelf(books: [str])\n\nexport fn size(self: borrow Shelf) -> int {\n    return self.books.count()\n}\n\nexport fn titles(self: borrow Shelf) -> [str] {\n    return self.books\n}\n";
    std::fs::write(dir.join("shelf.fc"), module).unwrap();
    let refused = fastc(&dir, &["check", "main.fc"]);
    assert_eq!(refused.status.code(), Some(1));
    let err = String::from_utf8_lossy(&refused.stderr);
    assert!(err.contains("`self` may be part of the result returned at line 8"), "{err}");
    assert!(err.contains("shelf.fc:7:"), "{err}");
    assert!(!err.contains("shelf.fc:3:"), "{err}");
    std::fs::write(dir.join("shelf.fc"), module.replace("titles(self: borrow Shelf)", "titles(self: Shelf)")).unwrap();
    let run = fastc(&dir, &["run", "main.fc"]);
    assert_eq!(stdout(&run), "2 [\"a\", \"b\"]\n", "{}", String::from_utf8_lossy(&run.stderr));
    std::fs::remove_dir_all(dir).unwrap();
}

/// `symbols --json` gives every parameter `borrow`; the resources report
/// and its facts mark the annotated ones.
#[test]
fn tools_show_which_parameters_are_borrowed() {
    let dir = scratch("tools");
    std::fs::write(dir.join("app.fc"), "fn total(xs: borrow [int], ys: [int]) -> int {\n    return xs.count() + ys.count()\n}\n\nfn main() {\n    print(total([1], [2]))\n}\n").unwrap();
    let symbols = stdout(&fastc(&dir, &["symbols", "app.fc", "--json"]));
    assert!(symbols.contains(r#""parameters":[{"name":"xs","type":"[int]","borrow":true,"mut":false},{"name":"ys","type":"[int]","borrow":false,"mut":false}]"#), "{symbols}");
    let report = stdout(&fastc(&dir, &["explain", "resources", "app.fc"]));
    assert!(report.contains("  param xs: read (borrow)\n  param ys: read\n"), "{report}");
    let json = stdout(&fastc(&dir, &["explain", "resources", "app.fc", "--json"]));
    assert!(json.contains(r#"{"name":"xs","mode":"read","mutated":false,"invalidated":false,"borrow":true,"mut":false}"#), "{json}");
    let facts = stdout(&fastc(&dir, &["explain", "resources", "app.fc", "--facts"]));
    assert!(facts.contains("  param xs: read (borrow)\n"), "{facts}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A C call given only numbers, `bool`s or strings reaches no other value
/// of the program (ADR 0042 lends a string for the call), so a log call
/// (whose level check is such a call) or one like it leaves a `borrow`
/// parameter only read. A C call given a `[byte]` still may not.
#[test]
fn c_calls_given_numbers_or_strings_keep_borrow() {
    let dir = scratch("scalar-c");
    std::fs::write(dir.join("app.fc"), r#"import std.log

extern "stdlib.h" {
    fn abs(x: c_int) -> c_int
}

fn total(xs: borrow [int]) -> int {
    n = xs.count()
    log.info("summing {n} values")
    m: i32 = -2
    xs.reduce(abs(m).to(int), (a, x) => a + x)
}

fn main() {
    print(total([1, 2, 3]))
}
"#).unwrap();
    let out = fastc(&dir, &["run", "app.fc"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout(&out), "8\n");
    assert!(String::from_utf8_lossy(&out.stderr).contains("summing 3 values"));
}
