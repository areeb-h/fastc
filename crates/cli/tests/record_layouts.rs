//! ADR 0069: `fastc explain layout` against its hand-written expectation,
//! its JSON form, and the layout golden built strictly under GCC and
//! Clang: `-Werror` makes taking a packed field's address an error, and
//! the static assertions compare the checker's offsets with the C
//! compiler's.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).env_remove("FASTC_STRICT").args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn stdout(out: &Output) -> String {
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn explain_layout_matches_the_expectation() {
    let want = std::fs::read_to_string(root().join("tests/golden/layouts.layout")).unwrap();
    assert_eq!(stdout(&fastc(&["explain", "layout", "tests/golden/layouts.fc"], &[])), want);
    let one = stdout(&fastc(&["explain", "layout", "tests/golden/layouts.fc", "Point"], &[]));
    assert_eq!(one, "Point  layout(c)  size 4  align 2\n  x  i16  offset 0  size 2\n  y  i16  offset 2  size 2\n");
    let missing = fastc(&["explain", "layout", "tests/golden/layouts.fc", "Nothing"], &[]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("`Nothing` isn't a record declared in"));
}

#[test]
fn explain_layout_json_gives_offsets_and_none_without_a_layout() {
    let dir = std::env::temp_dir().join(format!("fastc-record-layouts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, "type Pair(a: byte, b: int)\ntype Named(name: str)\ntype Wire(a: byte, b: u32) layout(packed)\n\nfn main() {\n    print(Pair(a: 1, b: 2).b, Named(name: \"x\").name, Wire(a: 1, b: 2).b)\n}\n").unwrap();
    let json = stdout(&fastc(&["explain", "layout", src.to_str().unwrap(), "--json"], &[]));
    assert_eq!(json, concat!(
        "{\"schema\":\"fastc.layout.v1\",\"types\":[",
        "{\"name\":\"Pair\",\"layout\":null,\"size\":16,\"align\":8,\"fields\":[{\"name\":\"a\",\"type\":\"byte\",\"offset\":0,\"size\":1},{\"name\":\"b\",\"type\":\"int\",\"offset\":8,\"size\":8}]},",
        "{\"name\":\"Named\",\"layout\":null,\"size\":null,\"align\":null,\"fields\":[{\"name\":\"name\",\"type\":\"str\",\"offset\":null,\"size\":null}]},",
        "{\"name\":\"Wire\",\"layout\":\"packed\",\"size\":5,\"align\":1,\"fields\":[{\"name\":\"a\",\"type\":\"byte\",\"offset\":0,\"size\":1},{\"name\":\"b\",\"type\":\"u32\",\"offset\":1,\"size\":4}]}",
        "]}\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `fastc explain` reads a library module, one with exports and no
/// `main`, and a generic type's arguments are written.
#[test]
fn explain_reads_library_modules() {
    let dir = std::env::temp_dir().join(format!("fastc-explain-library-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("wire.fc");
    std::fs::write(&src, "import std.secret.{Secret}\n\nexport type Header(a: u32, b: u16) layout(packed)\n\nexport type Keys(all: [Secret[[byte]]], one: {str: Secret[int]?})\n\nexport fn total(h: Header, xs: [int]) -> int = xs.map(x => x + 1).sum() + h.b.to(int)\n").unwrap();
    let path = src.to_str().unwrap();
    let layout = stdout(&fastc(&["explain", "layout", path], &[]));
    assert!(layout.contains("Header  layout(packed)  size 6  align 1"), "{layout}");
    assert!(layout.contains("[Secret[[byte]]]") && layout.contains("{str: Secret[int]?}"), "{layout}");
    let resources = stdout(&fastc(&["explain", "resources", path], &[]));
    assert!(resources.contains("fn total (line 7)") && !resources.contains("fn main"), "{resources}");
    assert!(stdout(&fastc(&["explain", "sql", path], &[])).contains("no sql blocks"));
    // A file without exports is a program: it still needs `main`.
    std::fs::write(&src, "type A(x: int)\n").unwrap();
    let refused = fastc(&["explain", "layout", path], &[]);
    assert_eq!(refused.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layouts_build_strictly_under_gcc_and_clang() {
    let want = std::fs::read_to_string(root().join("tests/golden/layouts.out")).unwrap();
    let cache = std::env::temp_dir().join(format!("fastc-record-layouts-cache-{}", std::process::id()));
    for cc in ["gcc", "clang"] {
        if Command::new(cc).arg("--version").output().is_err() {
            panic!("{cc} is needed to check packed fields compile without warnings");
        }
        for mode in [&[][..], &["--debug"][..]] {
            let mut args = vec!["run"];
            args.extend_from_slice(mode);
            args.push("tests/golden/layouts.fc");
            let out = fastc(&args, &[("CC", cc), ("FASTC_STRICT", "1"), ("FASTC_CACHE", cache.to_str().unwrap())]);
            assert_eq!(stdout(&out), want, "{cc} {mode:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&cache);
}
