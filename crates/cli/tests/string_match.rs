//! Observable behaviour, borrow rejection, and source-located slice failures.
use std::{path::Path, process::{Command, Output}};
fn run(path: &Path, mode: &str, debug: bool, operation: &str) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.arg(operation);
    if debug { cmd.arg("--debug"); }
    cmd.arg(path);
    if mode == "default" { cmd.env_remove("FASTC_STRING_MATCH"); }
    else { cmd.env("FASTC_STRING_MATCH", mode); }
    cmd.env("FASTC_OWNERSHIP_TRANSFER", "0")
        .env("FASTC_PIPELINE_LAYOUT", "0").env("FASTC_SYMBOLIC", "0")
        .env("FASTC_STRICT", "1").env("FASTC_CACHE", path.parent().unwrap().join("cache"))
        .output().unwrap()
}
const CLASSIFIER: &str = r#"
fn classify(s: str) -> int = match s {
    "" => 7
    "a" => 1
    "bb" => 2
    "é" => 3
    "a\0b" => 4
    _ => -9
}
fn forward(s: str) -> int = classify(s)
fn forward_again(s: str) -> int = forward(s)
fn wrapper(s: str, lo: int, hi: int) -> int = forward_again(s[lo..hi])
fn direct(s: str, lo: int, hi: int) -> int = match s[lo..hi] {
    "é" => 33
    _ => 99
}
# Returning a matched string must keep its owned slice.
fn escape(s: str) -> str = match s {
    "a" => "yes"
    x => x
}
# Effectful guard/body must keep the ordered canonical path.
fn check_guard() -> bool {
print("guard")
return true
}
fn guard(s: str) -> int = match s {
    "a" if check_guard() => 42
    _ => 0
}
fn make() -> str {
print("source")
return "bb"
}
fn hi() -> int {
print("bound")
return 2
}
"#;

#[test]
fn literal_match_and_views_preserve_values_and_failure_order() {
    let dir = std::env::temp_dir().join(format!("fastc-string-match-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("match.fc");
    let source = format!(r#"{CLASSIFIER}
fn main() {{
    for s in ["", "a", "bb", "é", "a\0b", "unknown"] {{ print(wrapper(s, 0, s.byte_count())) }}
    print(direct("xéy", 1, 3), escape("xéy"[1..3]), guard("a"))
    print(classify(make()[0..hi()]))
    mut mutable = "abb"
    print(classify(mutable[0..1]))
    mutable.push("c")
    print(mutable)
}}
"#);
    std::fs::write(&file, source).unwrap();
    // Also checks source/bound evaluation order before the outer print.
    let expected = "7\n1\n2\n3\n4\n-9\nguard\n33 é 42\nsource\nbound\n2\n1\nabbc\n".as_bytes();
    for debug in [false, true] {
        for mode in ["0", "1", "default"] {
            let out = run(&file, mode, debug, "run");
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(out.stdout, expected, "mode={mode} debug={debug}");
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        }
    }
    let emitted = run(&file, "1", false, "explain-c");
    let default = run(&file, "default", false, "explain-c");
    assert!(default.status.success());
    assert_eq!(default.stdout, emitted.stdout);
    let c = String::from_utf8(emitted.stdout).unwrap();
    assert!(c.contains("fc_str_slice_view("));
    assert!(c.contains("fc_str_slice("), "escaping/effectful/mutable paths still copy");

    // Both modes must fail at the same source location, with the same preceding
    // output and exact panic text. Include validation of both endpoints and order.
    for (lo, hi) in [(-1, 3), (0, 5), (3, 1), (2, 3), (1, 2), (-1, 5)] {
        std::fs::write(&file, format!("{CLASSIFIER}\nfn main() {{\nprint(\"before\")\nprint(wrapper(\"xéy\", {lo}, {hi}))\n}}\n")).unwrap();
        for debug in [false, true] {
            let off = run(&file, "0", debug, "run");
            let on = run(&file, "1", debug, "run");
            assert_eq!(off.status.code(), Some(101));
            assert_eq!(on.status.code(), off.status.code());
            assert_eq!(on.stdout, b"before\n");
            assert_eq!(on.stdout, off.stdout);
            assert_eq!(on.stderr, off.stderr, "lo={lo} hi={hi}");
        }
    }
    assert_eq!(run(&file, "bad", false, "explain-c").status.code(), Some(2));
    std::fs::remove_dir_all(dir).unwrap();
}
