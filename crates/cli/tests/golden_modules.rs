//! The module round trip (ADR 0041): every running golden test is built a
//! second time with its functions, types and constants moved into an imported module,
//! `moved.fc`, which exports all of them. `main` stays behind and imports
//! them by name. Its stdout and exit status must match the hand-written
//! expectations exactly as the single-file program does.
//!
//! Only release builds run here; `golden.rs` covers the sanitized debug
//! build of the same programs.

#[path = "support/session.rs"]
mod session;
use session::test_cache;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// `main.fc` and `moved.fc` for a program, or None when it has nothing
/// besides `main` to move, already imports modules, or calls C (whose
/// declarations a module keeps to itself).
fn split(source: &str) -> Option<(String, String)> {
    let (program, declarations, diagnostics) = fastc_syntax::parser::parse_module(source);
    assert!(diagnostics.is_empty(), "a running golden test parses");
    if !declarations.imports.is_empty() || !program.externs.is_empty() {
        return None;
    }
    // Defaults' hidden functions are generated inside their owner's span.
    let mut items: Vec<(usize, usize, String, bool)> = program.fns.iter()
        .filter(|f| !fastc_syntax::defaults::is_default_function(&f.name))
        .map(|f| (f.span.start as usize, f.span.end as usize, f.name.clone(), f.name == "main"))
        .chain(program.types.iter().map(|t| (t.span.start as usize, t.span.end as usize, t.name.clone(), false)))
        .chain(program.consts.iter().map(|c| (c.span.start as usize, c.span.end as usize, c.name.clone(), false)))
        .collect();
    if items.iter().all(|i| i.3) {
        return None;
    }
    items.sort();
    let (mut main, mut moved, mut names) = (String::new(), String::new(), Vec::new());
    let mut at = 0;
    for (start, end, name, stays) in items {
        main.push_str(&source[at..start]);
        if stays {
            main.push_str(&source[start..end]);
        } else {
            moved.push_str("export ");
            moved.push_str(&source[start..end]);
            moved.push_str("\n\n");
            // Functions sharing a name are imported once (ADR 0058).
            if !names.contains(&name) {
                names.push(name);
            }
        }
        at = end;
    }
    main.push_str(&source[at..]);
    Some((format!("import moved.{{{}}}\n{main}", names.join(", ")), moved))
}

fn run(main: &Path) -> (String, Option<i32>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("run").arg(main)
        .env("FASTC_CACHE", test_cache())
        .env("FASTC_STRICT", "1")
        .stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().expect("failed to run fastc");
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out = std::thread::spawn(move || { let mut b = Vec::new(); std::io::Read::read_to_end(&mut so, &mut b).unwrap(); b });
    let err = std::thread::spawn(move || { let mut b = Vec::new(); std::io::Read::read_to_end(&mut se, &mut b).unwrap(); b });
    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() { break status; }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{} timed out after 60s", main.display());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
    (text(out.join().unwrap()), status.code(), text(err.join().unwrap()))
}

#[test]
fn golden_through_a_module() {
    let golden = root().join("tests/golden");
    let work = root().join(format!("target/golden-modules-{}", std::process::id()));
    let mut names: Vec<String> = std::fs::read_dir(&golden).unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            (p.extension()? == "fc").then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .filter(|n| !golden.join(format!("{n}.err")).exists())
        .collect();
    names.sort();
    let mut cases = Vec::new();
    for name in names {
        let source = std::fs::read_to_string(golden.join(format!("{name}.fc"))).unwrap();
        let Some((main, moved)) = split(&source) else { continue };
        let dir = work.join(&name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.fc"), main).unwrap();
        std::fs::write(dir.join("moved.fc"), moved).unwrap();
        let out = std::fs::read_to_string(golden.join(format!("{name}.out"))).unwrap();
        let code = std::fs::read_to_string(golden.join(format!("{name}.code")))
            .map(|s| s.trim().parse().unwrap()).unwrap_or(0);
        cases.push((name, dir, out, code));
    }
    assert!(cases.len() >= 25, "expected golden tests to move, found {}", cases.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failures = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((name, dir, want_out, want_code)) = cases.get(i) else { break };
                let (stdout, code, stderr) = run(&dir.join("main.fc"));
                if stdout != *want_out || code != Some(*want_code) {
                    failures.lock().unwrap().push(format!(
                        "{name}: exit {code:?} (expected {want_code})\n--- expected ---\n{want_out}--- actual ---\n{stdout}--- stderr ---\n{stderr}"));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} of {} golden tests differ through a module (sources in {}):\n\n{}",
        failures.len(), cases.len(), work.display(), failures.join("\n\n"));
    if std::env::var_os("FASTC_KEEP_GOLDEN_MODULES").is_none() {
        let _ = std::fs::remove_dir_all(&work);
    }
}
