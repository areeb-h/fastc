//! std.log (ADR 0063 slice 1): each event is one line on stderr, JSON
//! or text, filtered by FASTC_LOG, with values escaped and cut to the
//! limits.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = r#"import std.log

type Order(id: int, total: float)

fn main() {
    o = Order(id: 42, total: 19.5)
    note = "line one\nsaid \"hi\""
    ratio = 1.0 / 0.0
    paid = true
    big = ["é"].repeat(1500).join("")
    log.debug("checking {o.id}")
    log.info("placed {o.id} for {o.total}", event: "order.placed")
    log.warn("note {note} ratio {ratio} paid {paid}")
    log.error("huge {big}", event: "order.huge")
    a = big
    b = big
    c = big
    d = big
    log.error("wide", event: "order.wide")
    log.error("wide {a} {b} {c} {d}", event: "order.wider")
    print("done")
}
"#;

/// Stderr of the program run with `env`, each line without its time.
fn run(dir: &Path, env: &[(&str, &str)]) -> Vec<String> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.env_remove("FASTC_LOG").env_remove("FASTC_LOG_FORMAT").env_remove("FASTC_STRICT");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.arg("run").arg(dir.join("shop.fc")).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    stderr.lines().map(untimed).collect()
}

/// A line with its time replaced by `T`, after checking its shape:
/// `{"ts":"2026-12-13T10:15:02.123456Z",…` or `10:15:02.123 …`.
fn untimed(line: &str) -> String {
    let digits = |s: &str, shape: &str| s.len() == shape.len() && s.chars().zip(shape.chars()).all(|(c, p)| if p == 'd' { c.is_ascii_digit() } else { c == p });
    if let Some(rest) = line.strip_prefix("{\"ts\":\"") {
        let (ts, rest) = rest.split_at(27);
        assert!(digits(ts, "dddd-dd-ddTdd:dd:dd.ddddddZ"), "{line}");
        format!("{{\"ts\":\"T{rest}")
    } else if line.len() > 13 && digits(&line[..13], "dd:dd:dd.ddd ") {
        format!("T {}", &line[13..])
    } else {
        line.to_string()
    }
}

#[test]
fn events_are_lines_on_stderr() {
    let dir = std::env::temp_dir().join(format!("fastc-std-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("shop.fc"), PROGRAM).unwrap();
    // 2048 bytes at most: 1024 two-byte letters alone, or 1021 after a
    // five-byte prefix, cut before the letter that would cross the limit.
    let cut = "é".repeat(1024);
    let after = "é".repeat(1021);

    let json = run(&dir, &[("FASTC_LOG_FORMAT", "json")]);
    assert_eq!(json, [
        r#"{"ts":"T","level":"info","event":"order.placed","msg":"placed 42 for 19.5","module":"shop","at":"shop.fc:12","fields":{"o.id":42,"o.total":19.5}}"#.to_string(),
        r#"{"ts":"T","level":"warn","event":"note {note} ratio {ratio} paid {paid}","msg":"note line one\u000asaid \"hi\" ratio inf paid true","module":"shop","at":"shop.fc:13","fields":{"note":"line one\u000asaid \"hi\"","ratio":"inf","paid":true}}"#.to_string(),
        format!(r#"{{"ts":"T","level":"error","event":"order.huge","msg":"huge {after}","module":"shop","at":"shop.fc:14","fields":{{"big":"{cut}"}},"truncated":true}}"#),
        r#"{"ts":"T","level":"error","event":"order.wide","msg":"wide","module":"shop","at":"shop.fc:19","fields":{}}"#.to_string(),
        format!(r#"{{"ts":"T","level":"error","event":"order.wider","msg":"wide {after}","module":"shop","at":"shop.fc:20","fields":{{}},"truncated":true}}"#),
    ]);

    let text = run(&dir, &[("FASTC_LOG_FORMAT", "text"), ("FASTC_LOG", "error,shop=debug")]);
    assert_eq!(text[..3], [
        "T DEBUG shop  checking 42  o.id=42",
        "T INFO  shop  placed 42 for 19.5  o.id=42 o.total=19.5",
        r#"T WARN  shop  note line one\u000asaid "hi" ratio inf paid true  note="line one\u000asaid \"hi\"" ratio="inf" paid=true"#,
    ]);
    assert_eq!(text.len(), 6);

    let quiet = run(&dir, &[("FASTC_LOG", "off,nothing=debug,loud")]);
    assert_eq!(quiet, ["fastc.log: ignoring `loud` in FASTC_LOG: write a level (debug, info, warn, error, off), or module=level"]);
    let _ = std::fs::remove_dir_all(&dir);
}
