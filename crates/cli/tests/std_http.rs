//! std.http (ADR 0046) as a real server: `curl`, keep-alive, many clients
//! at once, and a slow client closed by the timeout while others are
//! served.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = r#"import std.http.{Request, Response, header, text, serve}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn app(r: Request) -> Response = match r.path {
    "/hello" => text(200, "hi {header(r, "host") catch "?"}")
    "/echo" => Response(status: 201, headers: [("x-echo", "yes")], body: r.body)
    _ => text(404, "nothing at {r.path}")
}

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, app) catch e => panic("serve: {e}")
}
"#;

/// The server, killed when dropped.
struct Server {
    child: Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(name: &str) -> Server {
    start_source(name, APP)
}

/// Builds and runs `source` in its own folder, which is its working
/// directory.
fn start_source(name: &str, source: &str) -> Server {
    start_with(name, source, false)
}

/// As `start_source`, with its log lines, as JSON, on a pipe when `logged`.
fn start_with(name: &str, source: &str, logged: bool) -> Server {
    let dir = std::env::temp_dir().join(format!("fastc-std-http-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, bin) = (dir.join("app.fc"), dir.join("app"));
    std::fs::write(&src, source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut cmd = Command::new(&bin);
    cmd.current_dir(&dir).env("PORT", port.to_string()).stdout(Stdio::null());
    if logged {
        cmd.env_remove("FASTC_LOG").env("FASTC_LOG_FORMAT", "json").stderr(Stdio::piped());
    }
    let child = cmd.spawn().unwrap();
    let server = Server { child, port, dir };
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    server
}

/// Sends `request` raw and reads until the server closes.
fn exchange(port: u16, request: &[u8]) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(request).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn curl(args: &[&str]) -> Option<String> {
    let out = Command::new("curl").args(["-sS", "--max-time", "5"]).args(args).output().ok()?;
    assert!(out.status.success(), "curl {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    Some(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn curl_gets_posts_and_reuses_the_connection() {
    let server = start("curl");
    let base = format!("http://127.0.0.1:{}", server.port);
    let Some(hello) = curl(&[&format!("{base}/hello")]) else {
        eprintln!("skipped: curl isn't installed");
        return;
    };
    assert_eq!(hello, format!("hi 127.0.0.1:{}", server.port));
    assert_eq!(curl(&["-d", "ping", &format!("{base}/echo")]).unwrap(), "ping");
    let head = curl(&["-I", &format!("{base}/hello")]).unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains("content-length: "), "{head}");
    let date = head.lines().find_map(|l| l.strip_prefix("date: ")).expect("a date header");
    assert!(date.len() == 29 && date.ends_with(" GMT") && date.as_bytes()[3] == b',', "{date}");
    let both = curl(&["-v", &format!("{base}/hello"), &format!("{base}/missing")]).unwrap();
    assert!(both.contains("nothing at /missing"), "{both}");
    assert!(both.contains("Re-using existing connection") || both.contains("Reusing existing"), "{both}");
}

#[test]
fn many_clients_at_once_are_all_answered() {
    let server = start("many");
    let port = server.port;
    let clients: Vec<_> = (0..32).map(|i| std::thread::spawn(move || {
        exchange(port, format!("GET /hello HTTP/1.1\r\nHost: c{i}\r\nConnection: close\r\n\r\n").as_bytes())
    })).collect();
    for (i, c) in clients.into_iter().enumerate() {
        let out = c.join().unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with(&format!("hi c{i}")), "{out}");
    }
}

/// Several `Connection` headers are one list (RFC 9110, section 5.3):
/// `close` in any of them ends the connection after the answer.
#[test]
fn close_in_any_connection_header_closes() {
    let server = start("close-list");
    for headers in ["Connection: x-note\r\nConnection: close", "Connection: keep-alive\r\nconnection: x, Close"] {
        // `exchange` reads until the server closes: the second request
        // isn't answered.
        let one = "GET /hello HTTP/1.1\r\nHost: a\r\n";
        let out = exchange(server.port, format!("{one}{headers}\r\n\r\n{one}\r\n").as_bytes());
        assert_eq!(out.matches("HTTP/1.1 200 OK\r\n").count(), 1, "{out}");
        assert!(out.contains("connection: close"), "{out}");
    }
}

/// An HTTP/1.0 client keeps a connection only when the answer says so
/// (RFC 9112, section 9.3): without the header, `ab -k` waited for a
/// close that never came. One that doesn't ask has its connection closed.
#[test]
fn http10_keep_alive_is_confirmed_and_otherwise_closed() {
    let server = start("http10");
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    for i in 0..3 {
        s.write_all(format!("GET /hello HTTP/1.0\r\nHost: k{i}\r\nConnection: Keep-Alive\r\n\r\n").as_bytes()).unwrap();
        let want = format!("hi k{i}");
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while !String::from_utf8_lossy(&out).ends_with(&want) {
            let n = s.read(&mut buf).expect("the answer never arrived");
            assert!(n > 0, "closed after {i} answers: {}", String::from_utf8_lossy(&out));
            out.extend_from_slice(&buf[..n]);
        }
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("connection: keep-alive\r\n") && !out.contains("connection: close"), "{out}");
    }
    let out = exchange(server.port, b"GET /hello HTTP/1.0\r\nHost: h\r\n\r\n");
    assert!(out.contains("connection: close\r\n") && out.ends_with("hi h"), "{out}");
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: h\r\nConnection: close\r\n\r\n");
    assert!(!out.contains("keep-alive"), "{out}");
}

#[test]
fn broken_and_oversized_requests_are_refused_and_closed() {
    let server = start("refused");
    let out = exchange(server.port, b"POST /echo HTTP/1.1\r\nHost: a\r\nContent-Length: 2000000\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 413 Content Too Large\r\n") && out.contains("connection: close"), "{out}");
    let out = exchange(server.port, b"GET / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 501 Not Implemented\r\n"), "{out}");
}

/// Partial requests on many connections are held only up to the worker's
/// buffer budget (64 MiB): past it, a connection with more to send is
/// answered 503 and closed, and the server keeps answering others.
#[test]
fn partial_requests_on_many_connections_stay_within_the_buffer_budget() {
    let server = start("budget");
    let body = vec![b'a'; 1_000_000];
    let mut held = Vec::new();
    for _ in 0..150 {
        let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        let _ = s.write_all(b"POST /echo HTTP/1.1\r\nHost: b\r\nContent-Length: 1048000\r\n\r\n");
        let _ = s.write_all(&body);
        held.push(s);
    }
    // A new client is answered: served, or told to come back while the
    // budget is full.
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: still\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi still") || out.starts_with("HTTP/1.1 503 Service Unavailable\r\n"), "{out}");
    let status = std::fs::read_to_string(format!("/proc/{}/status", server.child.id())).unwrap_or_default();
    if let Some(kb) = status.lines().find_map(|l| l.strip_prefix("VmRSS:")) {
        let kb: u64 = kb.trim().trim_end_matches(" kB").trim().parse().unwrap();
        // The worker holds at most its 64 MiB budget for them all.
        assert!(kb < 128 * 1024, "the server holds {kb} kB");
    }
    let mut busy = 0;
    for s in &mut held {
        s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let mut buf = [0u8; 32];
        if matches!(s.read(&mut buf), Ok(n) if buf[..n].starts_with(b"HTTP/1.1 503")) {
            busy += 1;
        }
    }
    assert!(busy > 0, "no connection was told the server is busy");
}

/// While more than half the buffer budget is held, partial requests that
/// stop arriving are dropped within seconds, and a new client is served.
#[test]
fn stalled_large_requests_give_up_the_buffer_budget_when_it_is_needed() {
    let server = start("pressed");
    let body = vec![b'a'; 1_000_000];
    let mut held = Vec::new();
    for _ in 0..150 {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", server.port)) else { continue };
        let _ = s.write_all(b"POST /echo HTTP/1.1\r\nHost: b\r\nContent-Length: 1048000\r\n\r\n");
        let _ = s.write_all(&body);
        held.push(s);
    }
    // They send nothing more; well before the usual 10 s, enough of them
    // are closed to leave room.
    std::thread::sleep(Duration::from_millis(4000));
    let large = [b"POST /echo HTTP/1.1\r\nHost: n\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n".as_slice(), &[b'z'; 1_000_000]].concat();
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = s.write_all(&large);
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 201 Created\r\n") && out.ends_with("zzzz"), "{}", &out[..out.len().min(200)]);
}

/// While more than half the buffer budget is held, a connection whose
/// answers its peer hasn't read yet, with more of its requests waiting
/// behind them, is not taken for a slow sender: it is answered in full.
#[test]
fn a_connection_with_answers_to_read_is_kept_while_the_budget_is_mostly_held() {
    let server = start("pressed-reader");
    let part = vec![b'a'; 900_000];
    let mut uploads = Vec::new();
    for _ in 0..40 {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", server.port)) else { continue };
        let _ = s.write_all(b"POST /echo HTTP/1.1\r\nHost: u\r\nContent-Length: 1000000\r\n\r\n");
        let _ = s.write_all(&part);
        uploads.push(s);
    }
    let body = vec![b'z'; 1_000_000];
    let mut all = Vec::new();
    for _ in 0..6 {
        all.extend_from_slice(b"POST /echo HTTP/1.1\r\nHost: p\r\nContent-Length: 1000000\r\n\r\n");
        all.extend_from_slice(&body);
    }
    all.extend_from_slice(b"GET /hello HTTP/1.1\r\nHost: next\r\nConnection: close\r\n\r\n");
    let mut c = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    let writer = { let mut w = c.try_clone().unwrap(); std::thread::spawn(move || w.write_all(&all)) };
    // The uploads keep arriving, a byte each 250 ms, while the client
    // reads nothing for 3 s.
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(250));
        for s in &mut uploads {
            let _ = s.write_all(b"a");
        }
    }
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out);
    writer.join().unwrap().unwrap();
    let out = String::from_utf8_lossy(&out);
    let answers = out.matches("HTTP/1.1 201 Created\r\n").count();
    let tail = out[out.len().saturating_sub(200)..].replace('z', "");
    assert_eq!(answers, 6, "{} bytes, ending {tail}", out.len());
    assert!(out.ends_with("hi next"), "{}", &out[out.len().saturating_sub(200)..]);
}

/// `APP` with `/big`, a 16 MB or 30 MB answer, and `/work`, which keeps
/// the worker busy for a moment.
fn large_answers_app() -> String {
    APP.replace(r#""/echo" =>"#, r#""/big" => Response(status: 200, body: [(0).to(byte)].repeat(16000000))
    "/bigger" => Response(status: 200, body: [(0).to(byte)].repeat(30000000))
    "/work" => text(200, "{work(40000000)}")
    "/echo" =>"#).replace("fn main()", "fn work(n: int) -> int {\n    mut t = 0\n    for i in 0..n {\n        t = (t + i) % 1000003\n    }\n    t\n}\n\nfn main()")
}

fn rss_kb(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    kb.trim().trim_end_matches(" kB").trim().parse().ok()
}

/// Answers to pipelined requests left for a later turn count against the
/// worker's buffer budget like the others: past it, such a request is
/// answered 503 in its place and its connection closes, and the server
/// goes on answering new clients.
#[test]
fn later_pipelined_answers_stay_within_the_buffer_budget() {
    let server = start_source("pipelined-budget", &large_answers_app());
    let mut conns: Vec<TcpStream> = (0..40).filter_map(|_| TcpStream::connect(("127.0.0.1", server.port)).ok()).collect();
    std::thread::sleep(Duration::from_millis(200));
    // While the worker is busy, every connection's requests arrive, to be
    // read together: 64 small ones, then one with a large answer.
    let mut busy = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    busy.write_all(b"GET /work HTTP/1.1\r\nHost: w\r\n\r\n").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let mut payload = b"GET /hello HTTP/1.1\r\nHost: p\r\n\r\n".repeat(64);
    payload.extend_from_slice(b"GET /big HTTP/1.1\r\nHost: p\r\n\r\n");
    for c in &mut conns {
        let _ = c.write_all(&payload);
    }
    std::thread::sleep(Duration::from_millis(1500));
    if let Some(kb) = rss_kb(server.child.id()) {
        // About the 64 MiB budget, not 16 MB for each of 40 connections.
        assert!(kb < 200 * 1024, "the server holds {kb} kB");
    }
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: still\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi still"), "{out}");
}

/// Clients that leave large answers unread don't keep the buffer budget
/// from everyone else: while they hold most of it, they are dropped
/// first, and an upload arriving steadily at 40 KB/s is answered, as is
/// a new client.
#[test]
fn a_steady_upload_is_answered_while_unread_answers_hold_the_budget() {
    let server = start_source("unread-answers", &large_answers_app());
    let mut unread = Vec::new();
    for _ in 0..2 {
        let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        s.write_all(b"GET /bigger HTTP/1.1\r\nHost: d\r\n\r\n").unwrap();
        unread.push(s);
    }
    std::thread::sleep(Duration::from_millis(500));
    let mut up = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    up.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    up.write_all(b"POST /echo HTTP/1.1\r\nHost: u\r\nContent-Length: 300000\r\nConnection: close\r\n\r\n").unwrap();
    for _ in 0..75 {
        up.write_all(&[b'u'; 4000]).expect("the upload was cut off");
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut out = Vec::new();
    let _ = up.read_to_end(&mut out);
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 201 Created\r\n") && out.ends_with(&"u".repeat(300000)), "{}", &out[..out.len().min(200)]);
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: still\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi still"), "{out}");
}

/// What is left of a connection's input after a large request, the start
/// of the next one, is kept on its own: the large request's bytes are
/// freed once it is answered, while the connection waits for the rest.
#[test]
fn the_rest_of_the_input_after_a_large_request_is_kept_on_its_own() {
    let server = start("rest");
    let body = vec![b'a'; 1_000_000];
    let mut held = Vec::new();
    for _ in 0..150 {
        let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        let _ = s.write_all(b"POST /hello HTTP/1.1\r\nHost: b\r\nContent-Length: 1000000\r\n\r\n");
        let _ = s.write_all(&body);
        let _ = s.write_all(&[b"GET /hello HTTP/1.1\r\nHost: next\r\nX-Pad: ".as_slice(), &[b'p'; 100]].concat());
        // One large request at a time: its answer comes before the next.
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        while !String::from_utf8_lossy(&got).ends_with("hi b") {
            let n = s.read(&mut buf).unwrap();
            assert!(n > 0, "closed: {}", String::from_utf8_lossy(&got));
            got.extend_from_slice(&buf[..n]);
        }
        held.push(s);
    }
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: still\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi still"), "{out}");
    let status = std::fs::read_to_string(format!("/proc/{}/status", server.child.id())).unwrap_or_default();
    if let Some(kb) = status.lines().find_map(|l| l.strip_prefix("VmRSS:")) {
        let kb: u64 = kb.trim().trim_end_matches(" kB").trim().parse().unwrap();
        assert!(kb < 48 * 1024, "the server holds {kb} kB");
    }
    // Each connection's next request completes and is answered.
    for s in held.iter_mut().take(5) {
        s.write_all(b"\r\nConnection: close\r\n\r\n").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let out = String::from_utf8_lossy(&out);
        assert!(out.starts_with("HTTP/1.1 200 OK") && out.ends_with("hi next"), "{out}");
    }
}

/// Requests sent together on one connection, of different sizes, are
/// each answered once, in order.
#[test]
fn pipelined_requests_of_many_sizes_are_answered_in_order() {
    let server = start("pipelined");
    let mut all = Vec::new();
    for i in 0..60 {
        let n = [0, 10, 70, 200, 5000, 100_000][i % 6];
        let body = format!("{i:03}").repeat(n / 3 + 1);
        all.extend_from_slice(format!("POST /echo HTTP/1.1\r\nHost: p\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }
    all.extend_from_slice(b"GET /hello HTTP/1.1\r\nHost: last\r\nConnection: close\r\n\r\n");
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let writer = { let mut w = s.try_clone().unwrap(); std::thread::spawn(move || w.write_all(&all)) };
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    writer.join().unwrap().unwrap();
    let out = String::from_utf8_lossy(&out);
    let answers: Vec<&str> = out.split("HTTP/1.1 ").skip(1).collect();
    assert_eq!(answers.len(), 61, "{}", &out[..out.len().min(2000)]);
    for (i, a) in answers.iter().take(60).enumerate() {
        let n = [0, 10, 70, 200, 5000, 100_000][i % 6];
        let body = format!("{i:03}").repeat(n / 3 + 1);
        assert!(a.starts_with("201 ") && a.ends_with(&body), "answer {i}: {}", &a[..a.len().min(300)]);
    }
    assert!(answers[60].ends_with("hi last"));
}

/// A cookie set from the request's own text can't add attributes or
/// header lines: such a response is answered 500, and the server goes on.
#[test]
fn a_cookie_that_would_add_attributes_is_answered_500() {
    let server = start_source("cookie-attributes", r#"import std.http.{Request, Response, text, serve}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn app(r: Request) -> Response = text(200, "ok").cookie("q", r.query)

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, app) catch e => panic("serve: {e}")
}
"#);
    let out = exchange(server.port, b"GET /?plain HTTP/1.1\r\nHost: c\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.contains("set-cookie: q=plain; Path=/;"), "{out}");
    let out = exchange(server.port, b"GET /?x;Domain=other.example HTTP/1.1\r\nHost: c\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 500 Internal Server Error\r\n") && !out.contains("other.example"), "{out}");
    let out = exchange(server.port, b"GET /?again HTTP/1.1\r\nHost: c\r\nConnection: close\r\n\r\n");
    assert!(out.contains("set-cookie: q=again;"), "{out}");
}

/// A response header holding a control character other than HTAB can't
/// be sent (RFC 9110): it is answered 500, also when the client already
/// holds the page (`If-None-Match`), which would otherwise answer 304.
#[test]
fn a_header_with_a_control_character_is_answered_500() {
    let server = start_source("header-control", r#"import std.http.{Request, Response, Route, get, post, serve, text}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Oops(code: int)

fn page(db: str, r: Request) -> Response = text(200, "ok").etag("v1").cookie("q", r.query)
fn ctl(db: str, r: Request) -> Response = text(200, "ok").header("x-note", r.form_field("v") catch "")
fn named(db: str, r: Request) -> Response = text(200, "ok").header("x bad", "v").etag("v1")
fn routes() -> [Route[str, Oops]] = [get("/page", page), post("/ctl", ctl), get("/named", named)]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve(routes(), open, refuse, port: at, workers: 1, address: "127.0.0.1") catch e => panic("serve: {e}")
}
"#);
    let get = |query: &str, tag: bool| {
        let tag = if tag { "If-None-Match: \"v1\"\r\n" } else { "" };
        exchange(server.port, format!("GET /page?{query} HTTP/1.1\r\nHost: c\r\n{tag}Connection: close\r\n\r\n").as_bytes())
    };
    assert!(get("plain", false).starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(get("plain", true).starts_with("HTTP/1.1 304 Not Modified\r\n"));
    let out = get("x;Path=/a", true);
    assert!(out.starts_with("HTTP/1.1 500 Internal Server Error\r\n") && !out.contains("Path=/a"), "{out}");
    // A header name that isn't a token is answered 500, also where the
    // client's tag matches.
    let out = exchange(server.port, b"GET /named HTTP/1.1\r\nHost: c\r\nIf-None-Match: \"v1\"\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{out}");
    let post = |body: &str| exchange(server.port, format!("POST /ctl HTTP/1.1\r\nHost: c\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
    let out = post("v=a%01b");
    assert!(out.starts_with("HTTP/1.1 500 Internal Server Error\r\n") && !out.contains("x-note"), "{out}");
    let out = post("v=a%7Fb");
    assert!(out.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{out}");
    let out = post("v=a%09b");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.contains("x-note: a\tb\r\n"), "{out}");
}

#[test]
fn a_slow_client_is_closed_while_others_are_served() {
    let server = start("slow");
    let mut slow = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    slow.write_all(b"GET /hello HTTP/1.1\r\nHost: sl").unwrap();
    let began = Instant::now();
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: quick\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi quick"), "{out}");
    slow.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut rest = Vec::new();
    let n = slow.read_to_end(&mut rest).expect("the server closes the slow client");
    let waited = began.elapsed();
    assert_eq!(n, 0, "the slow client got {}", String::from_utf8_lossy(&rest));
    assert!(waited >= Duration::from_secs(9) && waited <= Duration::from_secs(13), "closed after {waited:?}");
}

#[test]
fn the_todo_server_example_creates_lists_updates_and_deletes() {
    if !std::path::Path::new("/usr/include/sqlite3.h").exists() {
        eprintln!("skipped: sqlite3.h isn't installed");
        return;
    }
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/applications/todo_server.fc")).unwrap();
    let server = start_source("todos", &source);
    let todos = format!("http://127.0.0.1:{}/todos", server.port);
    let Some(created) = curl(&["-d", "buy \"milk\"", "-w", " %{http_code}", &todos]) else {
        eprintln!("skipped: curl isn't installed");
        return;
    };
    assert_eq!(created, r#"{"id": 1} 201"#);
    let second = curl(&["-D", "-", "-d", "write docs", "-w", " %{http_code}", &todos]).unwrap();
    assert!(second.ends_with(r#"{"id": 2} 201"#) && second.to_ascii_lowercase().contains("location: /todos/2\r\n"), "{second}");
    let duplicate = curl(&["-d", "write docs", "-w", " %{http_code}", &todos]).unwrap();
    assert!(duplicate.ends_with(" 409") && duplicate.contains("UNIQUE"), "{duplicate}");
    assert_eq!(curl(&["-X", "PUT", "-w", "%{http_code}", &format!("{todos}/1/done")]).unwrap(), "204");
    assert_eq!(curl(&["-X", "DELETE", "-w", "%{http_code}", &format!("{todos}/2")]).unwrap(), "204");
    assert_eq!(curl(&["-X", "DELETE", "-w", " %{http_code}", &format!("{todos}/2")]).unwrap(), "no todo 2 404");
    assert_eq!(curl(&[&todos]).unwrap(), r#"[{"id": 1, "title": "buy \"milk\"", "done": true}]"#);
    assert_eq!(curl(&[&format!("{todos}/1")]).unwrap(), r#"{"id": 1, "title": "buy \"milk\"", "done": true}"#);
    assert_eq!(curl(&["-w", " %{http_code}", &format!("{todos}/x")]).unwrap(), "no such route 404");
    assert_eq!(curl(&["-X", "PATCH", "-w", " %{http_code}", &todos]).unwrap(), "method not allowed 405");
}

#[test]
fn serve_refuses_cookie_guarded_unsafe_routes_from_other_sites() {
    let source = r#"import std.http.{Request, Response, Route, Cookie, AuthError, get, post, serve, text, same_origin}

type Viewer(id: int)
type Oops(code: int)

fn signed_in(db: str, session: Cookie) -> Viewer fails AuthError = Viewer(id: session.value.reveal().to_int() catch fail Unauthorized)
fn me(v: Viewer) -> Response = text(200, "me")
fn send(v: Viewer) -> Response = text(200, "sent")
fn routes() -> [Route[Viewer, Oops]] = [get("/me", me), post("/send", send)]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    serve(routes().through(signed_in), open, refuse, port: 18080) catch _ => print("net")
}
"#;
    let dir = std::env::temp_dir().join(format!("fastc-std-http-cookie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, source).unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").arg("run").arg(&src).output().unwrap();
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(!ran.status.success(), "serve started: {stderr}");
    assert!(stderr.contains("POST /send take a cookie credential, so wrap them in `same_origin()`"), "{stderr}");
    assert!(!stderr.contains("GET /me"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cookie_guarded_routes_under_same_origin_are_served_and_not_stored() {
    let server = start_source("cookie-served", r#"import std.http.{Request, Response, Route, Cookie, AuthError, get, post, serve, text, same_origin}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Viewer(id: int)
type Oops(code: int)

fn signed_in(db: str, session: Cookie) -> Viewer fails AuthError = Viewer(id: session.value.reveal().to_int() catch fail Unauthorized)
fn me(v: Viewer) -> Response = text(200, "user {v.id}")
fn send(v: Viewer) -> Response = text(200, "sent")
fn routes() -> [Route[Viewer, Oops]] = [get("/me", me), post("/send", send)]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve(same_origin(routes()).through(signed_in), open, refuse, port: at, workers: 1, address: "127.0.0.1") catch e => panic("serve: {e}")
}
"#);
    let answer = exchange(server.port, b"GET /me HTTP/1.1\r\nHost: x\r\nCookie: session=4\r\nConnection: close\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("cache-control: no-store\r\n") && answer.contains("vary: cookie\r\n"), "{answer}");
    assert!(answer.ends_with("user 4"), "{answer}");
}

/// `fastc docs --openapi` follows the routes through `same_origin()` and
/// `cors(…)`, which keep them as they are, and through the program's own
/// functions taking a table and returning one built from it.
#[test]
fn docs_openapi_follows_same_origin_cors_and_wrapping_functions() {
    let app = r#"import std.http.{get, post, serve, same_origin, cors, openapi, problem, Route}

type Db(name: str)

type Missing(id: int)

type Note(id: int, text: str)

fn list(_db: Db) -> [Note] fails Missing = []

fn create(_db: Db, input: Note) -> Note = input

fn notes() -> [Route[Db, Missing]] = same_origin([
    get("/notes", list),
    post("/notes", create)
])

fn guarded(rs: [Route[Db, Missing]]) -> [Route[Db, Missing]] = rs.cors(["https://app.example"]).mount("/api")

fn joined[S, E](rs: [Route[S, E]], extra: [Route[S, E]]) -> [Route[S, E]] {
    both = [rs, extra].flatten()
    both.same_origin()
}

fn open() -> Db fails Missing = Db(name: "app")

fn main() {
    print(openapi(notes().same_origin(), title: "Notes", version: "1"))
    serve(joined(guarded(notes()), [get("/health", list)]), open, e => problem(500, "no {e.id}")) catch _ => print("net")
}
"#;
    let dir = std::env::temp_dir().join(format!("fastc-docs-openapi-guards-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, app).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(["docs", "--openapi"]).arg(&src).output().unwrap();
    let doc = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    for needle in [
        r#""paths":{"/api/notes":{"get":{"operationId":"list""#,
        r#""post":{"operationId":"create""#,
        r#""/health":{"get":{"operationId":"list""#,
        r#""Note":{"type":"object""#,
    ] {
        assert!(doc.contains(needle), "{needle} in {doc}");
    }
    // `openapi(…)` in the program follows them too, when compiling.
    let run = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(["check"]).arg(&src).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A table written inline under `.same_origin()`, `.cors(…)` or
/// `.mount(…)` has the type the function returning it declares, as it
/// has under `same_origin([…])`, so a handler that can't fail is taken;
/// `cors(routes, origins)` reads its arguments as `routes.cors(origins)`.
#[test]
fn inline_tables_under_table_methods_take_the_declared_type() {
    let app = r#"import std.http.{get, post, serve, same_origin, cors, through, problem, Route, Bearer, AuthError}

type Db(name: str)

type Missing(id: int)

type Note(id: int, text: str)

fn list(_db: Db) -> [Note] = []

fn create(_db: Db, input: Note) -> Note = input

fn notes() -> [Route[Db, Missing]] = [get("/notes", list), post("/notes", create)].same_origin()

fn shared() -> [Route[Db, Missing]] = [get("/shared", list)].cors(["https://app.example"]).mount("/v1")

fn open() -> [Route[Db, Missing]] = cors([get("/open", list)], ["https://app.example"], credentials: true)

fn db() -> Db fails Missing = Db(name: "app")

type User(name: str)

fn mine(_u: User) -> [Note] = []

fn signed_in(_db: Db, token: Bearer) -> User fails AuthError = User(name: token.token.reveal())

fn guarded() -> [Route[Db, Missing]] = [get("/mine", mine)].through(signed_in).same_origin()

fn called() -> [Route[Db, Missing]] = through([get("/called", mine)], signed_in)

fn main() {
    serve([notes(), shared(), open(), guarded(), called()].flatten(), db, e => problem(500, "no {e.id}")) catch _ => print("net")
}
"#;
    let dir = std::env::temp_dir().join(format!("fastc-inline-table-methods-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, app).unwrap();
    let check = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").arg("check").arg(&src).output().unwrap();
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(["docs", "--openapi"]).arg(&src).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let doc = String::from_utf8_lossy(&out.stdout);
    for needle in [r#""/notes":{"get":{"operationId":"list""#, r#""/v1/shared":{"get""#, r#""/open":{"get""#, r#""/mine":{"get""#, r#""/called":{"get""#] {
        assert!(doc.contains(needle), "{needle} in {doc}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `fastc docs --openapi` checks the program and writes what it serves:
/// nothing runs, so `open`, which would print, is never called (ADR 0062
/// sections 4 and 5).
#[test]
fn docs_openapi_describes_the_served_table_without_running_it() {
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let program = std::fs::read_to_string(golden.join("openapi.fc")).unwrap();
    let served = program.replace(
        "fn main() {\n    print(openapi(app().mount(\"/v1\"), title: \"Tasks\", version: \"1.0.0\"))\n}",
        "fn open() -> Db fails Missing {\n    print(\"opened the database\")\n    Db(name: \"app\")\n}\n\nfn refuse(e: Missing) -> Response = problem(500, \"no {e.id}\")\n\n\
         fn main() {\n    serve(app().mount(\"/v1\"), open, refuse, port: 18080) catch _ => print(\"net\")\n}",
    ).replace("import std.http.{", "import std.http.{serve, ");
    assert!(served.contains("serve(app()"));
    let expected = std::fs::read_to_string(golden.join("openapi.out")).unwrap()
        .replace(r#""info":{"title":"Tasks","version":"1.0.0"}"#, r#""info":{"title":"API","version":"0.1.0"}"#);
    let dir = std::env::temp_dir().join(format!("fastc-docs-openapi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, &served).unwrap();
    let docs = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(args).arg(&src).output().unwrap();
    for args in [&["docs", "--openapi"][..], &["docs", "--openapi", "3.1"], &["docs", "--openapi", "3.1.0"]] {
        let out = docs(args);
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{args:?}");
    }
    let newer = docs(&["docs", "--openapi", "3.2"]);
    assert_eq!(newer.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&newer.stderr).contains("fastc writes OpenAPI 3.1, not 3.2"));
    std::fs::write(&src, served.replace("serve(app().mount(\"/v1\")", "serve(app().filter(r => r.method == \"GET\")")).unwrap();
    let filtered = docs(&["docs", "--openapi"]);
    assert!(!filtered.status.success());
    assert!(String::from_utf8_lossy(&filtered.stderr).contains("the routes `main` passes to `serve` can't be followed when compiling"), "{}", String::from_utf8_lossy(&filtered.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

const PANICS: &str = r#"import std.http.{Request, Response, text, serve}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn deep(n: int) -> int {
    if n == 0 { return 0 }
    return 1 + deep(n - 1)
}

fn app(r: Request) -> Response = match r.path {
    "/boom" => text(200, "{[1][r.path.byte_count()]}")
    "/deep" => text(200, "{deep(100000000)}")
    _ => text(200, "ok")
}

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, app) catch e => panic("serve: {e}")
}
"#;

/// A panic, or a stack overflow (release builds), while a request is
/// handled answers that request 500 before the process ends (ADR 0121):
/// a one-process `serve` still ends, with the panic on stderr, after
/// answering; HEAD gets no body.
#[test]
fn a_panicking_request_is_answered_500_before_the_process_ends() {
    let dir = std::env::temp_dir().join(format!("fastc-std-http-panics-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, PANICS).unwrap();
    for debug in [false, true] {
        let bin = dir.join(if debug { "app-debug" } else { "app" });
        let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
        build.env_remove("FASTC_STRICT").arg("build").arg(&src).arg("-o").arg(&bin);
        if debug {
            build.arg("--debug");
        }
        let built = build.output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        // AddressSanitizer reports a debug build's stack overflow itself.
        let cases: &[(&str, &str, &str)] = if debug { &[("GET", "/boom", "index 5 out of bounds")] } else {
            &[("GET", "/boom", "index 5 out of bounds"), ("HEAD", "/boom", "index 5 out of bounds"), ("GET", "/deep", "panic: stack overflow")]
        };
        for &(method, path, why) in cases {
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let child = Command::new(&bin).current_dir(&dir).env("PORT", port.to_string())
                .stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while TcpStream::connect(("127.0.0.1", port)).is_err() {
                assert!(Instant::now() < deadline, "the server never listened");
                std::thread::sleep(Duration::from_millis(20));
            }
            let answer = exchange(port, format!("{method} {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes());
            let body = if method == "HEAD" { "" } else { "500 Internal Server Error\n" };
            assert!(answer.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{method} {path} debug={debug}: {answer:?}");
            assert!(answer.contains("\r\nconnection: close\r\n") && answer.ends_with(&format!("\r\n\r\n{body}")), "{answer:?}");
            let out = child.wait_with_output().unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "{method} {path} debug={debug}: {stderr}");
            assert!(stderr.contains(why), "{stderr}");
        }
    }
    // Behind an answer not yet sent, a 500 would land inside the stream:
    // the connection is only closed.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(dir.join("app")).current_dir(&dir).env("PORT", port.to_string())
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    let answer = exchange(port, b"GET / HTTP/1.1\r\nhost: x\r\n\r\nGET /boom HTTP/1.1\r\nhost: x\r\n\r\n");
    assert!(!answer.contains(" 500 "), "{answer:?}");
    assert_eq!(child.wait().unwrap().code(), Some(101));
    let _ = std::fs::remove_dir_all(&dir);
}

/// HTTP/1.1 requires one `Host` header (RFC 9112, section 3.2); HTTP/1.0
/// may leave it out, but not send two. A few empty lines before a request
/// are skipped, and no more.
#[test]
fn requests_need_one_host_and_few_empty_lines_before_them() {
    let server = start("host");
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{out}");
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: a\r\nHost: b\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{out}");
    let out = exchange(server.port, b"GET /hello HTTP/1.0\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("hi ?"), "{out}");
    let out = exchange(server.port, b"\r\n\r\nGET /hello HTTP/1.1\r\nHost: e\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi e"), "{out}");
    let out = exchange(server.port, "\r\n".repeat(64).as_bytes());
    assert!(out.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{out}");
}

/// `Expect: 100-continue` (RFC 9110, section 10.1.1): the client is told
/// to send the body once the head has arrived; a request refused anyway
/// is answered at once, and any other expectation gets 417.
#[test]
fn expect_100_continue_is_answered_before_the_body() {
    let server = start("expect");
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(b"POST /echo HTTP/1.1\r\nHost: e\r\nExpect: 100-continue\r\nContent-Length: 4\r\nConnection: close\r\n\r\n").unwrap();
    let mut first = Vec::new();
    let mut buf = [0u8; 256];
    while !first.ends_with(b"\r\n\r\n") {
        let n = s.read(&mut buf).expect("100 Continue never arrived");
        assert!(n > 0, "closed: {}", String::from_utf8_lossy(&first));
        first.extend_from_slice(&buf[..n]);
    }
    assert_eq!(String::from_utf8_lossy(&first), "HTTP/1.1 100 Continue\r\n\r\n");
    s.write_all(b"ping").unwrap();
    let mut rest = Vec::new();
    let _ = s.read_to_end(&mut rest);
    let rest = String::from_utf8_lossy(&rest);
    assert!(rest.starts_with("HTTP/1.1 201 Created\r\n") && rest.ends_with("ping"), "{rest}");
    let out = exchange(server.port, b"POST /echo HTTP/1.1\r\nHost: e\r\nExpect: 100-continue\r\nContent-Length: 2000000\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 413 Content Too Large\r\n"), "{out}");
    let out = exchange(server.port, b"POST /echo HTTP/1.1\r\nHost: e\r\nExpect: something\r\nContent-Length: 4\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 417 Expectation Failed\r\n"), "{out}");
}

/// `content-length`, `transfer-encoding`, `connection` and the other
/// headers the server writes itself can't come from a handler, in any
/// case: such a response is answered 500, and logged as 500.
#[test]
fn headers_the_server_writes_are_answered_500_and_logged_so() {
    let mut server = start_with("owned-headers", r#"import std.http.{Request, Response, Route, get, serve, text}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Oops(code: int)

fn named(db: str, n: str) -> Response = text(200, "ok").header(n, "0")
fn upper(db: str) -> Response = Response(status: 200, headers: [("Content-Length", "0")], body: "ok".bytes())
fn routes() -> [Route[str, Oops]] = [get("/named", named), get("/upper", upper)]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve(routes(), open, refuse, port: at, workers: 1, address: "127.0.0.1") catch e => panic("serve: {e}")
}
"#, true);
    let get = |path: &str| exchange(server.port, format!("GET {path} HTTP/1.1\r\nHost: c\r\nConnection: close\r\n\r\n").as_bytes());
    let out = get("/named?n=x-fine");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.contains("x-fine: 0\r\n"), "{out}");
    for path in ["/named?n=content-length", "/named?n=Transfer-Encoding", "/named?n=connection", "/named?n=keep-alive",
        "/named?n=upgrade", "/named?n=te", "/named?n=trailer", "/upper"] {
        let out = get(path);
        assert!(out.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{path}: {out}");
        assert_eq!(out.to_ascii_lowercase().matches("content-length").count(), 1, "{path}: {out}");
        assert!(!out.contains(": 0\r\n") && !out.to_ascii_lowercase().contains("transfer-encoding"), "{path}: {out}");
    }
    let _ = server.child.kill();
    let mut log = String::new();
    server.child.stderr.take().unwrap().read_to_string(&mut log).unwrap();
    let access: Vec<&str> = log.lines().filter(|l| l.contains("\"http.request\"")).collect();
    assert_eq!(access.len(), 9, "{log}");
    assert_eq!(access.iter().filter(|l| l.contains("\"status\":500")).count(), 8, "{log}");
}

/// `files` serves regular files under its folder only: a symbolic link,
/// out of the folder or not, and a FIFO are 404, and the server goes on.
#[test]
fn files_serves_regular_files_under_its_folder_only() {
    let server = start_source("files-links", r#"import std.http.{Response, Route, files, serve, text}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Oops(code: int)

fn routes() -> [Route[str, Oops]] = [files("/s", "pub")]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve(routes(), open, refuse, port: at, workers: 1, address: "127.0.0.1") catch e => panic("serve: {e}")
}
"#);
    let pub_dir = server.dir.join("pub");
    std::fs::create_dir_all(pub_dir.join("sub")).unwrap();
    std::fs::write(pub_dir.join("a.txt"), "inside").unwrap();
    std::fs::write(pub_dir.join("sub/b.txt"), "deeper").unwrap();
    std::fs::write(server.dir.join("outside.txt"), "outside").unwrap();
    std::os::unix::fs::symlink("../outside.txt", pub_dir.join("out.txt")).unwrap();
    std::os::unix::fs::symlink("a.txt", pub_dir.join("same.txt")).unwrap();
    std::os::unix::fs::symlink("..", pub_dir.join("up")).unwrap();
    let fifo = Command::new("mkfifo").arg(pub_dir.join("pipe.txt")).status();
    let get = |path: &str| exchange(server.port, format!("GET {path} HTTP/1.1\r\nHost: c\r\nConnection: close\r\n\r\n").as_bytes());
    let out = get("/s/a.txt");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("inside"), "{out}");
    let out = get("/s/sub/b.txt");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("deeper"), "{out}");
    for path in ["/s/out.txt", "/s/same.txt", "/s/up/outside.txt", "/s/sub", "/s/missing.txt"] {
        let out = get(path);
        assert!(out.starts_with("HTTP/1.1 404 Not Found\r\n") && !out.contains("outside"), "{path}: {out}");
    }
    if fifo.map(|s| s.success()).unwrap_or(false) {
        let out = get("/s/pipe.txt");
        assert!(out.starts_with("HTTP/1.1 404 Not Found\r\n"), "{out}");
    }
    let out = get("/s/a.txt");
    assert!(out.ends_with("inside"), "{out}");
}

/// One process serving `files("/s", "pub")` through `handle`, so ranges,
/// `If-None-Match` and HEAD apply, and `/hello`.
const FILES_APP: &str = r#"import std.http.{Request, Response, Route, files, handle, serve, text}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Oops(code: int)

fn hello(db: str) -> Response = text(200, "hi")
fn routes() -> [Route[str, Oops]] = [files("/s", "pub"), get("/hello", hello)]
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, r => handle(routes(), "db", refuse, r)) catch e => panic("serve: {e}")
}
"#;

/// Starts `FILES_APP` with `pub/big.bin`, `size` bytes of a repeating
/// pattern, and `pub/small.txt`.
fn start_files(name: &str, size: usize) -> (Server, Vec<u8>) {
    let server = start_source(name, &FILES_APP.replace("import std.http.{", "import std.http.{get, "));
    let pub_dir = server.dir.join("pub");
    std::fs::create_dir_all(&pub_dir).unwrap();
    let big: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(pub_dir.join("big.bin"), &big).unwrap();
    std::fs::write(pub_dir.join("small.txt"), "small").unwrap();
    (server, big)
}

/// `exchange`, the answer as bytes.
fn exchange_bytes(port: u16, request: &[u8]) -> Vec<u8> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(request).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    out
}

fn open_fds(pid: u32) -> usize {
    std::fs::read_dir(format!("/proc/{pid}/fd")).map(|d| d.count()).unwrap_or(0)
}

/// Splits one HTTP/1.1 answer off the front of `data`: its head and body,
/// by its content-length, and the rest.
fn split_answer(data: &[u8], head_only: bool) -> Option<(String, Vec<u8>, Vec<u8>)> {
    let end = data.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let length: usize = head.lines().find_map(|l| l.strip_prefix("content-length: "))?.trim().parse().ok()?;
    let body_len = if head_only { 0 } else { length };
    if data.len() < end + body_len {
        return None;
    }
    Some((head, data[end..end + body_len].to_vec(), data[end + body_len..].to_vec()))
}

/// A large file is sent from the file as each client reads it: many
/// clients reading it at once each get all of it, and the server holds
/// about a chunk for each, not the file.
#[test]
fn a_large_file_is_sent_to_many_clients_at_once_without_holding_it() {
    let (server, big) = start_files("file-stream", 40_000_000);
    let port = server.port;
    let readers: Vec<_> = (0..16).map(|_| std::thread::spawn(move || {
        exchange_bytes(port, b"GET /s/big.bin HTTP/1.1\r\nHost: f\r\nConnection: close\r\n\r\n")
    })).collect();
    let pid = server.child.id();
    let watcher = std::thread::spawn(move || {
        let mut most = 0;
        for _ in 0..40 {
            most = most.max(rss_kb(pid).unwrap_or(0));
            std::thread::sleep(Duration::from_millis(25));
        }
        most
    });
    for r in readers {
        let out = r.join().unwrap();
        let (head, body, rest) = split_answer(&out, false).expect("a whole answer");
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains("content-length: 40000000\r\n"), "{head}");
        assert!(body == big && rest.is_empty(), "{} bytes of the body differ", body.len());
    }
    let peak = watcher.join().unwrap();
    // 16 clients of a 40 MB file: a few MB, not 640 MB, nor 64 MiB.
    assert!(peak < 48 * 1024, "the server held {peak} kB");
}

/// Clients that ask for a large file and read nothing hold a socket and
/// the file's descriptor, not the file: others are answered, nothing is
/// refused 503, and a client that goes away gives the descriptor back.
#[test]
fn clients_that_read_no_file_hold_no_more_than_their_descriptors() {
    let (server, _big) = start_files("file-unread", 30_000_000);
    let pid = server.child.id();
    std::thread::sleep(Duration::from_millis(100));
    let before = open_fds(pid);
    let mut idle = Vec::new();
    for _ in 0..40 {
        let s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        (&s).write_all(b"GET /s/big.bin HTTP/1.1\r\nHost: f\r\n\r\n").unwrap();
        idle.push(s);
    }
    std::thread::sleep(Duration::from_millis(800));
    if let Some(kb) = rss_kb(pid) {
        assert!(kb < 48 * 1024, "the server holds {kb} kB");
    }
    // Each holds its socket and its file.
    assert!(open_fds(pid) >= before + 80, "{} descriptors, {before} before", open_fds(pid));
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: f\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("hi"), "{out}");
    let out = exchange(server.port, b"GET /s/small.txt HTTP/1.1\r\nHost: f\r\nConnection: close\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("small"), "{out}");
    drop(idle);
    let deadline = Instant::now() + Duration::from_secs(5);
    while open_fds(pid) > before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(open_fds(pid), before, "descriptors left open after the clients went");
}

/// A connection sending a file holds two descriptors, and the worker
/// counts both: with few descriptors, connections that take a file and
/// don't read it can't use them all, and once they've made no progress
/// for a while they're dropped for the clients that come after.
#[test]
fn connections_sending_files_are_counted_by_their_descriptors() {
    let (mut server, _big) = start_files("file-descriptors", 8_000_000);
    let _ = server.child.kill();
    let _ = server.child.wait();
    server.child = Command::new("sh").args(["-c", "ulimit -n 128 && exec ./app"]).current_dir(&server.dir)
        .env("PORT", server.port.to_string()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", server.port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid = server.child.id();
    let mut idle = Vec::new();
    for _ in 0..150 {
        let Ok(s) = TcpStream::connect(("127.0.0.1", server.port)) else { continue };
        let _ = (&s).write_all(b"GET /s/big.bin HTTP/1.1\r\nHost: f\r\n\r\n");
        idle.push(s);
    }
    std::thread::sleep(Duration::from_millis(500));
    // 64 for connections and their files, the rest kept for the worker.
    assert!(open_fds(pid) <= 64 + 16, "{} descriptors", open_fds(pid));
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let out = exchange(server.port, b"GET /s/small.txt HTTP/1.1\r\nHost: f\r\nConnection: close\r\n\r\n");
        if out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("small") {
            break;
        }
        assert!(Instant::now() < deadline, "no answer while the others hold their files: {out}");
        std::thread::sleep(Duration::from_millis(200));
    }
    drop(idle);
}

/// Ranges, HEAD and `If-None-Match` answer a file sent from the file as
/// they answer one in memory.
#[test]
fn ranges_head_and_unchanged_answers_of_a_file() {
    let (server, big) = start_files("file-ranges", 5_000_000);
    let get = |req: &str| exchange_bytes(server.port, req.as_bytes());
    let out = get("GET /s/big.bin HTTP/1.1\r\nHost: f\r\nRange: bytes=4000000-4000009\r\nConnection: close\r\n\r\n");
    let (head, body, _) = split_answer(&out, false).unwrap();
    assert!(head.starts_with("HTTP/1.1 206 Partial Content\r\n") && head.contains("content-range: bytes 4000000-4000009/5000000\r\n"), "{head}");
    assert_eq!(body, big[4_000_000..4_000_010]);
    let out = get("GET /s/big.bin HTTP/1.1\r\nHost: f\r\nRange: bytes=-5\r\nConnection: close\r\n\r\n");
    let (_, body, _) = split_answer(&out, false).unwrap();
    assert_eq!(body, big[big.len() - 5..]);
    let out = get("GET /s/big.bin HTTP/1.1\r\nHost: f\r\nRange: bytes=6000000-\r\nConnection: close\r\n\r\n");
    assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 416 "), "{}", String::from_utf8_lossy(&out));
    let out = get("HEAD /s/big.bin HTTP/1.1\r\nHost: f\r\nConnection: close\r\n\r\n");
    let (head, _, rest) = split_answer(&out, true).unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains("content-length: 5000000\r\n") && rest.is_empty(), "{head} and {} more bytes", rest.len());
    let tag = head.lines().find_map(|l| l.strip_prefix("etag: ")).unwrap().to_string();
    let out = get(&format!("GET /s/big.bin HTTP/1.1\r\nHost: f\r\nIf-None-Match: {tag}\r\nConnection: close\r\n\r\n"));
    let text = String::from_utf8_lossy(&out);
    assert!(text.starts_with("HTTP/1.1 304 Not Modified\r\n") && text.ends_with("\r\n\r\n"), "{text}");
}

/// A file that shrinks while it is sent ends the connection, short of
/// the length its head promised, rather than send other bytes or wait;
/// one that grows is sent to the length promised.
#[test]
fn a_file_that_changes_while_it_is_sent_is_sent_no_further_than_promised() {
    let (server, big) = start_files("file-shrinks", 20_000_000);
    let path = server.dir.join("pub/big.bin");
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(b"GET /s/big.bin HTTP/1.1\r\nHost: f\r\n\r\n").unwrap();
    let mut first = vec![0u8; 65536];
    let n = s.read(&mut first).unwrap();
    assert!(n > 0);
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(1_000_000).unwrap();
    let mut out = first[..n].to_vec();
    let started = Instant::now();
    let _ = s.read_to_end(&mut out);
    assert!(started.elapsed() < Duration::from_secs(4), "the connection was left open");
    let end = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let body = &out[end..];
    assert!(body.len() < big.len(), "{} bytes sent of a file cut to 1 MB", body.len());
    let differ = body.iter().zip(&big).position(|(a, b)| a != b);
    assert!(differ.is_none(), "byte {differ:?} of {} differs", body.len());
    // The server goes on: a file that grows is sent to its length when opened.
    std::fs::write(&path, &big[..1000]).unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(b"GET /s/big.bin HTTP/1.1\r\nHost: f\r\n\r\n").unwrap();
    let mut got = Vec::new();
    let mut buf = [0u8; 4096];
    while split_answer(&got, false).is_none() {
        let n = s.read(&mut buf).unwrap();
        assert!(n > 0, "closed early");
        got.extend_from_slice(&buf[..n]);
        if got.len() > 200 {
            // Grown after the head was sent.
            std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(&[7u8; 5000]).unwrap();
        }
    }
    let (head, body, rest) = split_answer(&got, false).unwrap();
    assert!(head.contains("content-length: 1000\r\n") && body == big[..1000] && rest.is_empty(), "{head}");
}

/// Pipelined requests mixing files, HEAD and answers in memory are
/// answered in order.
#[test]
fn pipelined_files_and_small_answers_keep_their_order() {
    let (server, big) = start_files("file-pipelined", 3_000_000);
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let requests = [
        ("GET /hello", false), ("GET /s/big.bin", false), ("GET /hello", false), ("GET /s/small.txt", false),
        ("HEAD /s/big.bin", true), ("GET /s/big.bin", false), ("GET /hello", false),
    ];
    let mut payload = Vec::new();
    for (i, (r, _)) in requests.iter().enumerate() {
        let close = if i == requests.len() - 1 { "Connection: close\r\n" } else { "" };
        payload.extend_from_slice(format!("{r} HTTP/1.1\r\nHost: p\r\n{close}\r\n").as_bytes());
    }
    s.write_all(&payload).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let mut rest = out;
    for (r, head_only) in requests {
        let (head, body, after) = split_answer(&rest, head_only).unwrap_or_else(|| panic!("no answer to {r}"));
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{r}: {head}");
        match r {
            "GET /hello" => assert_eq!(body, b"hi"),
            "GET /s/small.txt" => assert_eq!(body, b"small"),
            "GET /s/big.bin" => assert!(body == big, "{r}: the body differs"),
            _ => assert!(body.is_empty() && head.contains("content-length: 3000000\r\n"), "{r}: {head}"),
        }
        rest = after;
    }
    assert!(rest.is_empty(), "{} bytes after the answers", rest.len());
}

/// An answer made once, before serving, is sent from its file each time:
/// the file is opened again as it was for each answer after the first,
/// and once another file has replaced it, it is answered 503.
#[test]
fn an_answer_made_once_sends_its_file_until_the_file_is_replaced() {
    // The folder `start_source` uses, with the page in it before the
    // server makes its answer.
    let dir = std::env::temp_dir().join(format!("fastc-std-http-file-kept-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("page.txt"), "first page").unwrap();
    let server = start_source("file-kept", r#"import std.http.{Request, Response, file, serve, text}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    page = file("page.txt")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, r => if r.path == "/page" then page else text(404, "")) catch e => panic("serve: {e}")
}
"#);
    assert_eq!(server.dir, dir);
    let get = || exchange(server.port, b"GET /page HTTP/1.1\r\nHost: k\r\nConnection: close\r\n\r\n");
    for _ in 0..3 {
        let out = get();
        assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("first page"), "{out}");
    }
    // Rewritten in place, it is the same file, sent to the length the
    // answer promised.
    std::fs::write(dir.join("page.txt"), "First page, longer now").unwrap();
    let out = get();
    assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with("First page"), "{out}");
    // Replaced by another file, the answer can't be sent.
    std::fs::write(dir.join("next.txt"), "second page").unwrap();
    std::fs::rename(dir.join("next.txt"), dir.join("page.txt")).unwrap();
    let out = get();
    assert!(out.starts_with("HTTP/1.1 503 Service Unavailable\r\n"), "{out}");
}
