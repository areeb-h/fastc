//! The golden suite, for the tests that run all of it with a research
//! control on: each program prints what it prints without.
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Runs `cmd` from the repository root, failing after `limit`.
pub fn run(mut cmd: Command, limit: Duration) -> Output {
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

pub struct Golden {
    pub name: String,
    pub out: String,
    pub code: i32,
    pub stderr: Option<String>,
}

/// Every golden program that compiles, with its expectations.
pub fn goldens() -> Vec<Golden> {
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
pub fn parallel<T: Sync>(items: &[T], check: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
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
pub fn cc() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".into())
}

/// Whether `actual` matches the program's expectations.
pub fn matches(g: &Golden, label: &str, out: &Output) -> Vec<String> {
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
