//! std.par (ADR 0117, slices P0 and P1) at many thread counts.
//!
//! - Every `tests/golden/par_*.fc` program (not the `err_par_*` refusals,
//!   which golden.rs checks) is built once in release and once in debug
//!   (AddressSanitizer, UBSan, the leak tracker, -Werror), then each binary
//!   runs with FASTC_THREADS = 1, 2, 3, 7, 8 and the machine's count, with
//!   the cutoff on and off: the output, exit status and stderr must be the
//!   golden expectations every time.
//! - `tests/par/float_sums.fc` prints par.sum's and par.reduce's float
//!   results; each line must be bit-identical, at every thread count, to
//!   what `tests/par/float_oracle.py` computes from the ADR's text.
//! - An invalid FASTC_THREADS or FASTC_PAR_CUTOFF stops the program before
//!   `main` with exit code 2 and the value escaped; 1,024 threads start.
//! - `serve_workers` refuses to fork once the pool has started.
//!
//! ThreadSanitizer runs are `scripts/par-tsan.sh`; that programs without
//! std.par compile to the same C and binary as before is
//! `scripts/par-identity.sh`.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("fastc-par-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

/// Builds `src` (relative to the repository) into `exe`.
fn build(dir: &Dir, src: &str, exe: &Path, debug: bool) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.arg("build");
    if debug {
        cmd.arg("--debug");
    }
    let out = cmd.arg(src).arg("-o").arg(exe).current_dir(root())
        .env("FASTC_CACHE", dir.0.join("cache")).env("FASTC_STRICT", "1").output().unwrap();
    assert!(out.status.success(), "building {src}: {}", String::from_utf8_lossy(&out.stderr));
}

fn run(exe: &Path, threads: &str, cutoff: &str) -> Output {
    Command::new(exe).current_dir(root()).env("FASTC_THREADS", threads).env("FASTC_PAR_CUTOFF", cutoff)
        .output().unwrap()
}

/// FASTC_THREADS values: the ADR's list and the machine's count.
fn thread_counts() -> Vec<String> {
    let machine = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut counts: Vec<String> = ["1", "2", "3", "7", "8"].iter().map(|s| s.to_string()).collect();
    if !counts.contains(&machine.to_string()) {
        counts.push(machine.to_string());
    }
    counts
}

#[test]
fn par_goldens_at_every_thread_count() {
    let golden = root().join("tests/golden");
    let mut names: Vec<String> = std::fs::read_dir(&golden).unwrap().filter_map(|e| {
        let p = e.unwrap().path();
        let stem = p.file_stem()?.to_string_lossy().into_owned();
        (p.extension()? == "fc" && stem.starts_with("par_")).then_some(stem)
    }).collect();
    names.sort();
    assert!(names.len() >= 5, "expected the par_* golden programs");
    let dir = temp("goldens");
    let mut failures = Vec::new();
    for name in &names {
        let read = |ext: &str| std::fs::read_to_string(golden.join(format!("{name}.{ext}"))).ok();
        let want_out = read("out").unwrap_or_else(|| panic!("{name}: missing {name}.out"));
        let want_code: i32 = read("code").map_or(0, |c| c.trim().parse().unwrap());
        let want_err = read("stderr").unwrap_or_default();
        for debug in [false, true] {
            let exe = dir.0.join(format!("{name}-{debug}"));
            build(&dir, &format!("tests/golden/{name}.fc"), &exe, debug);
            for threads in thread_counts() {
                for cutoff in ["0", "1"] {
                    // Debug runs are slow: the cutoff off is the stronger check.
                    if debug && cutoff == "1" {
                        continue;
                    }
                    let out = run(&exe, &threads, cutoff);
                    let what = format!("{name} [{}, FASTC_THREADS={threads}, FASTC_PAR_CUTOFF={cutoff}]", if debug { "debug" } else { "release" });
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    if stdout != want_out {
                        failures.push(format!("{what}: stdout differs\n--- expected ---\n{want_out}--- actual ---\n{stdout}"));
                    }
                    if out.status.code() != Some(want_code) {
                        failures.push(format!("{what}: exit {:?}, expected {want_code}\n{stderr}", out.status.code()));
                    }
                    if want_err.is_empty() && !stderr.is_empty() {
                        failures.push(format!("{what}: unexpected stderr\n{stderr}"));
                    }
                    for line in want_err.lines().filter(|l| !l.is_empty()) {
                        if !stderr.contains(line) {
                            failures.push(format!("{what}: stderr is missing `{line}`\n{stderr}"));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} failure(s):\n\n{}", failures.len(), failures.join("\n\n"));
}

#[test]
fn float_orders_match_the_oracle() {
    let python = Command::new("python3").arg("-I").arg("tests/par/float_oracle.py").current_dir(root()).output();
    let Some(oracle) = python.ok().filter(|o| o.status.success()) else {
        eprintln!("skipped: python3 isn't available to run tests/par/float_oracle.py");
        return;
    };
    let oracle = String::from_utf8(oracle.stdout).unwrap();
    let want: Vec<u64> = oracle.lines().map(|l| l.parse::<f64>().unwrap().to_bits()).collect();
    assert!(want.len() > 50, "the oracle printed {} lines", want.len());
    let dir = temp("floats");
    let exe = dir.0.join("float_sums");
    build(&dir, "tests/par/float_sums.fc", &exe, false);
    for threads in thread_counts() {
        for cutoff in ["0", "1"] {
            let out = run(&exe, &threads, cutoff);
            assert!(out.status.success(), "{out:?}");
            let got: Vec<u64> = String::from_utf8(out.stdout).unwrap().lines().map(|l| l.parse::<f64>().unwrap().to_bits()).collect();
            assert_eq!(got.len(), want.len(), "FASTC_THREADS={threads}");
            for (i, (g, w)) in got.iter().zip(&want).enumerate() {
                assert_eq!(g, w, "line {} at FASTC_THREADS={threads}, FASTC_PAR_CUTOFF={cutoff}: {} is not the oracle's {}",
                    i + 1, f64::from_bits(*g), f64::from_bits(*w));
            }
        }
    }
}

#[test]
fn invalid_settings_stop_before_main() {
    let dir = temp("settings");
    let src = dir.0.join("hello.fc");
    std::fs::write(&src, "import std.par\n\nfn main() {\n    print(par.sum([1, 2, 3]))\n}\n").unwrap();
    let exe = dir.0.join("hello");
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("build").arg(&src).arg("-o").arg(&exe)
        .env("FASTC_CACHE", dir.0.join("cache")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    for good in ["1", "8", "1024"] {
        // The cutoff off: the pool starts FASTC_THREADS - 1 threads.
        let out = Command::new(&exe).env("FASTC_THREADS", good).env("FASTC_PAR_CUTOFF", "0").output().unwrap();
        assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(0), &b"6\n"[..]), "FASTC_THREADS={good}");
    }
    let cases: &[(&str, &str)] = &[("0", "'0'"), ("1025", "'1025'"), ("-1", "'-1'"), ("", "''"), (" 4", "' 4'"), ("4x", "'4x'"),
        ("+4", "'+4'"), ("08x", "'08x'"), ("99999999999", "'99999999999'"), ("a\u{1b}[31m", "'a\\x1b[31m'")];
    for (value, shown) in cases {
        let out = Command::new(&exe).env("FASTC_THREADS", value).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "FASTC_THREADS={value:?}: {stderr}");
        assert!(out.stdout.is_empty(), "FASTC_THREADS={value:?} ran main");
        assert!(stderr.contains(&format!("FASTC_THREADS must be a whole number from 1 to 1024, not {shown}")), "{value:?}: {stderr}");
    }
    let long = "7".repeat(100);
    let out = Command::new(&exe).env("FASTC_THREADS", &long).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).len() < 200, "a long value is cut");
    let out = Command::new(&exe).env("FASTC_PAR_CUTOFF", "2").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("FASTC_PAR_CUTOFF must be 0 (no cutoff, for tests) or 1 (the default), not '2'"));
}

/// `serve_workers` and std.par (section 6.2): a pool started before it
/// refuses the fork, which a child would lose its threads to; with
/// FASTC_THREADS=1 no pool starts, the workers fork, and each serves a
/// request that makes a `par` call (on its own thread, one by default).
#[test]
#[cfg(target_os = "linux")]
fn serve_workers_refuses_to_fork_a_started_pool() {
    use std::io::{Read, Write};
    let dir = temp("serve");
    let src = dir.0.join("app.fc");
    std::fs::write(&src, r#"import std.par
import std.http.{Request, Response, text, serve_workers}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn port() -> int {
    raw = getenv("PORT") catch panic("PORT is unset")
    (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
}

fn answer(r: Request) -> Response {
    n = r.path.byte_count()
    return text(200, "{par.sum(par.tabulate(20000, i => i + n))}")
}

fn worker() -> fn(Request) -> Response = answer

fn main() {
    print(par.sum(par.tabulate(20000, i => i)))
    serve_workers("127.0.0.1", port(), 2, worker) catch e => panic("serve_workers: {e}")
}
"#).unwrap();
    let exe = dir.0.join("app");
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("build").arg(&src).arg("-o").arg(&exe)
        .env("FASTC_CACHE", dir.0.join("cache")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();

    // Two threads, the cutoff off: main's call starts the pool.
    let out = Command::new(&exe).env("PORT", port.to_string()).env("FASTC_THREADS", "2").env("FASTC_PAR_CUTOFF", "0").output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "199990000\n");
    assert!(stderr.contains("std.par started 1 thread before serve_workers; call serve_workers first or set FASTC_THREADS=1"), "{stderr}");
    assert!(stderr.contains("serve_workers: Other(code: 16)"), "{stderr}");

    // One thread: no pool, the workers fork and serve.
    let mut parent = Command::new(&exe).env("PORT", port.to_string()).env("FASTC_THREADS", "1")
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    let ask = || -> Option<String> {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        s.write_all(b"GET /ab HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").ok()?;
        let mut text = String::new();
        s.read_to_string(&mut text).ok()?;
        Some(text.rsplit("\r\n\r\n").next()?.trim().to_string())
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let answer = loop {
        if let Some(a) = ask() {
            break a;
        }
        assert!(std::time::Instant::now() < deadline, "the workers didn't answer");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    // 0 + 1 + … + 19999, plus 3 (the path's bytes) for each element.
    assert_eq!(answer, (199990000 + 3 * 20000).to_string());
    assert!(Command::new("kill").arg("-TERM").arg(parent.id().to_string()).status().unwrap().success());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while parent.try_wait().unwrap().is_none() {
        assert!(std::time::Instant::now() < deadline, "the parent didn't stop");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let out = parent.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// A stack overflow in a piece, on a pool thread or the calling one, is
/// reported as on the main thread in a release build: the pending output,
/// "panic: stack overflow" and exit status 101, never a bare SIGSEGV; and a
/// request handler's caller answers 500 (ADR 0121).
#[test]
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
fn stack_overflow_in_a_piece_is_reported() {
    use std::io::{Read, Write};
    let dir = temp("overflow");
    let src = dir.0.join("deep.fc");
    std::fs::write(&src, r#"import std.par

fn deep(n: int) -> int {
    if n == 0 {
        return 0
    }
    return 1 + deep(n - 1)
}

fn work(i: int) -> int {
    if i == 1900 {
        return deep(100000000 + i)
    }
    return i
}

fn main() {
    print("before the call")
    print(par.tabulate(20000, work).count())
}
"#).unwrap();
    let exe = dir.0.join("deep");
    build(&dir, src.to_str().unwrap(), &exe, false);
    for threads in ["1", "2", "4", "8"] {
        for _ in 0..3 {
            let out = run(&exe, threads, "0");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "FASTC_THREADS={threads}: {stderr}");
            assert_eq!(String::from_utf8_lossy(&out.stdout), "before the call\n", "FASTC_THREADS={threads}");
            assert!(stderr.contains("panic: stack overflow"), "FASTC_THREADS={threads}: {stderr}");
        }
    }

    let src = dir.0.join("app.fc");
    std::fs::write(&src, r#"import std.par
import std.http.{Request, Response, text, serve}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn port() -> int {
    raw = getenv("PORT") catch panic("PORT is unset")
    (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
}

fn deep(n: int) -> int {
    if n == 0 {
        return 0
    }
    return 1 + deep(n - 1)
}

fn app(r: Request) -> Response = text(200, "{par.tabulate(3, i => deep(100000000 + i)).count()}\n")

fn main() {
    l = listen("127.0.0.1", port()) catch e => panic("listen: {e}")
    serve(l, app) catch e => panic("serve: {e}")
}
"#).unwrap();
    let exe = dir.0.join("app");
    build(&dir, src.to_str().unwrap(), &exe, false);
    for threads in ["1", "4"] {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let server = Command::new(&exe).env("PORT", port.to_string()).env("FASTC_THREADS", threads).env("FASTC_PAR_CUTOFF", "0")
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let reply = loop {
            if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) {
                s.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
                s.write_all(b"GET / HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").unwrap();
                let mut text = String::new();
                let _ = s.read_to_string(&mut text);
                break text;
            }
            assert!(std::time::Instant::now() < deadline, "the server didn't listen");
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let out = server.wait_with_output().unwrap();
        assert!(reply.starts_with("HTTP/1.1 500"), "FASTC_THREADS={threads}: {reply:?}");
        assert_eq!(out.status.code(), Some(101), "FASTC_THREADS={threads}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

/// `pthread_create` for a test: in the process that first loaded it, it
/// fails with EAGAIN once `SHIM_OK` threads have started; in a forked child
/// it always succeeds, and appends the child's pid to `SHIM_LOG`.
const SHIM: &str = r#"#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
static pid_t first;
static int started;
__attribute__((constructor)) static void shim_init(void) { first = getpid(); }
int pthread_create(pthread_t *t, const pthread_attr_t *a, void *(*f)(void *), void *arg) {
    int (*real)(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *) = dlsym(RTLD_NEXT, "pthread_create");
    if (getpid() == first) {
        const char *ok = getenv("SHIM_OK");
        if (ok && started >= atoi(ok)) return EAGAIN;
        started++;
    } else {
        const char *log = getenv("SHIM_LOG");
        FILE *out = log ? fopen(log, "a") : NULL;
        if (out) { fprintf(out, "%d\n", (int)getpid()); fclose(out); }
    }
    return real(t, a, f, arg);
}
"#;

/// Builds SHIM into `dir`, or nothing without a C compiler that can.
fn shim(dir: &Dir) -> Option<PathBuf> {
    let src = dir.0.join("shim.c");
    let lib = dir.0.join("shim.so");
    std::fs::write(&src, SHIM).unwrap();
    let ok = Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&lib).arg(&src).arg("-ldl").status();
    ok.is_ok_and(|s| s.success()).then_some(lib)
}

/// A thread the pool can't start (a memory or thread limit) doesn't end the
/// program: the pool runs on the threads it has, or on the calling thread
/// alone when it has none, says so once on stderr, and gives the same
/// answer. A `serve_workers` child whose parent couldn't start any starts
/// its own pool.
#[test]
#[cfg(target_os = "linux")]
fn a_thread_that_cant_start_leaves_the_answer_unchanged() {
    let dir = temp("start");
    let Some(lib) = shim(&dir) else { return };
    for name in ["par_map", "par_reduce", "par_errors", "par_panic", "par_trace"] {
        let src = format!("tests/golden/{name}.fc");
        let exe = dir.0.join(name);
        build(&dir, &src, &exe, false);
        let alone = run(&exe, "1", "0");
        for ok in ["0", "1", "3"] {
            let out = Command::new(&exe).current_dir(root()).env("FASTC_THREADS", "8").env("FASTC_PAR_CUTOFF", "0")
                .env("LD_PRELOAD", &lib).env("SHIM_OK", ok).output().unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr);
            let (said, rest): (Vec<&str>, Vec<&str>) = stderr.lines().partition(|l| l.starts_with("std.par couldn't start thread"));
            assert_eq!(said, [format!("std.par couldn't start thread {} of 8 (Resource temporarily unavailable), so it runs on {}",
                ok.parse::<i32>().unwrap() + 2, ok.parse::<i32>().unwrap() + 1)], "{name} SHIM_OK={ok}: {stderr}");
            assert_eq!(out.stdout, alone.stdout, "{name} SHIM_OK={ok}");
            assert_eq!(out.status.code(), alone.status.code(), "{name} SHIM_OK={ok}");
            assert_eq!(rest.join("\n"), String::from_utf8_lossy(&alone.stderr).lines().collect::<Vec<_>>().join("\n"), "{name} SHIM_OK={ok}");
        }
    }

    use std::io::{Read, Write};
    let src = dir.0.join("app.fc");
    std::fs::write(&src, r#"import std.par
import std.http.{Request, Response, text, serve_workers}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn port() -> int {
    raw = getenv("PORT") catch panic("PORT is unset")
    (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
}

fn answer(r: Request) -> Response {
    return text(200, "{par.sum(par.tabulate(20000, i => i))}")
}

fn worker() -> fn(Request) -> Response = answer

fn main() {
    print(par.sum(par.tabulate(20000, i => i)))
    serve_workers("127.0.0.1", port(), 1, worker) catch e => panic("serve_workers: {e}")
}
"#).unwrap();
    let exe = dir.0.join("app");
    build(&dir, src.to_str().unwrap(), &exe, false);
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let log = dir.0.join("children.log");
    let mut parent = Command::new(&exe).env("PORT", port.to_string()).env("FASTC_THREADS", "4").env("FASTC_PAR_CUTOFF", "0")
        .env("LD_PRELOAD", &lib).env("SHIM_OK", "0").env("SHIM_LOG", &log)
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    let ask = || -> Option<String> {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").ok()?;
        let mut text = String::new();
        s.read_to_string(&mut text).ok()?;
        Some(text.rsplit("\r\n\r\n").next()?.trim().to_string())
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let answer = loop {
        if let Some(a) = ask() {
            break a;
        }
        assert!(std::time::Instant::now() < deadline, "the worker didn't answer");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(answer, "199990000");
    // The child started its own pool: three threads at FASTC_THREADS=4.
    assert_eq!(std::fs::read_to_string(&log).unwrap_or_default().lines().count(), 3);
    assert!(Command::new("kill").arg("-TERM").arg(parent.id().to_string()).status().unwrap().success());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while parent.try_wait().unwrap().is_none() {
        assert!(std::time::Instant::now() < deadline, "the parent didn't stop");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let out = parent.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("std.par couldn't start thread 2 of 4 (Resource temporarily unavailable), so it runs on 1"), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "199990000\n");
}
