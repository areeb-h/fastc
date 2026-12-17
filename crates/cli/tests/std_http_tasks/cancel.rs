//! Exercise std.http's real worker under sustained disconnects. Linux only:
//! inspect the server's sockets while it is alive, before process teardown
//! can mask leaks. No latency threshold on a shared runner.

use super::{check_busy, check_nap, checked_answer, parked, send, start_source, Server, APP};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const BACKGROUND: usize = 64;
const SAMPLES: usize = 10_000;

// Compare socket identities, not just their number. A closed background
// connection must not compensate for a leaked one.
fn sockets(server: &Server, expected: usize) -> BTreeSet<PathBuf> {
    let pid = server.child.as_ref().unwrap().id();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let mut found = BTreeSet::new();
        for fd in fs::read_dir(format!("/proc/{pid}/fd")).unwrap() {
            match fs::read_link(fd.unwrap().path()) {
                Ok(target) => {
                    if target.to_string_lossy().starts_with("socket:[") {
                        assert!(found.insert(target), "duplicate socket descriptor");
                    }
                }
                // Accept/close of the initial readiness probe can race a scan.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => panic!("reading worker descriptor: {e}"),
            }
        }
        if found.len() == expected {
            return found;
        }
        assert!(Instant::now() < deadline, "expected {expected} sockets, got {found:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn cpu_ticks(server: &Server) -> u64 {
    let pid = server.child.as_ref().unwrap().id();
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    // Field 3 is the first field after the parenthesized process name.
    let mut fields = stat.rsplit_once(')').unwrap().1.split_whitespace().skip(11);
    let user: u64 = fields.next().unwrap().parse().unwrap();
    let system: u64 = fields.next().unwrap().parse().unwrap();
    user + system
}

fn cancel(mut stream: TcpStream) -> Duration {
    // Start after admission and the independent overload probe. Time only
    // the local half-close through EOF, including kernel and scheduling time.
    let start = Instant::now();
    stream.shutdown(Shutdown::Write).unwrap();
    let received = stream.read(&mut [0; 1]).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(received, 0, "cancelled handler answered");
    elapsed
}

fn record(mut times: Vec<Duration>, debug: bool) {
    assert_eq!(times.len(), SAMPLES);
    let profile = if debug { "debug" } else { "optimized" };
    // Optional raw samples stay in arrival order. Never truncate an older run.
    if let Some(dir) = std::env::var_os("FASTC_HTTP_CANCEL_OUTPUT") {
        let path = PathBuf::from(dir).join(format!("{profile}.csv"));
        let mut out = std::io::BufWriter::new(fs::File::create_new(path).unwrap());
        writeln!(out, "sample,half_close_to_eof_ns").unwrap();
        for (i, elapsed) in times.iter().enumerate() {
            writeln!(out, "{},{}", i + 1, elapsed.as_nanos()).unwrap();
        }
        out.flush().unwrap();
    }
    times.sort_unstable();
    let percentile = |p: usize| times[(SAMPLES * p).div_ceil(100) - 1];
    eprintln!(
        "std.http cancellations: {profile}, {SAMPLES} verified EOFs, {BACKGROUND} other sleepers, \
         no extra sockets, half-close to EOF p50 {:?}, p99 {:?}, max {:?}",
        percentile(50), percentile(99), times[SAMPLES - 1]
    );
}

#[test]
fn sustained_disconnects_release_sockets_slots_and_finite_replies() {
    let slots = BACKGROUND + 1;
    let source = APP
        .replace(
            "serve_count(l, count, app)",
            &format!("serve_count(l, count, app, max_in_flight: {slots}, handler_timeout_ms: 360000)"),
        )
        .replace(
            r#"    sleep(milliseconds(env("NAP_MS")))"#,
            r#"    sleep(milliseconds(if r.path == "/slow" then env("NAP_MS") else 1))"#,
        );

    for debug in [false, true] {
        // One warmup reply, one /now per background connection, one /now
        // and one 503 per sample. Leave room for every parked reservation
        // through the last 503, then spend those replies on real sleeps.
        let count = 1 + BACKGROUND + 2 * SAMPLES + slots;
        let name = if debug { "cancel-debug" } else { "cancel-opt" };
        let server = start_source(name, &source, debug, 300_000, count as i64);
        let warmup = checked_answer(send(server.port, "/now"));
        assert!(warmup.starts_with("HTTP/1.1 200") && warmup.ends_with("now"));
        let listener = sockets(&server, 1);
        let background: Vec<_> = (0..BACKGROUND).map(|_| parked(&server, false)).collect();
        let occupied = sockets(&server, 1 + BACKGROUND);
        assert!(listener.is_subset(&occupied));

        let mut times = Vec::with_capacity(SAMPLES);
        for i in 1..=SAMPLES {
            let target = parked(&server, false);
            // The excess request would quickly return 200 if /slow hadn't
            // taken the final slot. A disconnect before admission can't pass.
            let busy = checked_answer(send(server.port, "/excess"));
            check_busy(&busy);
            assert!(busy.ends_with("503 Service Unavailable\n"), "{busy}");
            times.push(cancel(target));
            if i % 1000 == 0 {
                assert_eq!(sockets(&server, 1 + BACKGROUND), occupied, "sample {i}");
            }
        }
        if !debug {
            let before = cpu_ticks(&server);
            let idle = Instant::now();
            std::thread::sleep(Duration::from_secs(5));
            let ticks = cpu_ticks(&server).checked_sub(before).unwrap();
            eprintln!("std.http idle after burst: {ticks} worker CPU ticks in {:?}, {BACKGROUND} sleepers", idle.elapsed());
            assert_eq!(sockets(&server, 1 + BACKGROUND), occupied);
        }
        for stream in background {
            cancel(stream);
        }
        assert_eq!(sockets(&server, 1), listener);
        for _ in 0..slots {
            check_nap(&checked_answer(send(server.port, "/recovered")), "/recovered");
        }
        let expected = "finished /recovered\n".repeat(slots) + "done\n";
        let out = server.finish();
        assert!(out.status.success() && out.stderr.is_empty(),
            "{:?}: {}", out.status, String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected, "a cancelled handler resumed");
        record(times, debug);
    }
}
