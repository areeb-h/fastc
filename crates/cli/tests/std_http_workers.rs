//! `serve_workers` (ADR 0048): several processes on one port, a killed
//! worker replaced, SIGTERM stopping them all, failures at start, and
//! requests that panic, which never stop the server.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const APP: &str = r#"import std.http.{Request, Response, text, serve_workers}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

extern "unistd.h" {
    fn getpid() -> c_int
}

fn env_int(name: str) -> int {
    raw = getenv(name) catch panic("{name} is unset")
    (raw.to_str() catch "").to_int() catch panic("{name} isn't a number")
}

fn worker() -> fn(Request) -> Response {
    me = getpid().to(int)
    if env_int("FAIL") == 1 {
        panic("setup failed")
    }
    r => answer(me, r)
}

# `/boom` panics, as a request reaching a bug would.
fn answer(me: int, r: Request) -> Response = text(200, if r.path == "/boom" then "{[me][r.path.byte_count()]}" else "{me}")

fn main() {
    serve_workers("127.0.0.1", env_int("PORT"), 3, worker) catch e => panic("serve_workers: {e}")
    print("stopped")
}
"#;

struct App {
    dir: std::path::PathBuf,
    bin: std::path::PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn build(name: &str) -> App {
    let dir = std::env::temp_dir().join(format!("fastc-http-workers-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, bin) = (dir.join("app.fc"), dir.join("app"));
    std::fs::write(&src, APP).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    App { dir, bin }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn run(app: &App, port: u16, fail: bool) -> Child {
    Command::new(&app.bin).env("PORT", port.to_string()).env("FAIL", if fail { "1" } else { "0" })
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

fn signal(pid: u32, sig: &str) {
    assert!(Command::new("kill").arg(sig).arg(pid.to_string()).status().unwrap().success());
}

fn alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// The pid of the worker that answered one request on a new connection.
fn ask(port: u16) -> Option<u32> {
    ask_path(port, "/")
}

fn ask_path(port: u16, path: &str) -> Option<u32> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    out.rsplit("\r\n\r\n").next()?.trim().parse().ok()
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for `child` to exit, killing it after 10 seconds.
fn finish(mut child: Child) -> Output {
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the parent didn't exit");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

#[test]
#[cfg(target_os = "linux")]
fn workers_share_a_port_are_replaced_and_stop_on_sigterm() {
    let app = build("life");
    let port = free_port();
    let parent = run(&app, port, false);
    wait_for("the workers", || ask(port).is_some());

    // Several workers answer on the one port.
    let mut seen = BTreeSet::new();
    for _ in 0..60 {
        seen.extend(ask(port));
    }
    assert!(seen.len() >= 2, "only one worker answered: {seen:?}");
    assert!(!seen.contains(&parent.id()), "the parent answered");

    // A worker killed with SIGKILL is replaced by a new one.
    let victim = *seen.iter().next().unwrap();
    signal(victim, "-KILL");
    wait_for("a new worker", || ask(port).is_some_and(|p| !seen.contains(&p)));
    for _ in 0..30 {
        assert_ne!(ask(port), Some(victim), "a killed worker answered");
    }

    // SIGTERM to the parent stops every worker, and serve_workers returns.
    let mut workers: BTreeSet<u32> = (0..60).filter_map(|_| ask(port)).collect();
    workers.extend(seen.iter().filter(|&&p| p != victim));
    signal(parent.id(), "-TERM");
    let out = finish(parent);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "stopped\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains(&format!("worker {victim} was killed by signal 9")), "{stderr}");
    wait_for("the workers to exit", || workers.iter().all(|&p| !alive(p)));
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "something still listens");
}

#[test]
#[cfg(target_os = "linux")]
fn a_setup_that_always_fails_stops_the_parent() {
    let app = build("failing");
    let out = finish(run(&app, free_port(), true));
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("exited within a second of starting, 3 times in a row"), "{stderr}");
    assert!(stderr.contains("serve_workers: WorkersFailing"), "{stderr}");
}

#[test]
#[cfg(target_os = "linux")]
fn requests_that_panic_restart_workers_and_never_stop_the_server() {
    let app = build("panics");
    let port = free_port();
    let mut parent = run(&app, port, false);
    wait_for("the workers", || ask(port).is_some());
    // Each panic ends the worker that read it; more of them, faster than
    // a startup failure would be counted, still leave a server answering.
    for _ in 0..12 {
        assert_eq!(ask_path(port, "/boom"), None);
        wait_for("a worker", || ask(port).is_some());
    }
    assert!(parent.try_wait().unwrap().is_none(), "the parent stopped");
    signal(parent.id(), "-TERM");
    let out = finish(parent);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && !stderr.contains("WorkersFailing"), "{stderr}");
    assert!(stderr.contains("index 5 out of bounds"), "{stderr}");
}

#[test]
#[cfg(target_os = "linux")]
fn a_port_in_use_fails_before_any_worker_starts() {
    let app = build("taken");
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let out = finish(run(&app, taken.local_addr().unwrap().port(), false));
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("serve_workers: AddressInUse"), "{stderr}");
    assert!(!stderr.contains("std.http: worker"), "a worker started: {stderr}");
}
