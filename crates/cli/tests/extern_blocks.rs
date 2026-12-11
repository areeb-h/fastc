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
        assert!(stderr.contains("app.fc:6: a C function returned NULL where it was declared to return a string"), "{stderr}");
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
