//! `serve_workers` (ADR 0048): several processes on one port, a killed
//! worker replaced, SIGTERM stopping them all, failures at start, and
//! requests that panic, which never stop the server, and an idle worker
//! that sleeps instead of polling.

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
    build_source(name, APP)
}

fn build_source(name: &str, source: &str) -> App {
    let dir = std::env::temp_dir().join(format!("fastc-http-workers-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, bin) = (dir.join("app.fc"), dir.join("app"));
    std::fs::write(&src, source).unwrap();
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
    reply(port, path)?.rsplit("\r\n\r\n").next()?.trim().parse().ok()
}

/// The whole answer to one request on a new connection.
fn reply(port: u16, path: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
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
    // Each panic is answered 500, then ends the worker that read it (ADR
    // 0121); more of them, faster than a startup failure would be
    // counted, still leave a server answering.
    for _ in 0..12 {
        let answer = reply(port, "/boom").unwrap_or_default();
        assert!(answer.starts_with("HTTP/1.1 500 Internal Server Error\r\n") && answer.ends_with("\r\n\r\n500 Internal Server Error\n"), "{answer:?}");
        wait_for("a worker", || ask(port).is_some());
    }
    assert!(parent.try_wait().unwrap().is_none(), "the parent stopped");
    signal(parent.id(), "-TERM");
    let out = finish(parent);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && !stderr.contains("WorkersFailing"), "{stderr}");
    assert!(stderr.contains("index 5 out of bounds"), "{stderr}");
}

/// A worker that keeps ending soon after it starts waits longer each
/// time before it is started again, up to a second, and its exits are
/// logged at most once a second; the server still answers after.
#[test]
#[cfg(target_os = "linux")]
fn a_worker_that_keeps_panicking_is_started_again_after_growing_waits() {
    let app = build_source("backoff", &APP.replace("env_int(\"PORT\"), 3, worker)", "env_int(\"PORT\"), 1, worker)"));
    let port = free_port();
    let parent = run(&app, port, false);
    wait_for("the worker", || ask(port).is_some());
    let started = Instant::now();
    let mut panics = 0;
    while started.elapsed() < Duration::from_secs(3) {
        if reply(port, "/boom").is_some_and(|a| a.starts_with("HTTP/1.1 500 ")) {
            panics += 1;
        }
    }
    assert!((3..30).contains(&panics), "{panics} panics in 3 s");
    wait_for("a worker", || ask(port).is_some());
    signal(parent.id(), "-TERM");
    let out = finish(parent);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && !stderr.contains("WorkersFailing"), "{stderr}");
    assert!(stderr.contains("; starting another in 1000 ms"), "{stderr}");
    assert!(stderr.matches("; starting another").count() <= 6, "{stderr}");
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

/// A process that joins the workers' port with SO_REUSEPORT: it binds,
/// then counts the connections it is handed in two seconds.
const HIJACKER: &str = r#"#include <arpa/inet.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
int main(int argc, char **argv) {
    int fd = socket(AF_INET, SOCK_STREAM, 0), one = 1;
    struct sockaddr_in sa = { .sin_family = AF_INET, .sin_port = htons(atoi(argv[1])) };
    inet_pton(AF_INET, "127.0.0.1", &sa.sin_addr);
    setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, sizeof one);
    if (bind(fd, (struct sockaddr *)&sa, sizeof sa) < 0 || listen(fd, 128) < 0) { puts("refused"); return 0; }
    puts("joined");
    fflush(stdout);
    fcntl(fd, F_SETFL, O_NONBLOCK);
    int got = 0;
    for (int i = 0; i < 200; i++) {
        int c;
        while ((c = accept(fd, NULL, NULL)) >= 0) { got++; close(c); }
        struct timespec ts = { 0, 10000000L };
        nanosleep(&ts, NULL);
    }
    printf("accepted %d\n", got);
    return 0;
}
"#;

#[test]
#[cfg(target_os = "linux")]
fn no_other_process_takes_the_workers_connections() {
    let app = build("hijack");
    let port = free_port();
    let parent = run(&app, port, false);
    wait_for("the workers", || ask(port).is_some());

    // A second copy of the server fails instead of joining the first.
    let out = finish(run(&app, port, false));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("serve_workers: AddressInUse"), "{stderr}");
    assert!(!stderr.contains("std.http: worker"), "a second worker started: {stderr}");

    // A socket that joins with SO_REUSEPORT itself is never handed one.
    let (src, bin) = (app.dir.join("hijack.c"), app.dir.join("hijack"));
    std::fs::write(&src, HIJACKER).unwrap();
    assert!(Command::new("cc").arg(&src).arg("-o").arg(&bin).status().unwrap().success());
    let mut hijacker = Command::new(&bin).arg(port.to_string()).stdout(Stdio::piped()).spawn().unwrap();
    let mut joined = [0u8; 7];
    hijacker.stdout.as_mut().unwrap().read_exact(&mut joined).unwrap();
    assert_eq!(&joined, b"joined\n");
    let mut workers = BTreeSet::new();
    for _ in 0..100 {
        workers.insert(ask(port).expect("a connection went unanswered"));
    }
    assert!(workers.len() >= 2, "only one worker answered: {workers:?}");
    let mut rest = String::new();
    hijacker.stdout.as_mut().unwrap().read_to_string(&mut rest).unwrap();
    hijacker.wait().unwrap();
    assert_eq!(rest, "accepted 0\n");

    signal(parent.id(), "-TERM");
    assert!(finish(parent).status.success());
}

/// In a container the supervising parent is PID 1. A worker checks that
/// its parent is the one that started it, not that the parent isn't 1,
/// or no worker would ever serve there (ADR 0068). `unshare` makes the
/// server PID 1 of a new PID namespace, as a container does.
#[test]
#[cfg(target_os = "linux")]
fn workers_serve_when_the_parent_is_pid_1() {
    let app = build("pid1");
    let port = free_port();
    let parent = Command::new("unshare").args(["-rpf", "--mount-proc"]).arg(&app.bin)
        .env("PORT", port.to_string()).env("FAIL", "0").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
        .expect("unshare is needed to run a server as PID 1");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut parent = parent;
    while ask(port).is_none() {
        if let Some(status) = parent.try_wait().unwrap() {
            let out = parent.wait_with_output().unwrap();
            panic!("the server as PID 1 stopped ({status}); user namespaces may be unavailable: {}", String::from_utf8_lossy(&out.stderr));
        }
        assert!(Instant::now() < deadline, "no worker answered with the parent as PID 1");
        std::thread::sleep(Duration::from_millis(20));
    }
    // `unshare` doesn't pass signals on: the server, its child, is told.
    let children = std::fs::read_to_string(format!("/proc/{0}/task/{0}/children", parent.id())).unwrap();
    let server: u32 = children.split_whitespace().next().expect("the server process").parse().unwrap();
    signal(server, "-TERM");
    let out = finish(parent);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains("exited with status 0"), "a worker took PID 1 for a dead parent: {stderr}");
}

/// One worker answering requests that arrive a few milliseconds apart.
const IDLE_APP: &str = r#"import std.http.{Request, Response, text, serve_workers}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn worker() -> fn(Request) -> Response = r => text(200, "ok")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    port = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve_workers("127.0.0.1", port, 1, worker) catch e => panic("serve_workers: {e}")
}
"#;

/// The CPU time a process has run, in nanoseconds, exactly.
fn cpu_ns(pid: u32) -> u64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/schedstat")).unwrap();
    stat.split_whitespace().next().unwrap().parse().unwrap()
}

/// A worker whose requests arrive further apart than its poll spin goes
/// to sleep after each one instead of polling for 100 us first (ADR 0048,
/// amended for the next release). It used to spin after every request,
/// so a worker with little to do, or one of more workers than free cores,
/// took CPU the load generator or another worker needed.
#[test]
#[cfg(target_os = "linux")]
fn a_worker_with_requests_far_apart_sleeps_instead_of_spinning() {
    let app = build_source("idle", IDLE_APP);
    let port = free_port();
    let parent = Command::new(&app.bin).env("PORT", port.to_string()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().unwrap();
    let mut s = None;
    wait_for("the worker", || {
        s = TcpStream::connect(("127.0.0.1", port)).ok();
        s.is_some()
    });
    let mut s = s.unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let children = std::fs::read_to_string(format!("/proc/{0}/task/{0}/children", parent.id())).unwrap();
    let worker: u32 = children.split_whitespace().next().expect("the worker process").parse().unwrap();
    let ask = |s: &mut TcpStream| {
        s.write_all(b"GET / HTTP/1.1\r\nhost: x\r\n\r\n").unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 512];
        while !got.ends_with(b"\r\n\r\nok") {
            let n = s.read(&mut buf).unwrap();
            assert!(n > 0, "the connection closed");
            got.extend_from_slice(&buf[..n]);
        }
    };
    for _ in 0..20 {
        ask(&mut s);
    }
    // The least of three batches, so a moment of load elsewhere on the
    // machine doesn't decide it.
    let batch = 100u64;
    let mut per_request_us = u64::MAX;
    for _ in 0..3 {
        let before = cpu_ns(worker);
        for _ in 0..batch {
            std::thread::sleep(Duration::from_millis(2));
            ask(&mut s);
        }
        per_request_us = per_request_us.min((cpu_ns(worker) - before) / batch / 1000);
    }
    signal(parent.id(), "-TERM");
    assert!(finish(parent).status.success());
    // A spin polls for 100 us of CPU after each request, on top of
    // answering it. Measured on a shared 4-CPU VM: about 190 us per
    // request with the spin, 90 without; most of the 90 is the wakeup.
    assert!(per_request_us < 120, "the worker ran {per_request_us} us of CPU per request");
}

/// `listen_workers` binds first, so the program knows the port (0 here)
/// before serving; MODE 1 binds twice and MODE 2 gives `serve` a port as
/// well as the listener, both refused.
const BOUND: &str = r#"import std.http.{Request, Response, Route, text, get, serve, listen_workers, port}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

extern "unistd.h" {
    fn getpid() -> c_int
}

fn mode() -> int {
    raw = getenv("MODE") catch panic("MODE is unset")
    (raw.to_str() catch "").to_int() catch panic("MODE isn't a number")
}

type Gone(id: int)

fn me(s: int, r: Request, p: [str]) -> Response = text(200, "{s}")

fn routes() -> [Route[int, Gone]] = [get("/", me)]

fn main() {
    w = listen_workers("127.0.0.1", 0, workers: 3) catch e => panic("listen_workers: {e}")
    print("{port(w)}")
    if mode() == 1 {
        again = listen_workers("127.0.0.1", 0, workers: 3) catch e => panic("listen_workers: {e}")
        print("{port(again)}")
    }
    p = if mode() == 2 then 9000 else 8080
    serve(routes: routes(), state: () => getpid().to(int), errors: e => text(500, "gone {e.id}"), port: p, listener: w) catch e => panic("serve: {e}")
    print("stopped")
}
"#;

fn run_mode(app: &App, mode: u8) -> Child {
    Command::new(&app.bin).env("MODE", mode.to_string()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

#[test]
#[cfg(target_os = "linux")]
fn a_listener_bound_first_is_served_by_every_worker() {
    let app = build_source("bound", BOUND);
    let mut child = run_mode(&app, 0);
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.as_mut().unwrap()), &mut line).unwrap();
    let port: u16 = line.trim().parse().unwrap_or_else(|_| panic!("no port printed: {line:?}"));
    assert_ne!(port, 0);
    // Every worker has its own socket on Linux: all three must answer, so
    // none of the sockets the listener holds is left unserved.
    let mut pids = BTreeSet::new();
    wait_for("three workers to answer", || {
        pids.extend(ask(port));
        pids.len() == 3
    });
    signal(child.id(), "-TERM");
    let out = finish(child);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("stopped"));
}

#[test]
#[cfg(target_os = "linux")]
fn binding_twice_or_naming_a_port_with_a_listener_is_refused() {
    let app = build_source("bound-refused", BOUND);
    let out = finish(run_mode(&app, 1));
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("listen_workers was called again"), "{stderr}");
    let out = finish(run_mode(&app, 2));
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("give those to `listen_workers`"), "{stderr}");
}

/// Keep two connections to each worker. Counting random new connections
/// would test the kernel's distribution instead of admission per worker.
#[test]
#[cfg(target_os = "linux")]
fn route_task_limit_is_local_to_each_worker_and_recovers() {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader};

    const SOURCE: &str = r#"import std.http.{Request, Response, Route, text, get, serve, listen_workers, port}
import std.time.{sleep, milliseconds}

extern "unistd.h" {
    fn getpid() -> c_int
}

type Gone(id: int)

fn me(s: int, r: Request, p: [str]) -> Response {
    if r.path == "/wait" {
        sleep(milliseconds(600))
    }
    text(200, "{s}")
}

fn routes() -> [Route[int, Gone]] = [get("/", me), get("/wait", me)]

fn main() {
    w = listen_workers("127.0.0.1", 0, workers: 4) catch e => panic("listen_workers: {e}")
    print("{port(w)}")
    serve(routes: routes(), state: () => getpid().to(int), errors: e => text(500, "gone {e.id}"), listener: w, max_in_flight: 1, handler_timeout_ms: 3000) catch e => panic("serve: {e}")
}
"#;
    const WHO: &[u8] = b"GET / HTTP/1.1\r\nhost: x\r\n\r\n";
    const HOLD: &[u8] = b"GET /wait HTTP/1.1\r\nhost: x\r\n\r\n";
    type Socket = BufReader<TcpStream>;

    fn reply(s: &mut Socket, status: u16) -> String {
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert!(s.read_line(&mut headers).unwrap() > 0 && headers.len() <= 4096, "{headers}");
        }
        assert!(headers.starts_with(&format!("HTTP/1.1 {status} ")), "{headers}");
        let headers = headers.to_ascii_lowercase();
        if status == 503 {
            assert!(headers.contains("\r\nretry-after: 1\r\n"), "{headers}");
        }
        let len: usize = headers.lines().find_map(|l| l.strip_prefix("content-length: ")).unwrap().parse().unwrap();
        assert!(len <= 1024);
        let mut body = vec![0; len];
        s.read_exact(&mut body).unwrap();
        String::from_utf8(body).unwrap()
    }

    struct Supervisor(Option<Child>);
    impl Drop for Supervisor {
        fn drop(&mut self) {
            if let Some(child) = self.0.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
    let app = build_source("route-limit", SOURCE);
    let mut parent = Supervisor(Some(Command::new(&app.bin).stdout(Stdio::piped()).spawn().unwrap()));
    let mut line = String::new();
    let mut stdout = BufReader::new(parent.0.as_mut().unwrap().stdout.take().unwrap());
    stdout.read_line(&mut line).unwrap();
    let port = line.trim().parse::<u16>().unwrap();
    let mut by_pid: BTreeMap<u32, Vec<Socket>> = BTreeMap::new();
    for _ in 0..128 {
        let mut s = BufReader::new(TcpStream::connect(("127.0.0.1", port)).unwrap());
        s.get_ref().set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.get_mut().write_all(WHO).unwrap();
        let pid = reply(&mut s, 200).parse::<u32>().unwrap();
        let pair = by_pid.entry(pid).or_default();
        if pair.len() < 2 { pair.push(s); }
        if by_pid.len() == 4 && by_pid.values().all(|p| p.len() == 2) { break; }
    }
    assert_eq!(by_pid.len(), 4);
    assert!(by_pid.values().all(|p| p.len() == 2));
    // The first reply in each pipeline acknowledges the worker's turn.
    // One waiting handler must fit independently on all four workers.
    let pipeline = [WHO, HOLD].concat();
    for pair in by_pid.values_mut() {
        pair[0].get_mut().write_all(&pipeline).unwrap();
    }
    for (pid, pair) in &mut by_pid {
        assert_eq!(reply(&mut pair[0], 200), pid.to_string());
        pair[1].get_mut().write_all(HOLD).unwrap();
        reply(&mut pair[1], 503);
    }
    for (pid, pair) in &mut by_pid {
        assert_eq!(reply(&mut pair[0], 200), pid.to_string());
        pair[1].get_mut().write_all(WHO).unwrap();
        assert_eq!(reply(&mut pair[1], 200), pid.to_string());
    }
    drop(by_pid);
    let child = parent.0.take().unwrap();
    signal(child.id(), "-TERM");
    assert!(finish(child).status.success());
}
