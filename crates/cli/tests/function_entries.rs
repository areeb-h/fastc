//! ADR 0008's stored entries, as built and run: a function value of a type
//! with five or more functions holds its entry beside its tag, and calls go
//! through it.
//!
//! No Fastc program can make a value whose tag or entry is wrong, so the
//! debug checks are shown on generated C changed before it is compiled (a
//! `CC` wrapper applies a sed script to the program's C file): a tag no
//! function has, an entry of another function, a NULL entry and the zero
//! value each stop the program with a message saying it is a compiler bug.
//! The rest are programs as written: a dispatch that can suspend keeps its
//! `switch`, a value is held across a resume point that is cancelled, one
//! type's value is captured by another's function, and a zero value's
//! entry is never called.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// A fresh directory for one case, with its own native cache, removed
/// when the case passes.
struct Dir(PathBuf);

impl std::ops::Deref for Dir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("fastc-function-entries-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `fastc args…` in `d`, its cache in `d`, with `CC` from `vars` or the
/// environment.
fn fastc(d: &Path, args: &[&str], vars: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc"))
        .current_dir(d).args(args)
        .env("FASTC_STRICT", "1").env("FASTC_CACHE", d.join("cache"))
        .env_remove("FASTC_FORCE_RESUMABLE").env_remove("FASTC_CANCEL_AT").env_remove("FASTC_CANCEL_SITE")
        .envs(vars.iter().copied())
        .output().unwrap()
}

/// Builds `source` in `d` (`--debug` or the release profile), with the
/// program's C file changed by `sed` (a script, or none) first.
fn build(d: &Path, source: &str, debug: bool, sed: Option<&str>) -> PathBuf {
    std::fs::write(d.join("app.fc"), source).unwrap();
    let mut vars = Vec::new();
    let cc = d.join("patching-cc");
    if let Some(script) = sed {
        std::fs::write(d.join("patch.sed"), script).unwrap();
        let real = std::env::var("CC").unwrap_or_else(|_| "cc".into());
        // Only the program's C (cache/c/…), not the runtime's.
        std::fs::write(&cc, format!("#!/bin/sh\nfor a in \"$@\"; do\n  case \"$a\" in\n    */cache/c/*.c) sed -i -f '{}' \"$a\" ;;\n  esac\ndone\nexec {real} \"$@\"\n",
            d.join("patch.sed").display())).unwrap();
        Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
        vars.push(("CC", cc.to_str().unwrap()));
    }
    let bin = d.join("app");
    let mut args = vec!["build", "app.fc", "-o", bin.to_str().unwrap()];
    if debug {
        args.push("--debug");
    }
    let out = fastc(d, &args, &vars);
    assert!(out.status.success(), "build failed:\n{}{}", text(&out.stdout), text(&out.stderr));
    bin
}

fn run(bin: &Path, vars: &[(&str, &str)]) -> Output {
    Command::new(bin).envs(vars.iter().copied()).output().unwrap()
}

/// Five functions of `fn(int) -> int` (entries) and four of
/// `fn(int, int) -> int` (a `switch`), each called once.
const PROGRAM: &str = "fn a(x: int) -> int = x + 1
fn b(x: int) -> int = x * 2
fn c(x: int) -> int = -x
fn d(x: int) -> int = x * x
fn main() {
    k = 7
    five: [fn(int) -> int] = [a, b, c, d, x => x + k]
    four: [fn(int, int) -> int] = [(x, y) => x + y, (x, y) => x - y, (x, y) => x * y, (x, y) => x + y + k]
    mut t = 0
    for f in five { t += f(3) }
    for g in four { t += g(3, 4) }
    print(t)
}
";

/// The program panicked, saying `message`, as a debug build's fc_panic does.
fn assert_panics(out: &Output, message: &str) {
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "stdout {:?}, stderr:\n{err}", text(&out.stdout));
    assert!(err.contains("panic at ") && err.contains(message) && err.contains("(this is a compiler bug)"), "{err}");
}

#[test]
fn the_program_as_written_runs() {
    let d = dir("unchanged");
    for debug in [true, false] {
        let out = run(&build(&d, PROGRAM, debug, None), &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "58\n");
    }
}

#[test]
fn a_tag_no_function_has_panics_in_debug_builds_and_traps_in_release() {
    // Through the entries' table, and through the four-function switch.
    let cases = [
        ("s/x.tag = 1u; x.call = (fcfn_entry_t)&fcfn_call0_v1_fn;/x.tag = 9u; x.call = (fcfn_entry_t)\\&fcfn_call0_v1_fn;/",
         "invalid function value tag 9 in fcfn_call0_fn"),
        ("s/fcfn1_t x = { 0 }; x.tag = 1u;/fcfn1_t x = { 0 }; x.tag = 200000u;/", "invalid function value tag 200000 in fcfn_call1_fn"),
    ];
    for (n, (sed, message)) in cases.iter().enumerate() {
        let d = dir(&format!("tag-{n}"));
        assert_panics(&run(&build(&d, PROGRAM, true, Some(sed)), &[]), message);
    }
    // Release: the switch's default traps rather than jump anywhere.
    let d = dir("tag-release");
    let out = run(&build(&d, PROGRAM, false, Some(cases[1].0)), &[]);
    assert!(out.status.code().is_none(), "killed by a signal: {:?}\n{}", out.status, text(&out.stderr));
}

#[test]
fn an_entry_of_another_function_panics_in_debug_builds() {
    let d = dir("mismatch");
    let sed = "s/x.tag = 1u; x.call = (fcfn_entry_t)&fcfn_call0_v1_fn;/x.tag = 1u; x.call = (fcfn_entry_t)\\&fcfn_call0_v0_fn;/";
    assert_panics(&run(&build(&d, PROGRAM, true, Some(sed)), &[]), "function value entry does not match its tag 1 in fcfn_call0_fn");
}

#[test]
fn a_null_entry_panics_in_debug_builds() {
    let d = dir("null");
    let sed = "s/x.tag = 1u; x.call = (fcfn_entry_t)&fcfn_call0_v1_fn;/x.tag = 1u; x.call = 0;/";
    assert_panics(&run(&build(&d, PROGRAM, true, Some(sed)), &[]), "function value with tag 1 has no entry in fcfn_call0_fn");
}

#[test]
fn calling_a_zero_value_panics() {
    // `a`'s constructor gives the type's zero value instead.
    let sed = "s/{ fcfn0_t x = { 0 }; x.tag = 0u; x.call = (fcfn_entry_t)&fcfn_call0_v0_fn; return x; }/{ return fcfn0_zero; }/";
    let d = dir("zero-debug");
    assert_panics(&run(&build(&d, PROGRAM, true, Some(sed)), &[]), "function value entry does not match its tag 0 in fcfn_call0_fn");
    // Release builds don't check, and reach the zero value's entry.
    let d = dir("zero-release");
    assert_panics(&run(&build(&d, PROGRAM, false, Some(sed)), &[]), "the zero value of a function type was called in fcfn0_zero_entry");
}

/// `gs`'s dispatch can suspend (`napper` sleeps), so its type keeps the
/// `switch`; `hold` keeps a `fs` value, which holds its entry, across a
/// sleep.
const SUSPENDING: &str = "import std.time

fn inc(x: int) -> int = x + 1
fn dbl(x: int) -> int = x * 2
fn neg(x: int) -> int = -x
fn sq(x: int) -> int = x * x

fn napper(s: str) -> int {
    x = s.count()
    time.sleep(time.milliseconds(1))
    return x + 1000
}

fn hold(i: int) -> int {
    k = i
    fs: [fn(int) -> int] = [inc, dbl, neg, sq, x => x + k]
    f = fs[i % 5]
    time.sleep(time.milliseconds(1))
    return f(10)
}

fn main() {
    gs: [fn(str) -> int] = [s => s.count(), s => 2, s => 3, s => 4, napper]
    for g in gs { print(g(\"a\")) }
    mut t = 0
    for i in 0..10 { t += hold(i) }
    print(t)
}
";

#[test]
fn a_dispatch_that_can_suspend_keeps_its_switch() {
    let d = dir("suspending-c");
    std::fs::write(d.join("app.fc"), SUSPENDING).unwrap();
    let out = fastc(&d, &["explain-c", "app.fc"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let c = text(&out.stdout);
    // `fs`'s type holds its entry, `gs`'s doesn't.
    assert!(c.contains("struct fcfn0_t_nat { uint32_t tag; fcfn_entry_t call;"), "{c}");
    assert!(c.contains("struct fcfn1_t_nat { uint32_t tag; };"), "{c}");
    assert!(c.contains("fcfn1_t fcfn1_zero = { 0 };"), "{c}");
    // Its dispatch is a stackless frame switching on the tag, trapping on
    // any other.
    let step = c.find("static int fcfn_call1_fn__step(void *fc_p) {").expect("a resumable dispatch");
    let step = &c[step..step + c[step..].find("\n}\n").unwrap()];
    assert!(step.contains("switch (fc_fr->f_0.tag) {") && step.contains("default: FC_FN_TAG_INVALID(__FILE__, 0, fc_fr->f_0.tag);"), "{step}");
    // Unwound, a resumable function returning a value gives its zero value.
    assert!(c.contains("!= FC_DONE) fc_f.ret = 0;") && !c.contains("memset(&fc_f.ret"), "{c}");
    for debug in [true, false] {
        let out = run(&build(&d, SUSPENDING, debug, None), &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "1\n2\n3\n4\n1001\n275\n");
    }
}

#[test]
fn a_value_held_across_a_cancelled_resume_point_is_released() {
    let d = dir("cancel");
    let bin = build(&d, SUSPENDING, true, None);
    let mut cancelled = 0;
    for at in 1..=64 {
        let n = at.to_string();
        let out = run(&bin, &[("FASTC_CANCEL_AT", n.as_str())]);
        let err = text(&out.stderr);
        // Nothing leaked, released twice or kept: the debug build's
        // sanitizers and leak tracker would say so.
        assert_eq!(out.status.code(), Some(0), "cancelled at {at}:\n{err}");
        if err.is_empty() {
            assert_eq!(text(&out.stdout), "1\n2\n3\n4\n1001\n275\n", "past the last suspension");
            break;
        }
        assert!(err.starts_with(&format!("fastc: cancelled the root task at suspension {at} (")) && err.lines().count() == 1, "{err}");
        cancelled += 1;
    }
    // `napper` once, then each `hold` (10) holding its value.
    assert_eq!(cancelled, 11);
}

#[test]
fn one_entry_type_captured_by_another() {
    let source = "type Box(name: str, f: fn(int) -> int)
type Choice = Has(b: Box) | Nothing
fn inc(x: int) -> int = x + 1
fn dbl(x: int) -> int = x * 2
fn neg(x: int) -> int = -x
fn sq(x: int) -> int = x * x
fn one(s: str) -> int = 1
fn two(s: str) -> int = 2
fn three(s: str) -> int = 3
fn four(s: str) -> int = 4
fn main() {
    k = 3
    fs: [fn(int) -> int] = [inc, dbl, neg, sq, x => x + k]
    f = fs[4]
    gs: [fn(str) -> int] = [one, two, three, four, s => f(s.count())]
    mut total = 0
    for g in gs {
        total += g(\"ab\")
    }
    b = Box(name: \"b\", f: fs[1])
    c: Choice = Has(b: b)
    match c {
        Has(bx) => print(total + bx.f(1))
        Nothing => print(0)
    }
}
";
    let d = dir("captured");
    for debug in [true, false] {
        let out = run(&build(&d, source, debug, None), &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "17\n");
    }
}

#[test]
fn programs_never_call_a_zero_values_entry() {
    // Every golden using function values with entries, in a debug build:
    // a call reaching the zero entry or a bad entry would panic.
    let d = dir("goldens");
    for name in ["fn_values_entries", "fn_values", "failing_fn_values", "lambdas"] {
        let path = root().join(format!("tests/golden/{name}.fc"));
        let source = std::fs::read_to_string(&path).unwrap();
        let want = std::fs::read_to_string(root().join(format!("tests/golden/{name}.out"))).unwrap();
        let out = run(&build(&d, &source, true, None), &[]);
        assert!(out.status.success(), "{name}: {}", text(&out.stderr));
        assert_eq!(text(&out.stdout), want, "{name}");
    }
}
