//! C functions from `extern` blocks (ADR 0042) through a real native build:
//! mistakes the C compiler finds are reported at the fastc declaration,
//! and the string conversions panic where C would misbehave.

use std::path::{Path, PathBuf};
use std::process::Command;

fn fastc() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.env_remove("FASTC_STRICT");
    cmd
}

/// A fresh folder holding `app.fc` with `source`.
fn program(name: &str, source: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-extern-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app.fc");
    std::fs::write(&path, source).unwrap();
    path
}

/// Exit code and stderr of `fastc run app.fc`, release or debug.
fn run(path: &Path, debug: bool) -> (Option<i32>, String) {
    let mut cmd = fastc();
    cmd.arg("run");
    if debug {
        cmd.arg("--debug");
    }
    let out = cmd.arg(path).output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn build_error(name: &str, source: &str, want: &[&str]) {
    let path = program(name, source);
    let (code, stderr) = run(&path, false);
    assert_eq!(code, Some(1), "{name}: {stderr}");
    for w in want {
        assert!(stderr.contains(w), "{name}: stderr lacks `{w}`:\n{stderr}");
    }
    assert!(!stderr.contains("fastc bug"), "{name}: reported as a compiler bug:\n{stderr}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_declaration_the_header_disagrees_with_is_reported_at_the_declaration() {
    build_error("mismatch", "extern \"stdlib.h\" {\n    fn abs(x: i64) -> i64\n}\n\nfn main() {\n    print(abs(-5))\n}\n",
        &["the declaration of `abs` doesn't match stdlib.h", "app.fc:2"]);
}

#[test]
fn a_mutable_c_string_parameter_is_not_a_cstr() {
    build_error("strtok", "extern \"string.h\" {\n    fn strtok(s: cstr, delim: cstr) -> cstr\n}\n\nfn main() {\n    print(strtok(\"a,b\", \",\").count())\n}\n",
        &["the declaration of `strtok` doesn't match string.h"]);
}

#[test]
fn a_function_the_header_does_not_declare_is_reported() {
    build_error("undeclared", "extern \"stdlib.h\" {\n    fn no_such_function(x: c_int) -> c_int\n}\n\nfn main() {\n    print(no_such_function(1))\n}\n",
        &["stdlib.h doesn't declare `no_such_function`", "app.fc:2"]);
}

#[test]
fn a_missing_header_or_library_is_reported() {
    build_error("header", "extern \"fastc_no_such_header.h\" {\n    fn f(x: c_int) -> c_int\n}\n\nfn main() {\n    print(f(1))\n}\n",
        &["the header fastc_no_such_header.h wasn't found", "app.fc:2"]);
    build_error("library", "extern \"math.h\" link \"fastc_no_such_lib\" {\n    fn floor(x: c_double) -> c_double\n}\n\nfn main() {\n    print(floor(1.5))\n}\n",
        &["the library `fastc_no_such_lib` wasn't found"]);
}

#[test]
fn strings_that_c_would_misread_panic() {
    let nul = program("nul", "extern \"string.h\" {\n    fn strlen(s: cstr) -> size_t\n}\n\nfn main() {\n    print(strlen(\"a\\0b\"))\n}\n");
    let null = program("null", "extern \"stdlib.h\" {\n    fn getenv(name: cstr) -> cstr\n}\n\nfn main() {\n    print(getenv(\"FASTC_SURELY_UNSET_VARIABLE\").count())\n}\n");
    for debug in [false, true] {
        let (code, stderr) = run(&nul, debug);
        assert_eq!(code, Some(101), "{stderr}");
        assert!(stderr.contains("app.fc:6: a string passed to C contains a NUL byte"), "{stderr}");
        let (code, stderr) = run(&null, debug);
        assert_eq!(code, Some(101), "{stderr}");
        assert!(stderr.contains("app.fc:6: `getenv` returned NULL where it was declared to return a string"), "{stderr}");
    }
    let _ = std::fs::remove_dir_all(nul.parent().unwrap());
    let _ = std::fs::remove_dir_all(null.parent().unwrap());
}

#[test]
fn c_functions_stay_inside_their_module() {
    let path = program("modules", "import textlen.{text_len}\n\nfn main() {\n    print(text_len(\"four\"), strlen(\"x\"))\n}\n");
    let dir = path.parent().unwrap();
    std::fs::write(dir.join("textlen.fc"),
        "extern \"string.h\" {\n    fn strlen(s: cstr) -> size_t\n}\n\nexport fn text_len(s: str) -> int = strlen(s).wrap(int)\n").unwrap();
    let out = fastc().arg("check").arg(&path).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("`strlen` is not a known function"), "{stderr}");
    std::fs::write(&path, "import textlen.{text_len}\n\nfn main() {\n    print(text_len(\"four\"))\n}\n").unwrap();
    let out = fastc().arg("run").arg(&path).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "4\n", "{}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_destructor_or_buffer_the_header_disagrees_with_is_reported() {
    build_error("drop", "extern \"stdio.h\" {\n    type File = ptr FILE drop free\n    type Bad = ptr FILE drop puts\n    fn tmpfile() -> File?\n}\n\nfn main() {\n    print(tmpfile())\n}\n",
        &["`puts` can't close a `Bad`", "app.fc:3"]);
    build_error("mutbuf", "extern \"unistd.h\" {\n    fn write(fd: c_int, buf: mut [byte]) -> ssize_t\n}\n\nfn main() {\n    mut b: [byte] = [104, 105, 10]\n    write(1, b)\n}\n",
        &["the declaration of `write` doesn't match unistd.h", "app.fc:2"]);
}

#[test]
fn every_handle_is_closed_once_after_its_last_use() {
    // dup returns the lowest free descriptor, so the same number before and
    // after means every descriptor the handles held was closed.
    let path = program("close", "import raw.{lowest_free}\n\nextern \"unistd.h\" {\n    type Fd = c_int drop close\n    fn dup(fd: c_int) -> Fd?\n}\n\nfn churn(n: int) -> int {\n    mut kept: [Fd] = []\n    for i in 0..n {\n        fd = dup(1) catch panic(\"dup failed\")\n        if i % 2 == 0 {\n            kept.push(fd)\n        }\n    }\n    return kept.count()\n}\n\nfn main() {\n    before = lowest_free()\n    print(churn(1000), lowest_free() == before)\n}\n");
    let dir = path.parent().unwrap();
    std::fs::write(dir.join("raw.fc"), "extern \"unistd.h\" {\n    fn dup(fd: c_int) -> c_int\n    fn close(fd: c_int) -> c_int\n}\n\nexport fn lowest_free() -> i32 {\n    n = dup(1)\n    close(n)\n    return n\n}\n").unwrap();
    for debug in [false, true] {
        let mut cmd = fastc();
        cmd.arg("run");
        if debug {
            cmd.arg("--debug");
        }
        let out = cmd.arg(&path).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "500 true\n", "{}", String::from_utf8_lossy(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_out_handle_from_sqlite_opens_and_reports_errors() {
    if !Path::new("/usr/include/sqlite3.h").exists() {
        eprintln!("skipped: sqlite3.h isn't installed");
        return;
    }
    let path = program("sqlite", "extern \"sqlite3.h\" link \"sqlite3\" {\n    type Conn = ptr sqlite3 drop sqlite3_close_v2\n    const SQLITE_OK: c_int\n    fn sqlite3_open(path: cstr, db: out Conn?) -> c_int\n    fn sqlite3_errmsg(db: Conn) -> cstr\n}\n\nfn open(path: str) -> str {\n    (code, conn) = sqlite3_open(path)\n    c = conn catch return \"no memory\"\n    if code != SQLITE_OK {\n        return sqlite3_errmsg(c).to_str() catch \"?\"\n    }\n    return \"ok\"\n}\n\nfn main() {\n    print(open(\":memory:\"), open(\"/nonexistent/dir/x.db\"))\n}\n");
    for debug in [false, true] {
        let mut cmd = fastc();
        cmd.arg("run");
        if debug {
            cmd.arg("--debug");
        }
        let out = cmd.arg(&path).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ok unable to open database file\n", "{}", String::from_utf8_lossy(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_destructor_that_does_not_close_fails_the_leak_check() {
    if !Path::new("/usr/include/sqlite3.h").exists() {
        eprintln!("skipped: sqlite3.h isn't installed");
        return;
    }
    // `sqlite3_db_cacheflush` takes the connection but doesn't close it, so
    // everything `sqlite3_open` allocated leaks.
    let path = program("noclose", "extern \"sqlite3.h\" link \"sqlite3\" {\n    type Conn = ptr sqlite3 drop sqlite3_db_cacheflush\n    fn sqlite3_open(path: cstr, db: out Conn?) -> c_int\n}\n\nfn main() {\n    (code, _conn) = sqlite3_open(\":memory:\")\n    print(code)\n}\n");
    let (code, _) = run(&path, false);
    assert_eq!(code, Some(0));
    let (code, stderr) = run(&path, true);
    assert_ne!(code, Some(0), "{stderr}");
    assert!(stderr.contains("LeakSanitizer") && stderr.contains("libsqlite3"), "{stderr}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
