//! std.http request tasks (ADR 0107 slice C2): a handler that sleeps is
//! parked and the worker serves others meanwhile; a client that goes away
//! cancels its handler; a worker with every task slot taken answers 503.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const APP: &str = r#"import std.http.{Request, Response, text, serve, serve_count}
import std.net.{listen}
import std.time.{sleep, milliseconds}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn app(r: Request) -> Response = match r.path {
    "/now" => text(200, "now")
    _ => nap(r)
}

fn nap(r: Request) -> Response {
    label = "slept at {r.path}"
    sleep(milliseconds(env("NAP_MS")))
    print("finished {r.path}")
    text(200, label)
}

fn env(name: str) -> int {
    raw = getenv(name) catch panic("{name} is unset")
    (raw.to_str() catch "").to_int() catch panic("{name} isn't a number")
}

fn main() {
    l = listen("127.0.0.1", env("PORT")) catch e => panic("listen: {e}")
    count = env("COUNT")
    if count < 0 {
        serve(l, app) catch e => panic("serve: {e}")
    } else {
        serve_count(l, count, app) catch e => panic("serve: {e}")
    }
    print("done")
}
"#;

struct Server {
    child: Option<Child>,
    port: u16,
    dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Server {
    /// Waits for a `serve_count` server to end by itself.
    fn finish(mut self) -> Output {
        let child = self.child.take().unwrap();
        child.wait_with_output().unwrap()
    }
}

/// Builds the app (`--debug` adds ASan, UBSan and the leak tracker) and
/// runs it; `count` -1 serves until killed.
fn start(name: &str, debug: bool, nap_ms: u64, count: i64) -> Server {
    let dir = std::env::temp_dir().join(format!("fastc-std-http-tasks-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, bin) = (dir.join("app.fc"), dir.join("app"));
    std::fs::write(&src, APP).unwrap();
    let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
    build.env_remove("FASTC_STRICT").arg("build").arg(&src).arg("-o").arg(&bin);
    if debug {
        build.arg("--debug");
    }
    let built = build.output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(&bin).current_dir(&dir).env("PORT", port.to_string()).env("NAP_MS", nap_ms.to_string())
        .env("COUNT", count.to_string()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let server = Server { child: Some(child), port, dir };
    let deadline = Instant::now() + Duration::from_secs(10);
    // Probing with a connection would count as a client of serve_count's
    // server only if it sent a request; it sends none.
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    server
}

fn send(port: u16, path: &str) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").as_bytes()).unwrap();
    s
}

fn answer(mut s: TcpStream) -> String {
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn sleeping_handlers_overlap_and_others_are_answered_meanwhile() {
    let server = start("overlap", false, 300, -1);
    let started = Instant::now();
    let sleepers: Vec<TcpStream> = (0..50).map(|i| send(server.port, &format!("/nap{i}"))).collect();
    // While fifty handlers sleep, a handler that doesn't is answered at once.
    let quick = Instant::now();
    let now = answer(send(server.port, "/now"));
    assert!(now.starts_with("HTTP/1.1 200") && now.ends_with("now"), "{now}");
    assert!(quick.elapsed() < Duration::from_millis(250), "/now waited {:?} for the sleepers", quick.elapsed());
    for (i, s) in sleepers.into_iter().enumerate() {
        let got = answer(s);
        assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("slept at /nap{i}")), "{got}");
    }
    // One worker: fifty 300 ms sleeps one after another would take 15 s.
    assert!(started.elapsed() < Duration::from_secs(2), "the sleeps took {:?}", started.elapsed());
}

#[test]
fn a_client_that_goes_away_cancels_its_handler_and_nothing_leaks() {
    // A debug build: ASan, UBSan and the leak tracker check the cancelled
    // handlers release what they hold, once.
    let server = start("cancel", true, 400, 3);
    let gone: Vec<TcpStream> = (0..4).map(|i| send(server.port, &format!("/gone{i}"))).collect();
    std::thread::sleep(Duration::from_millis(100));
    drop(gone);
    let kept: Vec<TcpStream> = (0..3).map(|i| send(server.port, &format!("/kept{i}"))).collect();
    for s in kept {
        let got = answer(s);
        assert!(got.starts_with("HTTP/1.1 200"), "{got}");
    }
    let out = server.finish();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "exit {:?}\n{stdout}\n{stderr}", out.status);
    let mut finished: Vec<&str> = stdout.lines().filter(|l| l.starts_with("finished ")).collect();
    finished.sort();
    assert_eq!(finished, ["finished /kept0", "finished /kept1", "finished /kept2"], "{stdout}");
    assert!(stdout.ends_with("done\n"), "{stdout}");
}

#[test]
fn a_full_task_table_answers_503_and_recovers() {
    // A worker parks at most 1,024 handlers (FC_TASK_MAX); the rest are
    // told to retry, not queued.
    let server = start("busy", false, 1500, -1);
    let extra = 6;
    let streams: Vec<TcpStream> = (0..1024 + extra).map(|i| {
        let s = send(server.port, &format!("/nap{i}"));
        if i % 128 == 127 {
            std::thread::sleep(Duration::from_millis(20));
        }
        s
    }).collect();
    let (mut ok, mut busy) = (0, 0);
    for s in streams {
        let got = answer(s);
        if got.starts_with("HTTP/1.1 200") {
            ok += 1;
        } else if got.starts_with("HTTP/1.1 503") {
            assert!(got.to_ascii_lowercase().contains("retry-after: 1"), "{got}");
            busy += 1;
        } else {
            panic!("unexpected answer: {got}");
        }
    }
    assert_eq!((ok, busy), (1024, extra));
    // Once the sleepers are answered, slots are free again.
    let again = answer(send(server.port, "/nap-again"));
    assert!(again.starts_with("HTTP/1.1 200"), "{again}");
}
