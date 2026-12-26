//! Files sent while the peer reads them.

use super::*;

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
