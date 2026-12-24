//! The input a waiting handler's request was read from counts against the
//! worker's buffer budget until the handler answers.
use super::{start_source, APP};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn rss_kb(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    kb.trim().trim_end_matches(" kB").trim().parse().ok()
}

#[test]
fn large_requests_of_waiting_handlers_stay_within_the_buffer_budget() {
    let source = APP.replace("_ => nap(r)", r#""/up" => upload(r)
    _ => nap(r)"#).replace("fn env(name: str)", r#"fn upload(r: Request) -> Response {
    sleep(milliseconds(env("NAP_MS")))
    text(200, "got {r.body.count()}")
}

fn env(name: str)"#);
    let server = start_source("held", &source, false, 6000, -1);
    let body = vec![b'a'; 1_000_000];
    let mut held = Vec::new();
    for _ in 0..400 {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", server.port)) else { continue };
        let _ = s.write_all(b"POST /up HTTP/1.1\r\nHost: b\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n");
        let _ = s.write_all(&body);
        held.push(s);
    }
    std::thread::sleep(Duration::from_millis(500));
    let kb = rss_kb(server.child.as_ref().unwrap().id()).expect("the server's resident size");
    // About the 64 MiB budget and what reading into it takes, not a
    // mebibyte for each of 400 waiting handlers.
    assert!(kb < 200 * 1024, "the server holds {kb} kB");
    let (mut answered, mut busy) = (0, 0);
    for s in &mut held {
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let out = String::from_utf8_lossy(&out);
        if out.starts_with("HTTP/1.1 200") && out.ends_with("got 1000000") {
            answered += 1;
        } else if out.starts_with("HTTP/1.1 503") {
            busy += 1;
        }
    }
    assert!(answered > 0 && busy > 0, "{answered} answered, {busy} told to come back");
}

/// The answer of a handler that resumes after a sleep counts against the
/// budget when it is queued: past it, it is answered 503 in its place.
#[test]
fn large_answers_of_waiting_handlers_stay_within_the_buffer_budget() {
    let source = APP.replace("_ => nap(r)", r#""/big" => big()
    _ => nap(r)"#).replace("fn env(name: str)", r#"fn big() -> Response {
    sleep(milliseconds(env("NAP_MS")))
    Response(status: 200, body: [(0).to(byte)].repeat(16000000))
}

fn env(name: str)"#);
    let server = start_source("held-answers", &source, false, 300, -1);
    let mut held = Vec::new();
    for _ in 0..40 {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", server.port)) else { continue };
        let _ = s.write_all(b"GET /big HTTP/1.1\r\nHost: b\r\nConnection: close\r\n\r\n");
        held.push(s);
    }
    // The handlers have answered; their clients read soon after, before
    // the worker would take them for clients that never read.
    std::thread::sleep(Duration::from_millis(700));
    let kb = rss_kb(server.child.as_ref().unwrap().id()).expect("the server's resident size");
    // About the 64 MiB budget, not 16 MB for each of 40 waiting handlers.
    assert!(kb < 200 * 1024, "the server holds {kb} kB");
    let (mut answered, mut busy) = (0, 0);
    for s in &mut held {
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        if out.starts_with(b"HTTP/1.1 200") && out.len() > 16000000 {
            answered += 1;
        } else if out.starts_with(b"HTTP/1.1 503") {
            busy += 1;
        }
    }
    assert!(answered > 0 && busy > 0, "{answered} answered, {busy} told to come back");
}

/// A file a resumed handler answers with is sent from the file: its
/// clients each get all of it, and those that go away before reading
/// it close it. A debug build: ASan, UBSan and the leak tracker check
/// every open file is released once, whichever way its answer ends.
#[test]
fn files_answered_by_waiting_handlers_are_sent_from_the_file() {
    let source = APP.replace("text, serve,", "text, file, serve,").replace("_ => nap(r)", r#""/file" => later_file()
    _ => nap(r)"#).replace("fn env(name: str)", r#"fn later_file() -> Response {
    sleep(milliseconds(env("NAP_MS")))
    file("big.bin")
}

fn env(name: str)"#);
    let server = super::start_source("held-files", &source, true, 300, 12);
    let big: Vec<u8> = (0..8_000_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(server.app.dir.join("big.bin"), &big).unwrap();
    let ask = |port| {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /file HTTP/1.1\r\nHost: b\r\nConnection: close\r\n\r\n").unwrap();
        s
    };
    let gone: Vec<TcpStream> = (0..4).map(|_| ask(server.port)).collect();
    let mut held: Vec<TcpStream> = (0..8).map(|_| ask(server.port)).collect();
    // The handlers answer while nobody reads; four clients then go.
    std::thread::sleep(Duration::from_millis(700));
    drop(gone);
    for s in &mut held {
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let end = out.windows(4).position(|w| w == b"\r\n\r\n").map_or(0, |at| at + 4);
        assert!(out.starts_with(b"HTTP/1.1 200 OK\r\n"), "{}", String::from_utf8_lossy(&out[..end.min(out.len())]));
        assert!(out[end..] == big[..], "{} bytes of the body differ", out.len() - end);
    }
    let out = server.finish();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "exit {:?}\n{stderr}", out.status);
}
