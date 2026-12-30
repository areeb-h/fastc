//! std.http request tasks (ADR 0107 slice C2): a handler that sleeps is
//! parked and the worker serves others meanwhile; a client that goes away
//! cancels its handler; a worker with every task slot taken answers 503.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
#[path = "std_http_tasks/cancel.rs"]
mod cancel;

#[cfg(target_os = "linux")]
#[path = "std_http_tasks/backpressure.rs"]
mod backpressure;

#[cfg(target_os = "linux")]
#[path = "std_http_tasks/held.rs"]
mod held;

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

// A boundary probe can run the same generated executable with different
// environment-supplied limits. Its files survive until all probes have ended.
struct CompiledApp {
    dir: std::path::PathBuf,
}

impl Drop for CompiledApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Server {
    child: Option<Child>,
    port: u16,
    app: Arc<CompiledApp>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Server {
    /// Waits for a `serve_count` server to end by itself.
    fn finish(mut self) -> Output {
        let deadline = Instant::now() + Duration::from_secs(12);
        while self.child.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "finite server did not drain");
            std::thread::sleep(Duration::from_millis(10));
        }
        self.child.take().unwrap().wait_with_output().unwrap()
    }
}

/// Builds the app (`--debug` adds ASan, UBSan and the leak tracker) and
/// runs it; `count` -1 serves until killed.
fn start(name: &str, debug: bool, nap_ms: u64, count: i64) -> Server {
    start_source(name, APP, debug, nap_ms, count)
}

fn start_source(name: &str, source: &str, debug: bool, nap_ms: u64, count: i64) -> Server {
    start_app(&build_source(name, source, debug), nap_ms, count, &[])
}

fn build_source(name: &str, source: &str, debug: bool) -> Arc<CompiledApp> {
    let dir = std::env::temp_dir().join(format!("fastc-std-http-tasks-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = Arc::new(CompiledApp { dir });
    let (src, bin) = (app.dir.join("app.fc"), app.dir.join("app"));
    std::fs::write(&src, source).unwrap();
    let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
    build.env_remove("FASTC_STRICT").arg("build").arg(&src).arg("-o").arg(&bin);
    if debug {
        build.arg("--debug");
    }
    let built = build.output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    app
}

fn start_app(app: &Arc<CompiledApp>, nap_ms: u64, count: i64, extra: &[(&str, &str)]) -> Server {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(app.dir.join("app")).current_dir(&app.dir)
        .env("PORT", port.to_string()).env("NAP_MS", nap_ms.to_string())
        .env("COUNT", count.to_string()).envs(extra.iter().copied())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let server = Server { child: Some(child), port, app: Arc::clone(app) };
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

/// A handler lambda whose call's argument sleeps runs as a task of its own,
/// not in the server loop: the sleeps overlap, what it captures stays alive
/// while it is parked, and a cancelled one releases it (a debug build).
#[test]
fn a_sleep_in_a_handler_calls_argument_still_overlaps() {
    let source = APP
        .replace("fn app(r: Request) -> Response = match r.path {\n    \"/now\" => text(200, \"now\")\n    _ => nap(r)\n}\n",
            "fn slow(r: Request, tag: str) -> str {\n    sleep(milliseconds(env(\"NAP_MS\")))\n    print(\"finished {r.path}\")\n    \"{tag} {r.path}\"\n}\n")
        .replace("    count = env(\"COUNT\")\n", "    count = env(\"COUNT\")\n    tag = \"slept at\".repeat(1)\n")
        .replace("serve(l, app)", "serve(l, r => text(200, slow(r, tag)))")
        .replace("serve_count(l, count, app)", "serve_count(l, count, r => text(200, slow(r, tag)))");
    assert!(source.contains("text(200, slow(r, tag))") && source.contains("tag = ") && !source.contains("fn app("));
    let server = start_source("nested", &source, true, 300, 3);
    let gone = send(server.port, "/gone");
    std::thread::sleep(Duration::from_millis(100));
    drop(gone);
    let started = Instant::now();
    let sleepers: Vec<TcpStream> = (0..3).map(|i| send(server.port, &format!("/nap{i}"))).collect();
    for (i, s) in sleepers.into_iter().enumerate() {
        let got = answer(s);
        assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("slept at /nap{i}")), "{got}");
    }
    // One worker: three 300 ms sleeps one after another would take 0.9 s.
    assert!(started.elapsed() < Duration::from_millis(700), "the sleeps took {:?}", started.elapsed());
    let out = server.finish();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "exit {:?}\n{stdout}\n{stderr}", out.status);
    let mut finished: Vec<&str> = stdout.lines().filter(|l| l.starts_with("finished ")).collect();
    finished.sort();
    assert_eq!(finished, ["finished /nap0", "finished /nap1", "finished /nap2"], "{stdout}");
}

/// The same through a function value chosen at run time: the dispatch's
/// variant that does more than call a function runs as the task.
#[test]
fn a_sleep_in_a_chosen_handlers_argument_still_overlaps() {
    let source = APP
        .replace("fn app(r: Request) -> Response = match r.path {\n    \"/now\" => text(200, \"now\")\n    _ => nap(r)\n}\n",
            "fn slow(r: Request) -> str {\n    sleep(milliseconds(env(\"NAP_MS\")))\n    \"slept at {r.path}\"\n}\n\nfn quick(r: Request) -> Response = text(200, \"quick\")\n")
        .replace("    count = env(\"COUNT\")\n", "    count = env(\"COUNT\")\n    h = if count > 1000 then quick else (r => text(200, slow(r)))\n")
        .replace("serve(l, app)", "serve(l, h)")
        .replace("serve_count(l, count, app)", "serve_count(l, count, h)");
    assert!(source.contains("serve(l, h)") && source.contains("h = if") && !source.contains("fn app("));
    let server = start_source("chosen", &source, false, 300, -1);
    let started = Instant::now();
    let sleepers: Vec<TcpStream> = (0..3).map(|i| send(server.port, &format!("/nap{i}"))).collect();
    for (i, s) in sleepers.into_iter().enumerate() {
        let got = answer(s);
        assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("slept at /nap{i}")), "{got}");
    }
    assert!(started.elapsed() < Duration::from_millis(700), "the sleeps took {:?}", started.elapsed());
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

/// Handlers waiting while std.json reads an array (a `json(check: …)`
/// function that sleeps): each one's elements stay its own, and those of a
/// cancelled one are released.
#[test]
fn handlers_waiting_inside_a_decoder_keep_their_own_elements() {
    let source = APP.replace("fn nap(r: Request) -> Response {\n", r#"import std.json.{decode}

type Item(name: str) json(check: wait)

fn wait(_i: Item) -> str? {
    sleep(milliseconds(env("NAP_MS")))
    none
}

fn nap(r: Request) -> Response {
    one = "{{\"name\":\"{r.path}\"}}"
    xs: [Item] = decode("[{one},{one},{one}]") catch e => return text(400, "{e}")
    text(200, xs.map(x => x.name).join(" "))
}

fn unused(r: Request) -> Response {
"#);
    assert!(source.contains("xs: [Item]"));
    // Six replies: the three clients that go away give theirs back.
    let server = start_source("decoder", &source, true, 60, 6);
    for round in 0..2 {
        let mut kept = Vec::new();
        for i in 0..3 {
            kept.push(send(server.port, &format!("/kept{i}")));
            std::thread::sleep(Duration::from_millis(15));
            if round == 0 { drop(send(server.port, &format!("/gone{i}"))); }
        }
        for (i, s) in kept.into_iter().enumerate() {
            let got = answer(s);
            assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("\r\n\r\n/kept{i} /kept{i} /kept{i}")), "{got}");
        }
    }
    let out = server.finish();
    assert!(out.status.success(), "exit {:?}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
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

fn limited(name: &str, options: &str, nap: u64, count: i64) -> Server {
    let source = APP.replace("serve_count(l, count, app)", &format!("serve_count(l, count, app, {options})"));
    start_source(name, &source, true, nap, count)
}

fn drained(server: Server) -> String {
    let out = server.finish();
    assert!(out.status.success(), "{:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.ends_with("done\n"), "{text}");
    text
}

#[test]
fn handler_timeout_cancels_and_returns_capacity_before_the_next_request() {
    let source = APP.replace("serve_count(l, count, app)", "serve_count(l, count, app, max_in_flight: 1, handler_timeout_ms: 150)")
        .replace("    sleep(milliseconds(env(\"NAP_MS\")))", "    sleep(milliseconds(if r.path == \"/late\" then env(\"NAP_MS\") else 1))");
    let server = start_source("deadline", &source, true, 5000, 3);
    let start = Instant::now();
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s.write_all(b"GET /late HTTP/1.1\r\nhost: x\r\n\r\nGET /now HTTP/1.1\r\nhost: x\r\n\r\n").unwrap();
    let got = answer(s);
    assert!(got.starts_with("HTTP/1.1 504 Gateway Timeout") && got.to_ascii_lowercase().contains("connection: close"), "{got}");
    assert_eq!(got.matches("HTTP/1.1").count(), 1);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(answer(send(server.port, "/now")).ends_with("now"));
    // A /now response does not remain parked. A sleeping handler must
    // acquire and hold the sole task slot released by the deadline.
    let recovered = answer(send(server.port, "/recovered"));
    assert!(recovered.starts_with("HTTP/1.1 200") && recovered.ends_with("slept at /recovered"), "{recovered}");
    assert_eq!(drained(server), "finished /recovered\ndone\n");
}

#[test]
fn one_slot_rejects_a_second_request_then_drains_two_pipelined_replies() {
    let server = limited("one-slot", "max_in_flight: 1", 450, 4);
    let s = parked(&server, true);
    let busy = answer(send(server.port, "/excess"));
    assert!(busy.starts_with("HTTP/1.1 503") && busy.to_ascii_lowercase().contains("retry-after: 1"), "{busy}");
    let got = answer(s);
    assert_eq!(got.matches("HTTP/1.1 200").count(), 2, "{got}");
    assert!(got.contains("slept at /slowHTTP/1.1 200") && got.ends_with("now"), "{got}");
    assert_eq!(drained(server), "finished /slow\ndone\n");
}

#[test]
fn frame_limits_reject_before_running_any_user_code() {
    for (name, option) in [("request-bytes", "max_frame_bytes_per_request: 1"), ("worker-bytes", "max_worker_frame_bytes: 1")] {
        let source = APP.replace("serve_count(l, count, app)", &format!("serve_count(l, count, app, {option})"))
            .replace("    label =", "    print(\"started\")\n    label =");
        let server = start_source(name, &source, true, 10, 1);
        let busy = answer(send(server.port, "/too-large"));
        assert!(busy.starts_with("HTTP/1.1 503") && busy.to_ascii_lowercase().contains("retry-after: 1"), "{busy}");
        assert_eq!(drained(server), "done\n");
    }
}

// Unlike the finite-reply rejection fixture, these exchanges must deliver
// their complete response and close normally, not truncate at a read timeout.
fn checked_answer(mut s: TcpStream) -> String {
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn check_busy(got: &str) {
    assert!(got.starts_with("HTTP/1.1 503") && got.to_ascii_lowercase().contains("retry-after: 1"), "{got}");
}

fn check_nap(got: &str, path: &str) {
    assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("slept at {path}")), "{got}");
}

#[test]
fn worker_frame_bytes_are_aggregate_and_recover_on_each_exit() {
    let source = APP.replace("serve_count(l, count, app)", r#"serve_count(l, count, app, max_in_flight: 8, max_worker_frame_bytes: env("WORKER"), handler_timeout_ms: env("TIMEOUT"))"#)
        .replace("    label =", "    print(\"started {r.path}\")\n    label =")
        .replace("    sleep(milliseconds(env(\"NAP_MS\")))", r#"    delay = if r.path == "/cancel" or r.path == "/late" then env("NAP_MS") else if r.path == "/complete" then 1500 else 1
    sleep(milliseconds(delay))"#);

    for debug in [false, true] {
        let app = build_source(if debug { "worker-budget-debug" } else { "worker-budget-opt" }, &source, debug);
        let launch = |worker: u64, timeout: u64, count: i64| {
            let worker = worker.to_string();
            let timeout = timeout.to_string();
            start_app(&app, 15000, count, &[("WORKER", &worker), ("TIMEOUT", &timeout)])
        };
        // Do not hard-code a frame size or trust a cost from another C
        // compiler/profile. Find the minimum byte ceiling at which this
        // exact generated handler can run, with one request in the worker.
        let admits = |worker| {
            let server = launch(worker, 30000, 1);
            let got = checked_answer(send(server.port, "/probe"));
            let log = drained(server);
            if got.starts_with("HTTP/1.1 200") {
                check_nap(&got, "/probe");
                assert_eq!(log, "started /probe\nfinished /probe\ndone\n");
                true
            } else {
                check_busy(&got);
                assert_eq!(log, "done\n", "rejected handler entered");
                false
            }
        };
        let (mut below, mut exact) = (1, 1_048_576);
        assert!(!admits(below) && admits(exact));
        while exact - below > 1 {
            let mid = below + (exact - below) / 2;
            if admits(mid) { exact = mid; } else { below = mid; }
        }
        assert_eq!(exact % 16, 0, "frame charges are 16-byte rounded");
        eprintln!("std.http worker frames: debug={debug}, one handler needs {exact} reserved bytes");

        // Eight task slots, but exactly enough bytes for one request.
        // Both excess requests fit individually; the aggregate budget alone
        // must refuse them before any handler code runs.
        let server = launch(exact, 30000, 6);
        let mut cancelled = parked_at(&server, "/cancel", false);
        check_busy(&checked_answer(send(server.port, "/excess")));
        cancelled.shutdown(std::net::Shutdown::Write).unwrap();
        let mut rest = Vec::new();
        cancelled.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "cancelled handler answered");

        let completed = parked_at(&server, "/complete", false);
        check_busy(&checked_answer(send(server.port, "/excess")));
        check_nap(&checked_answer(completed), "/complete");
        check_nap(&checked_answer(send(server.port, "/recovered")), "/recovered");
        assert_eq!(drained(server), "started /cancel\nstarted /complete\nfinished /complete\nstarted /recovered\nfinished /recovered\ndone\n");

        // A deadline is a separate terminal path. It must return the same
        // byte reservation, not only the count of occupied task slots.
        let server = launch(exact, 500, 2);
        let late = checked_answer(send(server.port, "/late"));
        assert!(late.starts_with("HTTP/1.1 504"), "{late}");
        check_nap(&checked_answer(send(server.port, "/recovered")), "/recovered");
        assert_eq!(drained(server), "started /late\nstarted /recovered\nfinished /recovered\ndone\n");
    }
}

#[test]
fn serve_count_reserves_the_final_reply_for_a_parked_task() {
    let server = start("one-reply", true, 300, 2);
    let slow = parked(&server, false);
    let extra = send(server.port, "/now");
    assert!(answer(slow).ends_with("slept at /slow"));
    assert!(answer(extra).is_empty());
    assert_eq!(drained(server), "finished /slow\ndone\n");
}

/// The first answer is sent after the same pump has dispatched /slow.
/// Wait for that answer instead of guessing how long admission took.
fn parked(server: &Server, trailing: bool) -> TcpStream {
    parked_at(server, "/slow", trailing)
}

fn parked_at(server: &Server, path: &str, trailing: bool) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let last = if trailing { "\r\nGET /now HTTP/1.1\r\nhost: x\r\n" } else { "" };
    s.write_all(format!("GET /now HTTP/1.1\r\nhost: x\r\n\r\nGET {path} HTTP/1.1\r\nhost: x\r\n{last}connection: close\r\n\r\n").as_bytes()).unwrap();
    read_now(&mut s);
    s
}

fn read_now(s: &mut TcpStream) {
    let mut prefix = Vec::new();
    while !prefix.ends_with(b"\r\n\r\nnow") {
        let mut byte = [0];
        s.read_exact(&mut byte).unwrap();
        prefix.push(byte[0]);
        assert!(prefix.len() < 4096);
    }
    assert!(prefix.starts_with(b"HTTP/1.1 200"));
}

#[test]
fn disconnect_releases_the_only_task_slot_and_reserved_reply_repeatedly() {
    const CANCELS: i64 = 3;
    let source = APP.replace("serve_count(l, count, app)", "serve_count(l, count, app, max_in_flight: 1)")
        .replace("    sleep(milliseconds(env(\"NAP_MS\")))", "    sleep(milliseconds(if r.path == \"/slow\" then env(\"NAP_MS\") else 1))");
    // Each /now and each admission refusal consumes a reply; the pipelined
    // /slow reserves one until disconnect. The last reply is /recovered.
    let server = start_source("disconnect-slot", &source, true, 15000, 2 * CANCELS + 1);
    for _ in 0..CANCELS {
        let mut s = parked(&server, false);
        // The refusal proves /slow really holds the only slot before we
        // disconnect; otherwise closing an unstarted request could pass.
        let busy = answer(send(server.port, "/excess"));
        assert!(busy.starts_with("HTTP/1.1 503") && busy.to_ascii_lowercase().contains("retry-after: 1"), "{busy}");
        // Wait for the worker to observe EOF and close its side, rather than
        // relying on a fixed sleep before testing another admission.
        s.shutdown(std::net::Shutdown::Write).unwrap();
        let mut rest = Vec::new();
        s.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "a cancelled handler answered: {:?}", String::from_utf8_lossy(&rest));
    }
    let recovered = answer(send(server.port, "/recovered"));
    assert!(recovered.starts_with("HTTP/1.1 200") && recovered.ends_with("slept at /recovered"), "{recovered}");
    // The debug process must drain cleanly: no cancelled user body may
    // continue, and the leak tracker must see all frames released.
    assert_eq!(drained(server), "finished /recovered\ndone\n");
}

#[test]
fn a_second_sleep_does_not_renew_the_original_deadline() {
    let source = APP.replace("serve_count(l, count, app)", "serve_count(l, count, app, handler_timeout_ms: 300)")
        .replace("    sleep(milliseconds(env(\"NAP_MS\")))", "    sleep(milliseconds(200))\n    sleep(milliseconds(200))");
    let server = start_source("rearm", &source, true, 0, 1);
    let got = answer(send(server.port, "/twice"));
    assert!(got.starts_with("HTTP/1.1 504"), "{got}");
    assert_eq!(drained(server), "done\n");
}

#[test]
fn unbounded_resumable_recursion_is_rejected_before_entry() {
    let source = APP.replace("_ => nap(r)", "_ => recurse(r, 2)")
        .replace("fn nap(r:", r#"fn recurse(r: Request, n: int) -> Response {
    print("entered")
    if n == 0 {
        return nap(r)
    }
    recurse(r, n - 1)
}

fn nap(r:"#);
    let server = start_source("recursion", &source, true, 10, 1);
    let got = answer(send(server.port, "/recurse"));
    assert!(got.starts_with("HTTP/1.1 503"), "{got}");
    assert_eq!(drained(server), "done\n");
}

#[test]
fn invalid_limits_fail_at_startup_even_when_no_request_is_expected() {
    let source = APP.replace("serve_count(l, count, app)", r#"serve_count(l, count, app, max_in_flight: env("SLOTS"), handler_timeout_ms: env("TIMEOUT"), max_frame_bytes_per_request: env("REQUEST"), max_worker_frame_bytes: env("WORKER"))"#);
    let server = start_source("invalid", &source, false, 1, -1);
    let run = |key: &str, value: i32| Command::new(server.app.dir.join("app"))
        .env("PORT", "0").env("COUNT", "0").env("SLOTS", "1024").env("TIMEOUT", "1")
        .env("REQUEST", "1").env("WORKER", "1").env(key, value.to_string())
        .output().unwrap();
    assert!(run("SLOTS", 1).status.success());
    for (key, value, msg) in [
        ("SLOTS", 0, "max_in_flight"), ("SLOTS", 1025, "max_in_flight"),
        ("TIMEOUT", 0, "handler_timeout_ms"), ("REQUEST", -1, "max_frame_bytes_per_request"),
        ("WORKER", 0, "max_worker_frame_bytes"),
    ] {
        let out = run(key, value);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && stderr.contains(msg), "{key} {value}: {stderr}");
    }
}

#[test]
fn live_server_drains_more_than_one_turn_of_waiting_handlers() {
    const N: usize = 128;
    let server = start("burst", false, 100, N as i64);
    let mut sockets: Vec<_> = (0..N).map(|_| {
        let s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s
    }).collect();
    let start = Instant::now();
    for (i, s) in sockets.iter_mut().enumerate() {
        write!(s, "GET /r{i} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").unwrap();
    }
    for (i, s) in sockets.into_iter().enumerate() {
        let got = answer(s);
        assert!(got.starts_with("HTTP/1.1 200") && got.ends_with(&format!("slept at /r{i}")), "{got}");
    }
    let elapsed = start.elapsed();
    assert_eq!(drained(server).matches("finished /r").count(), N);
    eprintln!("std.http: {N} preconnected requests, 100 ms sleep, 1 worker, all replies checked, {elapsed:.2?}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_due_timer_gets_a_turn_between_ready_socket_batches() {
    const N: usize = 129;
    // Use synchronous gates only in this fixture. They put all 129 requests
    // in the kernel before the first poll and let the timer become due while
    // servicing that poll. No upper bound on shared CI wall time.
    let source = APP
        .replace("import std.net.{listen}", "import std.net.{listen}\nimport std.fs.{exists, write_text}")
        .replace("fn app(r:", r#"extern "stdio.h" {
    fn getchar() -> c_int
}

fn gate(marker: str) {
    if not exists(marker) {
        write_text(marker, "ready") catch e => panic("marker: {e}")
        if getchar() != 120 {
            panic("expected gate release")
        }
    }
}

fn work() -> Response {
    gate("work-started")
    print("work")
    text(200, "work")
}

fn app(r:"#)
        .replace("_ => nap(r)", "\"/work\" => work()\n    _ => nap(r)")
        .replace("    label =", "    gate(\"timer-started\")\n    label =");

    fn wait_for(server: &Server, name: &str) {
        let path = server.app.dir.join(name);
        let until = Instant::now() + Duration::from_secs(5);
        while !path.exists() {
            assert!(Instant::now() < until, "did not reach {name}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    for debug in [false, true] {
        let name = if debug { "batch-debug" } else { "batch-opt" };
        // One keep-alive acknowledgement and one work reply per socket,
        // plus exactly one timer reply.
        let mut server = start_source(name, &source, debug, 500, (2 * N + 1) as i64);
        let mut control = server.child.as_mut().unwrap().stdin.take().unwrap();
        let mut clients: Vec<_> = (0..N).map(|_| {
            let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.write_all(b"GET /now HTTP/1.1\r\nhost: x\r\n\r\n").unwrap();
            read_now(&mut s);
            s
        }).collect();
        let timer = send(server.port, "/timer");
        wait_for(&server, "timer-started");
        for s in &mut clients {
            s.write_all(b"GET /work HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").unwrap();
        }
        control.write_all(b"x").unwrap();
        wait_for(&server, "work-started");
        std::thread::sleep(Duration::from_millis(550));
        control.write_all(b"x").unwrap();
        drop(control);
        check_nap(&checked_answer(timer), "/timer");
        for s in clients {
            let got = checked_answer(s);
            assert!(got.starts_with("HTTP/1.1 200") && got.ends_with("work"), "{got}");
        }
        let log = drained(server);
        let (before, after) = log.split_once("finished /timer\n").expect("timer did not resume");
        let first = before.lines().count();
        assert!((1..=64).contains(&first), "timer ran after {first} ready sockets");
        assert_eq!(before, "work\n".repeat(first));
        assert_eq!(after, "work\n".repeat(N - first) + "done\n");
        eprintln!("std.http debug={debug}: timer resumed after {first} of {N} ready sockets");
    }
}

/// A handler lambda that reads `mut` parameters and does more than call
/// is lifted into a task function: it gets copies of what it reads, as a
/// stored function value does, since a parked task can outlive the
/// caller's variables. It used to stop the compiler.
const MUT_CAPTURES: &str = r#"import std.http.{Request, Response, text, serve_count}
import std.net.{Conn, listen, port, connect, read, write}
import std.time.{sleep, milliseconds}

fn client(port: int, request: str) -> Conn {
    c = connect("127.0.0.1", port) catch e => panic("connect: {e}")
    write(c, request.bytes()) catch e => panic("write: {e}")
    c
}

fn slow(r: Request, n: int, xs: [str]) -> Response {
    sleep(milliseconds(5))
    text(200, "n={n} x={xs[0]} {r.path}\n")
}

fn run(n: mut int, xs: mut [str]) {
    l = listen("127.0.0.1", 0) catch e => panic("listen: {e}")
    at = port(l)
    a = client(at, "GET /one HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n")
    b = client(at, "GET /two HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n")
    serve_count(l, 2, r => if n > 0 then slow(r, n, xs) else text(500, "{xs[0]}")) catch e => panic("serve: {e}")
    n = 100
    xs = ["after"]
    for c in [a, b] {
        got = read(c, 65536) catch none
        if let bytes = got {
            s = bytes.to_str() catch "?"
            print(s.split("\r\n").filter(it.starts_with("n=")))
        }
    }
}

fn main() {
    mut k = 1
    mut w = ["w{k}"]
    run(k, w)
    print(k, w[0])
}
"#;

#[test]
fn a_handler_reading_mut_parameters_gets_copies() {
    let app = build_source("mut-captures", MUT_CAPTURES, true);
    let out = Command::new(app.dir.join("app")).current_dir(&app.dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, "[\"n=1 x=w1 /one\\n\"]\n[\"n=1 x=w1 /two\\n\"]\n100 after\n");
}

/// A handler that panics after it was parked and resumed is answered 500
/// before the process ends (ADR 0121), in debug and release builds.
#[test]
fn a_handler_panicking_after_a_sleep_is_answered_500() {
    let source = APP.replace("    print(\"finished {r.path}\")\n", "    if r.path == \"/late\" {\n        panic(\"late failure\")\n    }\n    print(\"finished {r.path}\")\n");
    assert_ne!(source, APP);
    for debug in [false, true] {
        let server = start_source(if debug { "late-debug" } else { "late" }, &source, debug, 50, -1);
        let got = answer(send(server.port, "/late"));
        assert!(got.starts_with("HTTP/1.1 500 Internal Server Error\r\n") && got.ends_with("\r\n\r\n500 Internal Server Error\n"), "{got:?}");
        let out = server.finish();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "{stderr}");
        assert!(stderr.contains("late failure"), "{stderr}");
    }
}
