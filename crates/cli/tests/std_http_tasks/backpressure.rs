//! Real std.http request tasks with a later request arriving after
//! suspension. Verify the Linux interest mask before testing either exit.
use super::{build_source, check_busy, check_nap, checked_answer, drained, read_now, send, start_app, Server, APP};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

fn paused(server: &Server) -> bool {
    // Only one client exists at this point. Inspect this worker's epoll
    // interest list instead of assuming how quickly it processed input.
    let pid = server.child.as_ref().unwrap().id();
    for entry in std::fs::read_dir(format!("/proc/{pid}/fdinfo")).unwrap() {
        let info = match std::fs::read_to_string(entry.unwrap().path()) {
            Ok(info) => info,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => panic!("reading worker fdinfo: {e}"),
        };
        for line in info.lines().filter(|line| line.starts_with("tfd:")) {
            let mut fields = line.split_whitespace();
            if fields.nth(2) == Some("events:") {
                let bits = u32::from_str_radix(fields.next().unwrap(), 16).unwrap();
                // EPOLLRDHUP, without EPOLLIN or EPOLLOUT.
                if bits & 0x2005 == 0x2000 {
                    return true;
                }
            }
        }
    }
    false
}

fn pipeline(server: &Server) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(b"GET /now HTTP/1.1\r\nhost: x\r\n\r\nGET /slow HTTP/1.1\r\nhost: x\r\n\r\n").unwrap();
    read_now(&mut s);
    s.write_all(b"POST /echo HTTP/1.1\r\nhost: x\r\ncontent-length: 6\r\nconnection: close\r\n\r\nabc").unwrap();
    let limit = Instant::now() + Duration::from_secs(2);
    while !paused(server) {
        assert!(Instant::now() < limit, "worker did not defer reads");
        std::thread::sleep(Duration::from_millis(2));
    }
    s
}

#[test]
fn later_input_waits_for_the_parked_handler_without_hiding_a_disconnect() {
    let source = APP
        .replace("serve_count(l, count, app)", "serve_count(l, count, app, max_in_flight: 1)")
        .replace("_ => nap(r)", r#""/echo" => text(200, r.body.to_str() catch "bad body")
    _ => nap(r)"#)
        .replace(r#"sleep(milliseconds(env("NAP_MS")))"#,
                 r#"sleep(milliseconds(if r.path == "/slow" then env("NAP_MS") else 1))"#);

    for debug in [false, true] {
        let name = if debug { "input-debug" } else { "input-opt" };
        let app = build_source(name, &source, debug);
        let server = start_app(&app, 1200, 3, &[]);
        let mut s = pipeline(&server);
        s.write_all(b"def").unwrap();
        let got = checked_answer(s);
        assert_eq!(got.matches("HTTP/1.1 200").count(), 2, "{got}");
        assert!(got.contains("slept at /slowHTTP/1.1 200") && got.ends_with("abcdef"), "{got}");
        assert_eq!(drained(server), "finished /slow\ndone\n");

        // With the sole slot occupied, another connection must see 503.
        // Half-close while the next request is still incomplete, then
        // prove a fresh sleeping request gets both the slot and reply.
        let server = start_app(&app, 15000, 3, &[]);
        let mut s = pipeline(&server);
        check_busy(&checked_answer(send(server.port, "/excess")));
        s.shutdown(Shutdown::Write).unwrap();
        // Linux may reset a TCP connection closed with unread input.
        match s.read(&mut [0; 1]) {
            Ok(0) => {}
            Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
            other => panic!("unexpected response after disconnect: {other:?}"),
        }
        check_nap(&checked_answer(send(server.port, "/recovered")), "/recovered");
        assert_eq!(drained(server), "finished /recovered\ndone\n");
        eprintln!("std.http debug={debug}: deferred POST, ordered replies, disconnect and recovery passed");
    }
}
