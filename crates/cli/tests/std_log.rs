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

const SERVER: &str = r#"import std.http.{Response, get, text, problem, serve}
import std.log

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Db(name: str)
type Missing(id: int)

fn show(db: Db, id: int) -> Response fails Missing {
    if id == 0 {
        fail Missing(id: id)
    }
    log.info("showing {id}", event: "order.shown")
    text(200, "order {id}")
}

fn boom(db: Db) -> Response {
    panic("broken on purpose")
    text(500, "")
}

fn open() -> Db = Db(name: "app")

fn missing(e: Missing) -> Response = problem(404, "No order {e.id}")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve([get("/orders/{id}", show), get("/boom", boom)], open, missing, port: at, workers: 1) catch _ => print("net")
}
"#;

/// Sends one request and reads the whole answer.
fn ask(port: u16, path: &str, extra: &str) -> String {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    write!(s, "GET {path}?secret=q HTTP/1.1\r\nhost: x\r\n{extra}connection: close\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}

/// The value of `"key":"…"` in a JSON line.
fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let at = line.find(&format!("\"{key}\":\""))? + key.len() + 4;
    Some(&line[at..at + line[at..].find('"')?])
}

/// Runs the server with `env`, makes the requests and returns the
/// answers to the first three and the lines on stderr.
fn serve_with(dir: &Path, env: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    use std::process::Stdio;
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut cmd = Command::new(dir.join("server"));
    cmd.env_remove("FASTC_LOG").env("FASTC_LOG_FORMAT", "json").env("PORT", port.to_string()).stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(std::time::Instant::now() < deadline, "the server never listened");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let answers = vec![
        ask(port, "/orders/7", ""),
        ask(port, "/orders/0", "traceparent: 00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01\r\n"),
        ask(port, "/nope/123", ""),
    ];
    ask(port, "/boom", "");
    std::thread::sleep(std::time::Duration::from_millis(300));
    let _ = child.kill();
    let out = child.wait_with_output().unwrap();
    (answers, String::from_utf8_lossy(&out.stderr).lines().map(str::to_string).collect())
}

#[test]
fn requests_carry_their_context_and_are_logged_without_paths() {
    let dir = std::env::temp_dir().join(format!("fastc-std-log-server-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("server.fc"), SERVER).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(dir.join("server.fc")).arg("-o").arg(dir.join("server")).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let (answers, lines) = serve_with(&dir, &[]);
    let all = lines.join("\n");
    let event = |name: &str| lines.iter().filter(|l| value(l, "event") == Some(name)).cloned().collect::<Vec<_>>();
    assert!(!all.contains("/orders/7") && !all.contains("/nope") && !all.contains("secret=q"), "a path or query was logged:\n{all}");

    let shown = event("order.shown");
    let access = event("http.request");
    assert_eq!((shown.len(), access.len()), (1, 3), "{all}");
    let id = value(&shown[0], "request_id").unwrap();
    assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    assert_eq!(value(&access[0], "request_id"), Some(id), "the access log shares the handler's context");
    assert_eq!(value(&shown[0], "route"), Some("GET /orders/{id}"));
    assert!(access[0].contains(r#""fields":{"status":200,"duration_us":"#), "{}", access[0]);
    assert!(access[0].contains(r#","bytes":7}}"#), "{}", access[0]);

    assert_eq!(value(&access[1], "trace_id"), Some("4bf92f3577b34da6a3ce929d0e0e4736"));
    assert_eq!(value(&access[1], "parent_span_id"), Some("00f067aa0ba902b7"));
    let quoted = value(&access[1], "request_id").unwrap();
    assert!(answers[1].contains(&format!(r#""request_id":"{quoted}""#)), "the problem carries the request ID: {}", answers[1]);
    assert_ne!(value(&access[0], "trace_id"), value(&access[2], "trace_id"), "a request without traceparent gets its own trace");
    assert_eq!(value(&access[2], "route"), Some("unmatched"));

    let panics = event("panic");
    assert_eq!(panics.len(), 1, "{all}");
    assert_eq!(value(&panics[0], "level"), Some("error"));
    assert_eq!(value(&panics[0], "msg"), Some("broken on purpose"));
    assert_eq!(value(&panics[0], "route"), Some("GET /boom"));
    assert_eq!(value(&panics[0], "at"), Some("server.fc:20"));

    let (_, quiet) = serve_with(&dir, &[("FASTC_LOG", "std.http=warn")]);
    assert!(!quiet.iter().any(|l| l.contains("http.request")), "std.http=warn turns the access log off: {quiet:?}");
    assert!(quiet.iter().any(|l| l.contains("order.shown")));
    let _ = std::fs::remove_dir_all(&dir);
}
