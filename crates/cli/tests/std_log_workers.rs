//! std.log under `serve(routes, …)` with several workers (ADR 0063
//! sections 8 and 11, slice 4): lines from different workers never
//! interleave, and lines queued when the server is stopped are written.
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SERVER: &str = r#"import std.http.{Response, Route, get, text, serve}
import std.log

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type App(name: str)
type Never(id: int)

fn item(app: App, id: int) -> Response {
    padding = "a field long enough that a few hundred lines fill a pipe's atomic write many times over"
    log.info("item {id} {padding}", event: "item.shown")
    text(200, "item {id}")
}

fn routes() -> [Route[App, Never]] = [get("/items/{id}", item)]

fn open() -> App = App(name: "app")

fn never(e: Never) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve(routes(), open, never, port: at, workers: 4) catch _ => print("net")
}
"#;

fn build(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("server.fc"), SERVER).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(dir.join("server.fc")).arg("-o").arg(dir.join("server")).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
}

/// `n` requests pipelined on one connection, the last closing it, so a
/// worker answers them back to back without going idle; how many whole
/// answers came.
fn ask_many(port: u16, first: usize, n: usize) -> usize {
    let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return 0 };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut sent = String::new();
    for id in first..first + n {
        let close = if id + 1 == first + n { "connection: close\r\n" } else { "" };
        sent.push_str(&format!("GET /items/{id} HTTP/1.1\r\nhost: x\r\n{close}\r\n"));
    }
    if s.write_all(sent.as_bytes()).is_err() {
        return 0;
    }
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    (first..first + n).filter(|id| out.contains(&format!("item {id}"))).count()
}

#[test]
fn workers_write_whole_lines_and_flush_when_stopped() {
    let dir = std::env::temp_dir().join(format!("fastc-std-log-workers-{}", std::process::id()));
    build(&dir);
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(dir.join("server")).env_remove("FASTC_LOG").env("FASTC_LOG_FORMAT", "json")
        .env("PORT", port.to_string()).stderr(Stdio::piped()).spawn().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        stderr.read_to_string(&mut all).unwrap();
        all
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Eight clients keep the workers busy; the server is stopped while
    // they do, so workers have lines queued.
    let stop = Arc::new(AtomicBool::new(false));
    let answered = Arc::new(AtomicUsize::new(0));
    let clients: Vec<_> = (0..8).map(|c| {
        let (stop, answered) = (stop.clone(), answered.clone());
        std::thread::spawn(move || {
            let mut id = 1_000_000 + c * 10_000_000;
            while !stop.load(Ordering::Relaxed) {
                answered.fetch_add(ask_many(port, id, 100), Ordering::Relaxed);
                id += 100;
            }
        })
    }).collect();
    std::thread::sleep(Duration::from_millis(1500));
    let term = Command::new("kill").arg("-TERM").arg(child.id().to_string()).status().unwrap();
    assert!(term.success());
    std::thread::sleep(Duration::from_millis(300));
    stop.store(true, Ordering::Relaxed);
    for c in clients {
        c.join().unwrap();
    }
    let _ = child.wait();
    let all = reader.join().unwrap();

    let lines: Vec<&str> = all.lines().filter(|l| l.starts_with('{')).collect();
    for l in &lines {
        assert!(l.starts_with(r#"{"ts":""#) && l.ends_with('}') && l.matches(r#"{"ts":""#).count() == 1, "a line was cut or interleaved: {l}");
    }
    let count = |event: &str| lines.iter().filter(|l| l.contains(&format!(r#""event":"{event}""#))).count();
    let dropped: usize = lines.iter().filter_map(|l| l.split(r#""dropped":"#).nth(1))
        .map(|r| r.trim_end_matches('}').parse::<usize>().unwrap()).sum();
    let (shown, access) = (count("item.shown"), count("http.request"));
    let answered = answered.load(Ordering::Relaxed);
    assert!(answered > 100, "only {answered} requests were answered");
    // Both of a request's lines are queued before its answer is sent, so
    // each request a client saw answered has them written or counted,
    // the lines queued when the server was stopped among them.
    assert!(shown + access + dropped >= 2 * answered,
        "{shown} handler and {access} access lines, {dropped} dropped, for {answered} requests answered");
    let _ = std::fs::remove_dir_all(&dir);
}
