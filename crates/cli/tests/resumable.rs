//! ADR 0107 slice C1: functions that can suspend are lowered to stackless
//! frames (crates/emit_c/src/frame.rs).
//!
//! - Forced lowering (section 10's differential oracle): every golden
//!   program, with every function lowered as resumable and every call
//!   suspending once, prints what it prints otherwise, in debug
//!   (AddressSanitizer, UBSan, leak tracker) and release builds, with the
//!   C compiler in `CC` (the gate runs this file with GCC and with Clang).
//! - Cancellation: every resume point a program reaches is unwound at least
//!   once, and the debug build exits cleanly: nothing leaked, nothing
//!   released twice, no frame kept.
//! - Programs that can't suspend include no task runtime and no frame.
//!
//! The forced lowering is a research control, so this file is built only
//! with them (Cargo.toml `required-features`).

#[path = "support/session.rs"]
mod session;
use session::test_cache;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Runs `cmd` from the repository root, failing after `limit`.
fn run(mut cmd: Command, limit: Duration) -> Output {
    cmd.current_dir(root()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn");
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out = std::thread::spawn(move || { let mut b = Vec::new(); std::io::Read::read_to_end(&mut so, &mut b).unwrap(); b });
    let err = std::thread::spawn(move || { let mut b = Vec::new(); std::io::Read::read_to_end(&mut se, &mut b).unwrap(); b });
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() { break s; }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{cmd:?} timed out after {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Output { status, stdout: out.join().unwrap(), stderr: err.join().unwrap() }
}

fn fastc(args: &[&str], cc: &str, force: &str) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.args(args).env("CC", cc).env("FASTC_STRICT", "1").env("FASTC_CACHE", test_cache())
        .env("FASTC_FORCE_RESUMABLE", force).env_remove("FASTC_CANCEL_AT").env_remove("FASTC_CANCEL_SITE");
    run(cmd, Duration::from_secs(120))
}

struct Golden { name: String, out: String, code: i32, stderr: Option<String> }

/// Every golden program that compiles, with its expectations.
fn goldens() -> Vec<Golden> {
    let dir = root().join("tests/golden");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .filter_map(|e| { let p = e.unwrap().path(); (p.extension()? == "fc").then(|| p.file_stem().unwrap().to_string_lossy().into_owned()) })
        .filter(|n| !dir.join(format!("{n}.err")).exists())
        .collect();
    names.sort();
    names.into_iter().map(|name| Golden {
        out: std::fs::read_to_string(dir.join(format!("{name}.out"))).unwrap_or_else(|_| panic!("{name}.out")),
        code: std::fs::read_to_string(dir.join(format!("{name}.code"))).map_or(0, |s| s.trim().parse().unwrap()),
        stderr: std::fs::read_to_string(dir.join(format!("{name}.stderr"))).ok(),
        name,
    }).collect()
}

/// Runs `check` over `items` on several threads; returns every failure.
fn parallel<T: Sync>(items: &[T], check: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<(usize, Vec<String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers).map(|_| scope.spawn(|| {
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(i) else { break done };
                done.push((i, check(item)));
            }
        })).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    results.sort_by_key(|r| r.0);
    results.into_iter().flat_map(|r| r.1).collect()
}

/// The C compiler the gate chose (`CC`), as `fastc` itself defaults.
fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".into())
}

/// Whether `actual` matches the program's expectations.
fn matches(g: &Golden, label: &str, out: &Output) -> Vec<String> {
    let mut failures = Vec::new();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stdout != g.out {
        failures.push(format!("{} [{label}]: stdout differs\n--- expected ---\n{}--- actual ---\n{stdout}--- stderr ---\n{stderr}", g.name, g.out));
    }
    if out.status.code() != Some(g.code) {
        failures.push(format!("{} [{label}]: exit {:?}, expected {}\n--- stderr ---\n{stderr}", g.name, out.status.code(), g.code));
    }
    match &g.stderr {
        Some(lines) => failures.extend(lines.lines().filter(|l| !l.is_empty() && !stderr.contains(l))
            .map(|l| format!("{} [{label}]: stderr is missing `{l}`\n--- stderr ---\n{stderr}", g.name))),
        None if !stderr.is_empty() => failures.push(format!("{} [{label}]: unexpected stderr\n{stderr}", g.name)),
        None => {}
    }
    failures
}

#[test]
fn forced_lowering_prints_what_every_golden_prints() {
    let goldens = goldens();
    assert!(goldens.len() > 150, "expected the golden suite");
    let cc = cc();
    let failures = parallel(&goldens, |g| {
        let rel = format!("tests/golden/{}.fc", g.name);
        let mut f = matches(g, &format!("{cc} debug"), &fastc(&["run", "--debug", &rel], &cc, "yield"));
        f.extend(matches(g, &format!("{cc} release"), &fastc(&["run", &rel], &cc, "yield")));
        f
    });
    assert!(failures.is_empty(), "{} failure(s) under FASTC_FORCE_RESUMABLE=yield:\n\n{}", failures.len(), failures.join("\n\n"));
}

/// Cancels the program built at `bin` at each site (FASTC_CANCEL_SITE)
/// until it runs to its end; returns how many sites it unwound and every
/// failure.
fn sweep(g: &Golden, bin: &Path, label: &str) -> (usize, Vec<String>) {
    const MOST: usize = 5000;
    for site in 1..=MOST {
        let mut cmd = Command::new(bin);
        cmd.env("FASTC_CANCEL_SITE", site.to_string()).env_remove("FASTC_CANCEL_AT");
        let out = run(cmd, Duration::from_secs(60));
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !stderr.contains("fastc: cancelled the root task") {
            // Past the last site: the program ran to its end.
            return (site - 1, matches(g, &format!("{label}, uncancelled"), &out));
        }
        let mut failures = Vec::new();
        if out.status.code() != Some(0) {
            failures.push(format!("{} [{label}, cancelled at site {site}]: exit {:?}\n--- stderr ---\n{stderr}", g.name, out.status.code()));
        }
        if !g.out.starts_with(&*stdout) {
            failures.push(format!("{} [{label}, cancelled at site {site}]: stdout isn't a prefix of the expected output\n--- actual ---\n{stdout}", g.name));
        }
        if !failures.is_empty() {
            return (site, failures);
        }
    }
    (MOST, vec![format!("{} [{label}]: more than {MOST} sites", g.name)])
}

/// Goldens whose sweep alone takes many minutes (`decoded_arrays`: 252
/// sites at up to 5 s a run in a debug build where every call suspends),
/// swept by the explicitly run test below instead.
const SLOW: &[&str] = &["decoded_arrays"];

#[test]
fn cancellation_unwinds_every_resume_point() {
    let goldens = goldens();
    assert!(SLOW.iter().all(|s| goldens.iter().any(|g| g.name == *s)), "every slow golden exists");
    // Every golden with every function resumable and every call a resume
    // point; and the programs that really sleep, lowered as they ship.
    let mut cases: Vec<(&Golden, &str)> = goldens.iter().filter(|g| !SLOW.contains(&g.name.as_str())).map(|g| (g, "yield")).collect();
    cases.extend(goldens.iter().filter(|g| matches!(g.name.as_str(), "suspend" | "suspend_blocks" | "std_time")).map(|g| (g, "0")));
    assert_eq!(cases.len(), goldens.len() - SLOW.len() + 3, "suspend.fc, suspend_blocks.fc and std_time.fc are the programs that sleep");
    sweep_all(&cases);
}

#[test]
#[ignore = "takes about 15 minutes; run with --ignored (ADR 0107 C1 acceptance)"]
fn cancellation_unwinds_every_resume_point_of_slow_programs() {
    let goldens = goldens();
    let cases: Vec<(&Golden, &str)> = goldens.iter().filter(|g| SLOW.contains(&g.name.as_str())).map(|g| (g, "yield")).collect();
    assert_eq!(cases.len(), SLOW.len());
    sweep_all(&cases);
}

fn sweep_all(cases: &[(&Golden, &str)]) {
    let dir = test_cache().join("cancel");
    std::fs::create_dir_all(&dir).unwrap();
    let total = std::sync::atomic::AtomicUsize::new(0);
    let failures = parallel(cases, |(g, force)| {
        let rel = format!("tests/golden/{}.fc", g.name);
        let bin = dir.join(format!("{}-{force}", g.name));
        let built = fastc(&["build", "--debug", &rel, "-o", bin.to_str().unwrap()], &cc(), force);
        if !built.status.success() {
            return vec![format!("{}: build failed\n{}", g.name, String::from_utf8_lossy(&built.stderr))];
        }
        let started = Instant::now();
        let (sites, failures) = sweep(g, &bin, &format!("FASTC_FORCE_RESUMABLE={force}"));
        eprintln!("{} (FASTC_FORCE_RESUMABLE={force}): {sites} sites in {:.1}s{}", g.name, started.elapsed().as_secs_f64(),
            if failures.is_empty() { "" } else { ", FAILED" });
        total.fetch_add(sites, std::sync::atomic::Ordering::Relaxed);
        if *force == "0" && sites == 0 {
            return vec![format!("{}: never suspended", g.name)];
        }
        failures
    });
    eprintln!("unwound {} sites across {} programs", total.into_inner(), cases.len());
    assert!(failures.is_empty(), "{} cancellation failure(s):\n\n{}", failures.len(), failures.join("\n\n"));
}

#[test]
fn programs_that_cannot_suspend_have_no_frames() {
    // Every golden that never sleeps compiles to C with no task runtime and
    // no frame: the lowering of section 2 leaves it as it was.
    let mut sleepers = Vec::new();
    for g in goldens() {
        let out = fastc(&["explain-c", &format!("tests/golden/{}.fc", g.name)], &cc(), "0");
        assert!(out.status.success(), "{}: {}", g.name, String::from_utf8_lossy(&out.stderr));
        let c = String::from_utf8_lossy(&out.stdout);
        if c.contains("fastc/task.h") || c.contains("__step(") {
            sleepers.push(g.name);
        }
    }
    assert_eq!(sleepers, ["std_time", "suspend", "suspend_blocks", "suspend_match_dispatch"]);
}

#[test]
fn a_minimal_suspended_frame_is_under_256_bytes() {
    // Section 11: a function that suspends with nothing of its own alive
    // has a frame of a few words.
    let src = test_cache().join("minimal.fc");
    std::fs::write(&src, "import std.time.{sleep, milliseconds}\nfn nap() { sleep(milliseconds(1)) }\nfn main() { nap() }\n").unwrap();
    let out = fastc(&["explain-c", src.to_str().unwrap()], &cc(), "0");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let c = String::from_utf8_lossy(&out.stdout).replace("int main(void)", "int fastc_user_main(void)");
    let frames: Vec<String> = c.lines().filter_map(|l| l.strip_prefix("typedef struct ")?.strip_suffix("__frame {").map(str::to_owned)).collect();
    assert!(frames.iter().any(|f| f.ends_with("nap_fn")) && frames.iter().any(|f| f == "main_fn"), "{frames:?}");
    let mut probe = c.clone();
    probe.push_str("\nint main(void) {\n");
    for f in &frames {
        probe.push_str(&format!("    printf(\"%s %zu\\n\", \"{f}\", sizeof({f}__frame));\n"));
    }
    probe.push_str("    return 0;\n}\n");
    let file = test_cache().join("minimal_probe.c");
    std::fs::write(&file, probe).unwrap();
    let rt = root().join("runtime");
    let exe = test_cache().join("minimal_probe");
    let mut cc = Command::new(cc());
    cc.args(["-std=gnu11", "-O0", "-I"]).arg(rt.join("include")).arg("-I").arg(root().join("std")).arg(&file);
    for s in ["alloc.c", "rt.c", "scratch.c", "reduce.c", "fmt.c", "out.c", "str.c", "map.c", "stack.c", "dec.c"] { cc.arg(rt.join("src").join(s)); }
    cc.arg("-lm").arg("-o").arg(&exe);
    let built = run(cc, Duration::from_secs(120));
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let sizes = run(Command::new(&exe), Duration::from_secs(10));
    let sizes = String::from_utf8_lossy(&sizes.stdout);
    for line in sizes.lines() {
        let (name, bytes) = line.split_once(' ').unwrap();
        let bytes: usize = bytes.parse().unwrap();
        eprintln!("{name}: {bytes} bytes");
        assert!(bytes < 256, "{name}'s frame is {bytes} bytes");
    }
    assert_eq!(sizes.lines().count(), frames.len());
}
