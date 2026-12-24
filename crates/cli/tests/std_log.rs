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

const COUNTED: &str = r#"import std.log

type Order(id: int, total: float, owner: str)

fn main() {
    o = Order(id: 42, total: 19.5, owner: "ann \"a\"")
    name = ["an", "n"].join("")
    paid = true
    for i in 0..N {
        log.info("order {o.id} {o.total} for {name} {paid} {i} {o}", event: "order.placed")
        log.debug("skipped {i} {o}")
    }
    print("done")
}
"#;

/// The runtime's allocator calls running COUNTED with `n` iterations,
/// and the event lines it wrote.
fn allocator_calls(dir: &Path, n: usize, log: &str) -> (usize, usize) {
    let src = dir.join(format!("counted{n}.fc"));
    std::fs::write(&src, COUNTED.replace("0..N", &format!("0..{n}"))).unwrap();
    let cc = dir.join("work-cc");
    std::fs::write(&cc, "#!/bin/sh\nexec cc -DFC_RESEARCH_ALLOC_WORK \"$@\"\n").unwrap();
    std::process::Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
    let bin = dir.join(format!("counted{n}"));
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").env("CC", &cc)
        .arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    // std.log drops a line rather than wait for a slow reader, so the
    // lines go to a file, which never pushes back, not to a pipe this
    // process may read late on a loaded machine.
    let errors = dir.join(format!("counted{n}-{log}.err"));
    let status = Command::new(&bin).env("FASTC_LOG", log).env("FASTC_LOG_FORMAT", "json")
        .stdout(std::process::Stdio::null()).stderr(std::fs::File::create(&errors).unwrap()).status().unwrap();
    assert!(status.success(), "exit {status:?}");
    let stderr = std::fs::read_to_string(&errors).unwrap();
    let calls = stderr.lines().find_map(|l| l.strip_prefix("alloc_work calls=")).map(|r| r.split(' ').next().unwrap().parse().unwrap())
        .expect("the runtime reports its allocator calls");
    assert!(calls > 0, "the program's own `join` allocates, so the count is live");
    (calls, stderr.lines().filter(|l| l.contains("order.placed")).count())
}

/// Section 12: an enabled call allocates nothing beyond the worker's
/// buffer, and a disabled one nothing, so the allocator is called as
/// often for 100 events as for 1000. The program's one `join` keeps the
/// count above zero, so a broken counter can't pass.
#[test]
fn logging_allocates_nothing_per_event() {
    let dir = std::env::temp_dir().join(format!("fastc-std-log-alloc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (few, few_lines) = allocator_calls(&dir, 100, "info");
    let (many, many_lines) = allocator_calls(&dir, 1000, "info");
    assert_eq!((few_lines, many_lines), (100, 1000), "every event is written");
    assert_eq!(few, many, "allocator calls grew with the number of events written");
    let (off_few, _) = allocator_calls(&dir, 100, "off");
    let (off_many, lines) = allocator_calls(&dir, 1000, "off");
    assert_eq!(lines, 0);
    assert_eq!(off_few, off_many, "allocator calls grew with the number of calls skipped");
    assert_eq!(off_few + 2, few, "a program writing no lines allocates no buffers: the queue and the formatter's are the only two");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Section 11: a pipe nobody reads can't stall the program; lines that
/// don't fit are dropped whole. A file takes every line.
#[test]
fn a_full_pipe_drops_whole_lines_and_a_file_takes_all() {
    use std::process::Stdio;
    let dir = std::env::temp_dir().join(format!("fastc-std-log-sink-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("flood.fc");
    std::fs::write(&src, "import std.log\n\nfn main() {\n    for i in 0..20000 {\n        log.warn(\"flooding the sink with event number {i} of twenty thousand, padded so lines are long\")\n    }\n    print(\"done\")\n}\n").unwrap();
    let bin = dir.join("flood");
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let mut child = Command::new(&bin).env("FASTC_LOG_FORMAT", "json").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        assert!(std::time::Instant::now() < deadline, "a full pipe stalled the program");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n");
    let got = String::from_utf8_lossy(&out.stderr);
    let lines: Vec<&str> = got.lines().collect();
    assert!(!lines.is_empty() && lines.len() < 20000, "{} lines came through a pipe nobody read", lines.len());
    assert!(lines.iter().all(|l| l.starts_with('{') && l.ends_with('}')), "a line was cut");

    let file = std::fs::File::create(dir.join("log.txt")).unwrap();
    let out = Command::new(&bin).env("FASTC_LOG_FORMAT", "json").stderr(file).output().unwrap();
    assert!(out.status.success());
    let all = std::fs::read_to_string(dir.join("log.txt")).unwrap();
    assert_eq!(all.lines().count(), 20000);
    assert!(all.lines().last().unwrap().contains("number 19999 "));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Section 11: lines dropped while nobody read are counted on the next
/// line that gets through, so every line is either written or counted.
#[test]
fn dropped_lines_are_counted_on_the_next_one_written() {
    use std::io::Read;
    use std::process::Stdio;
    let dir = std::env::temp_dir().join(format!("fastc-std-log-dropped-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("late.fc");
    std::fs::write(&src, "import std.log\n\nfn main() {\n    for i in 0..20000 {\n        log.warn(\"flooding the sink with event number {i}, padded so the lines are long\")\n    }\n    mut x = 0\n    for i in 0..400000000 {\n        x = (x + i) % 1000003\n    }\n    log.warn(\"finished with {x}\", event: \"late\")\n}\n").unwrap();
    let bin = dir.join("late");
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let mut child = Command::new(&bin).env("FASTC_LOG_FORMAT", "json").stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let mut got = String::new();
    child.stderr.take().unwrap().read_to_string(&mut got).unwrap();
    assert!(child.wait().unwrap().success());
    let lines: Vec<&str> = got.lines().collect();
    let late = lines.last().expect("lines");
    assert!(late.contains(r#""event":"late""#), "the last line is written at exit: {late}");
    let dropped: usize = late.split(r#""dropped":"#).nth(1).map_or(0, |r| r.trim_end_matches('}').parse().unwrap());
    assert_eq!(lines.len() - 1 + dropped, 20000, "each line is written or counted");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The route's label is copied into the request's context, at most 255
/// bytes, cut before a character that doesn't fit whole.
#[test]
fn a_long_route_label_is_copied_and_cut_at_a_character() {
    use std::io::{Read, Write};
    use std::process::Stdio;
    let dir = std::env::temp_dir().join(format!("fastc-std-log-route-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let segment = "a".repeat(248);
    let source = r#"import std.http.{Response, get, text, serve}
import std.log

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Db(name: str)
type Missing(id: int)

fn long(db: Db) -> Response fails Missing {
    if db.name == "" {
        fail Missing(id: 0)
    }
    log.info("long route", event: "long.shown")
    text(200, "ok")
}

fn open() -> Db = Db(name: "app")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve([get("/SEGMENT/é", long)], open, (e: Missing) => text(404, "no {e.id}"), port: at, workers: 1) catch _ => print("net")
}
"#.replace("SEGMENT", &segment);
    std::fs::write(dir.join("server.fc"), source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(dir.join("server.fc")).arg("-o").arg(dir.join("server")).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(dir.join("server")).env_remove("FASTC_LOG").env("FASTC_LOG_FORMAT", "json")
        .env("PORT", port.to_string()).stderr(Stdio::piped()).spawn().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(std::time::Instant::now() < deadline, "the server never listened");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    write!(s, "GET /{segment}/é HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").unwrap();
    let mut answer = String::new();
    let _ = s.read_to_string(&mut answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    std::thread::sleep(std::time::Duration::from_millis(300));
    let _ = child.kill();
    let out = child.wait_with_output().unwrap();
    let lines = String::from_utf8(out.stderr).expect("the log is UTF-8");
    let routes: Vec<_> = lines.lines().filter(|l| l.contains("long.shown") || l.contains("http.request"))
        .map(|l| value(l, "route").unwrap_or("").to_string()).collect();
    // "GET /" and the 248 bytes are 253; `/` makes 254 and `é` would end at 256.
    let want = format!("GET /{segment}/");
    assert_eq!(routes, vec![want.clone(), want], "{lines}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn line_separators_and_direction_controls_are_escaped() {
    let dir = std::env::temp_dir().join(format!("fastc-std-log-unicode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Escaped: C1 controls (NEL, CSI), U+2028, U+2029, bidirectional
    // marks, embeddings, overrides and isolates. Kept: other letters,
    // punctuation and arrows, whose UTF-8 starts with the same bytes.
    // Written with Fastc's `\u{…}` escapes: the controls aren't allowed raw
    // in source.
    let note = r"a\u{85}b\u{9b}c\u{2028}d\u{2029}e\u{202e}f\u{202a}g\u{2066}h\u{2069}i\u{200e}j\u{200f}k\u{61c}l é\u{201c}\u{2192}\u{2070}\u{600}";
    std::fs::write(dir.join("shop.fc"), format!("import std.log\n\nfn main() {{\n    note = \"{note}\"\n    log.warn(\"saw {{note}}\")\n    print(\"done\")\n}}\n")).unwrap();
    let escaped = r"a\u0085b\u009bc\u2028d\u2029e\u202ef\u202ag\u2066h\u2069i\u200ej\u200fk\u061cl é\u{201c}\u{2192}\u{2070}\u{600}"
        .replace(r"\u{201c}", "\u{201c}")
        .replace(r"\u{2192}", "\u{2192}")
        .replace(r"\u{2070}", "\u{2070}")
        .replace(r"\u{600}", "\u{600}");

    let json = run(&dir, &[("FASTC_LOG_FORMAT", "json")]);
    assert_eq!(json, [format!(r#"{{"ts":"T","level":"warn","event":"saw {{note}}","msg":"saw {escaped}","module":"shop","at":"shop.fc:5","fields":{{"note":"{escaped}"}}}}"#)]);
    let text = run(&dir, &[("FASTC_LOG_FORMAT", "text")]);
    assert_eq!(text, [format!(r#"T WARN  shop  saw {escaped}  note="{escaped}""#)]);
    let _ = std::fs::remove_dir_all(&dir);
}
