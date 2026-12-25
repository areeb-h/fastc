//! `fastc test` (ADR 0052): finds the tests, builds one binary per file and
//! runs every test in its own process, in parallel, reporting in file and
//! line order. It fails when nothing ran.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use fastc_syntax::diag::json_str;
use fastc_syntax::SourceFile;

use super::{check_parsed, executable_cache, has_modules, module_cli, read_bounded_source, report, Mode};

mod property;

const USAGE: &str = "usage: fastc test [file|dir|module]… [--filter text] [--release] [--timeout seconds] [--seed n] [--inputs n] [--verbose] [--json]";

struct Options {
    paths: Vec<String>,
    filter: Option<String>,
    mode: Mode,
    timeout: Duration,
    json: bool,
    verbose: bool,
    /// The seed every property's inputs come from: given, or new each run.
    seed: u64,
    inputs: Option<u64>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options { paths: Vec::new(), filter: None, mode: Mode::Debug, timeout: Duration::from_secs(10), json: false, verbose: false, seed: property::new_seed(), inputs: None };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--release" => o.mode = Mode::Release,
            "--json" => o.json = true,
            "--verbose" | "-v" => o.verbose = true,
            "--filter" => o.filter = Some(it.next().ok_or("--filter needs the text to match")?.clone()),
            "--timeout" => {
                let s = it.next().ok_or("--timeout needs a number of seconds")?;
                let secs: u64 = s.parse().ok().filter(|&n| n > 0).ok_or(format!("--timeout needs a whole number of seconds, not `{s}`"))?;
                o.timeout = Duration::from_secs(secs);
            }
            "--seed" => {
                let s = it.next().ok_or("--seed needs the number a failure printed")?;
                o.seed = s.parse().ok().filter(|&n| n <= i64::MAX as u64).ok_or(format!("--seed needs a whole number from 0 to {}, not `{s}`", i64::MAX))?;
            }
            "--inputs" => {
                let s = it.next().ok_or("--inputs needs a number of inputs")?;
                o.inputs = Some(s.parse().ok().filter(|&n| n > 0 && n <= 1_000_000).ok_or(format!("--inputs needs a whole number from 1 to 1000000, not `{s}`"))?);
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option `{flag}`")),
            path => o.paths.push(path.into()),
        }
    }
    Ok(o)
}

/// One test of one file, or one case of a test with cases.
struct Case {
    name: String,
    line: usize,
    panics: Option<String>,
    index: usize,
    /// Its position among its test's cases, from 1, and its element as
    /// written.
    case: Option<(usize, String)>,
    /// A test with parameters (ADR 0101).
    property: bool,
}

struct TestFile {
    shown: String,
    source: String,
    cases: Vec<Case>,
}

enum Verdict {
    Pass,
    Fail(String),
}

struct Outcome {
    verdict: Verdict,
    output: String,
    time: Duration,
    /// A property's failing input, as its arguments, and how many inputs
    /// it took to find.
    input: Option<(String, u64)>,
}

pub(super) fn run(args: &[String]) -> i32 {
    let o = match options(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return 2;
        }
    };
    let started = Instant::now();
    let files = match find_files(&o.paths) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let mut tests = Vec::new();
    let mut broken = false;
    for (shown, path) in files {
        let source = match read_bounded_source(&path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: can't read {shown}: {e}");
                broken = true;
                continue;
            }
        };
        let (program, _, diagnostics) = fastc_syntax::parser::parse_module(&source);
        if !diagnostics.is_empty() {
            report(&SourceFile::new(shown.clone(), source), &diagnostics);
            broken = true;
            continue;
        }
        let line = |at: u32| 1 + source[..at as usize].matches('\n').count();
        let cases: Vec<Case> = fastc_syntax::testing::runs(&program.tests).into_iter().enumerate()
            .map(|(index, (test, case))| {
                let t = &program.tests[test];
                match (case, &t.cases) {
                    (Some(k), Some(c)) => {
                        let e = &c.items[k];
                        let text = source[e.span.start as usize..e.span.end as usize].split_whitespace().collect::<Vec<_>>().join(" ");
                        Case { name: format!("{} [{}]", t.name, k + 1), line: line(e.span.start), panics: t.panics.clone(), index, case: Some((k + 1, text)), property: false }
                    }
                    _ => Case { name: t.name.clone(), line: line(t.name_span.start), panics: t.panics.clone(), index, case: None, property: !t.params.is_empty() },
                }
            })
            .filter(|c| o.filter.as_ref().is_none_or(|f| c.name.contains(f.as_str())))
            .collect();
        if !cases.is_empty() {
            tests.push(TestFile { shown, source, cases });
        }
    }
    if broken {
        return 1;
    }
    let total: usize = tests.iter().map(|t| t.cases.len()).sum();
    if total == 0 {
        let place = if o.paths.is_empty() { "this folder".to_string() } else { o.paths.join(", ") };
        match &o.filter {
            Some(f) => eprintln!("error: no test in {place} has a name containing \"{f}\""),
            None => eprintln!("error: no tests in {place}\nhelp: write one beside the code: test \"adds\" {{ assert add(1, 2) == 3 }}"),
        }
        return 1;
    }
    let bins = match build_all(&tests, o.mode) {
        Some(b) => b,
        None => return 1,
    };
    let jobs: Vec<(usize, usize)> = tests.iter().enumerate()
        .flat_map(|(f, t)| (0..t.cases.len()).map(move |c| (f, c))).collect();
    let results: Vec<Mutex<Option<Outcome>>> = jobs.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers().min(jobs.len()) {
            s.spawn(|| loop {
                let j = next.fetch_add(1, Ordering::Relaxed);
                let Some(&(f, c)) = jobs.get(j) else { break };
                let case = &tests[f].cases[c];
                let outcome = if case.property { property::run(&bins[f], case, &o) } else { run_case(&bins[f], case, o.timeout, &[]) };
                *results[j].lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
            });
        }
    });
    let outcomes: Vec<Outcome> = results.into_iter()
        .map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()).expect("every test ran")).collect();
    let failed = outcomes.iter().filter(|r| matches!(r.verdict, Verdict::Fail(_))).count();
    if o.json {
        print_json(&tests, &jobs, &outcomes, failed, o.seed);
    } else {
        for (&(f, c), r) in jobs.iter().zip(&outcomes) {
            let (t, case) = (&tests[f], &tests[f].cases[c]);
            let place = format!("{}:{} {}", t.shown, case.line, case.name);
            match &r.verdict {
                Verdict::Pass if o.verbose => println!("ok    {place} ({})", duration(r.time)),
                Verdict::Pass => {}
                Verdict::Fail(why) => {
                    if o.verbose {
                        println!("FAIL  {place} ({})", duration(r.time));
                    } else {
                        println!("FAIL {place}");
                    }
                    if !why.is_empty() {
                        println!("  {why}");
                    }
                    if let Some((input, tried)) = &r.input {
                        println!("  input: {input}");
                        let inputs = if *tried == 1 { "1 input".to_string() } else { format!("{tried} inputs") };
                        println!("  after {inputs}; replay with --seed {}", o.seed);
                    }
                    for line in r.output.lines() {
                        println!("  {line}");
                    }
                    if let Some((_, row)) = &case.case {
                        println!("  case: {row}");
                    }
                }
            }
        }
        if o.verbose && jobs.len() > 1 {
            let mut order: Vec<usize> = (0..jobs.len()).collect();
            order.sort_by(|&a, &b| outcomes[b].time.cmp(&outcomes[a].time).then(a.cmp(&b)));
            let named: Vec<String> = order.iter().take(3).map(|&j| {
                let (f, c) = jobs[j];
                format!("{}:{} {} ({})", tests[f].shown, tests[f].cases[c].line, tests[f].cases[c].name, duration(outcomes[j].time))
            }).collect();
            println!("slowest: {}", named.join(", "));
        }
        let files = if tests.len() == 1 { "1 file".to_string() } else { format!("{} files", tests.len()) };
        println!("{} passed, {failed} failed, in {files} ({:.2} s)", total - failed, started.elapsed().as_secs_f64());
    }
    i32::from(failed > 0)
}

/// A test's time: tenths of a millisecond below 10 ms, whole milliseconds
/// below a second, then seconds.
fn duration(d: Duration) -> String {
    let ms = d.as_secs_f64() * 1000.0;
    if ms < 10.0 {
        format!("{ms:.1} ms")
    } else if ms < 1000.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{:.2} s", ms / 1000.0)
    }
}

fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The files named, or every `.fc` file under the folders named (the
/// current one by default). A name that is neither, like `geo.shapes`, is
/// a module's file, found as `import` finds it (`geo/shapes.fc`). A file
/// is counted once however it's reached.
fn find_files(paths: &[String]) -> Result<Vec<(String, PathBuf)>, String> {
    let defaults = [".".to_string()];
    let paths = if paths.is_empty() { &defaults[..] } else { paths };
    let mut found = Vec::new();
    for p in paths {
        let module = (!p.ends_with(".fc") && !Path::new(p).exists())
            .then(|| fastc_syntax::module_path::ModulePath::parse(p).ok()).flatten();
        if let Some(m) = module {
            let file = m.relative_file();
            if !file.is_file() {
                return Err(format!("`{p}` is not a file, a folder or a module (no {})", file.display()));
            }
            found.push(file);
            continue;
        }
        let path = Path::new(p);
        let meta = fs::metadata(path).map_err(|e| format!("can't read {p}: {e}"))?;
        if meta.is_dir() {
            let root = fs::canonicalize(path).map_err(|e| format!("can't read {p}: {e}"))?;
            walk(path, &root, true, &mut found)?;
        } else {
            found.push(path.to_path_buf());
        }
    }
    // A file reached directly is shown under its own name, not a link's.
    found.sort_by_key(|f| fs::symlink_metadata(f).is_ok_and(|m| m.file_type().is_symlink()));
    let mut seen = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    for f in found {
        let real = fs::canonicalize(&f).map_err(|e| format!("can't read {}: {e}", f.display()))?;
        if seen.insert(real) {
            let shown = f.strip_prefix(".").unwrap_or(&f).display().to_string();
            files.push((shown, f));
        }
    }
    let mut imported = Vec::new();
    for (_, f) in &files {
        let Ok(source) = read_bounded_source(f) else { continue };
        let parsed = fastc_syntax::parser::parse_module(&source);
        if parsed.1.imports.is_empty() {
            continue;
        }
        imported.extend(module_cli::project_imports(&f.display().to_string(), &source, parsed));
    }
    // The modules a file imports are tested with it (ADR 0052 §3), so
    // `fastc test main.fc` doesn't pass by skipping the rest of the project.
    let here = std::env::current_dir().ok().and_then(|d| fs::canonicalize(d).ok());
    for f in imported {
        let Ok(real) = fs::canonicalize(&f) else { continue };
        if seen.insert(real.clone()) {
            let shown = here.as_ref().and_then(|h| real.strip_prefix(h).ok()).unwrap_or(&real).display().to_string();
            files.push((shown, real));
        }
    }
    files.sort();
    Ok(files)
}

/// Skips hidden folders, linked folders and other projects (a folder with
/// its own `fastc.toml`); a linked file must stay inside `root`.
fn walk(dir: &Path, root: &Path, top: bool, found: &mut Vec<PathBuf>) -> Result<(), String> {
    if !top && dir.join(super::package_cli::MANIFEST).exists() {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir).map_err(|e| format!("can't read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if name.starts_with('.') {
            continue;
        }
        if meta.is_dir() {
            walk(&path, root, false, found)?;
        } else if name.ends_with(".fc") {
            if meta.file_type().is_symlink() {
                let real = fs::canonicalize(&path).map_err(|e| format!("can't follow {}: {e}", path.display()))?;
                if !real.starts_with(root) {
                    return Err(format!("{} links to a file outside {}", path.display(), root.display()));
                }
            }
            found.push(path);
        }
    }
    Ok(())
}

/// Builds each file's test binary, in parallel; errors are reported in order.
fn build_all(tests: &[TestFile], mode: Mode) -> Option<Vec<PathBuf>> {
    let next = AtomicUsize::new(0);
    let built: Vec<Mutex<Option<Result<PathBuf, i32>>>> = tests.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..workers().min(tests.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(t) = tests.get(i) else { break };
                let bin = test_c(t).and_then(|c| executable_cache::get_or_build(&c, mode));
                *built[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(bin);
            });
        }
    });
    built.into_iter().map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()).and_then(Result::ok)).collect()
}

/// The C of a file with its tests as functions and a `main` that runs one.
fn test_c(t: &TestFile) -> Result<String, i32> {
    let mut parsed = fastc_syntax::parser::parse_module(&t.source);
    fastc_syntax::testing::include(&mut parsed.0);
    if has_modules(&parsed) {
        let prog = module_cli::automatic_frontend(&t.shown, &t.source, parsed).expect("module entry")?;
        return Ok(module_cli::emit_tests(&prog));
    }
    let sf = SourceFile::new(t.shown.clone(), t.source.clone());
    let prog = check_parsed(&sf, parsed).map_err(|d| {
        report(&sf, &d);
        1
    })?;
    let options = fastc_emit_c::EmitOptions { tests: true, ..super::emit_options() };
    Ok(fastc_emit_c::emit_with_options(&prog, &t.shown, options))
}

fn run_case(bin: &Path, case: &Case, timeout: Duration, env: &[(&str, String)]) -> Outcome {
    let started = Instant::now();
    let child = Command::new(bin).arg(case.index.to_string()).envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return Outcome { verdict: Verdict::Fail(format!("can't start the test: {e}")), output: String::new(), time: Duration::ZERO, input: None },
    };
    let mut out_pipe = child.stdout.take().expect("piped stdout");
    let mut err_pipe = child.stderr.take().expect("piped stderr");
    let (status, stdout, stderr) = std::thread::scope(|s| {
        let out = s.spawn(move || { let mut b = Vec::new(); let _ = out_pipe.read_to_end(&mut b); b });
        let err = s.spawn(move || { let mut b = Vec::new(); let _ = err_pipe.read_to_end(&mut b); b });
        let mut pause = Duration::from_millis(1);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if started.elapsed() >= timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                Ok(None) => {
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(20));
                }
                Err(_) => break None,
            }
        };
        (status, out.join().unwrap_or_default(), err.join().unwrap_or_default())
    });
    let time = started.elapsed();
    let stderr = String::from_utf8_lossy(&stderr).into_owned();
    let mut output = String::from_utf8_lossy(&stdout).into_owned();
    if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
    output.push_str(&stderr);
    let verdict = match status {
        None => Verdict::Fail(format!("timed out after {} s", timeout.as_secs())),
        Some(status) => judge(status, &stderr, case),
    };
    Outcome { verdict, output, time, input: None }
}

fn judge(status: std::process::ExitStatus, stderr: &str, case: &Case) -> Verdict {
    let code = status.code();
    match (&case.panics, code) {
        (None, Some(0)) => Verdict::Pass,
        (Some(text), Some(101)) if stderr.contains(text.as_str()) => Verdict::Pass,
        (Some(text), Some(101)) => Verdict::Fail(format!("panicked, but not with \"{text}\"")),
        (Some(text), Some(0)) => Verdict::Fail(format!("finished, but should have panicked with \"{text}\"")),
        // The panic's own report says what went wrong.
        (_, Some(101)) => Verdict::Fail(String::new()),
        (_, Some(70)) => Verdict::Fail("leaked memory".into()),
        _ if stderr.contains("ERROR: LeakSanitizer") => Verdict::Fail("leaked memory".into()),
        // Debug builds: AddressSanitizer names the overflow (release builds
        // panic with "stack overflow", stack.c).
        _ if stderr.contains("ERROR: AddressSanitizer: stack-overflow") => Verdict::Fail("stack overflow (too many nested calls)".into()),
        _ if stderr.contains("ERROR: AddressSanitizer") => Verdict::Fail("memory error, found by AddressSanitizer".into()),
        _ if stderr.contains("runtime error:") => Verdict::Fail("undefined behavior, found by UBSan".into()),
        (_, Some(1)) if stderr.starts_with("error:") => Verdict::Fail("failed with an error".into()),
        (_, Some(n)) => Verdict::Fail(format!("exited with code {n}")),
        (_, None) => Verdict::Fail(crash(status)),
    }
}

#[cfg(unix)]
fn crash(status: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match status.signal() {
        Some(n) => format!("crashed (signal {n})"),
        None => "crashed".into(),
    }
}

#[cfg(not(unix))]
fn crash(_: std::process::ExitStatus) -> String {
    "crashed".into()
}

fn print_json(tests: &[TestFile], jobs: &[(usize, usize)], outcomes: &[Outcome], failed: usize, seed: u64) {
    let mut items = Vec::new();
    for (&(f, c), r) in jobs.iter().zip(outcomes) {
        let (t, case) = (&tests[f], &tests[f].cases[c]);
        let (result, why) = match &r.verdict {
            Verdict::Pass => ("pass", String::new()),
            Verdict::Fail(why) if why.is_empty() => ("fail", ",\"reason\":\"panicked\"".to_string()),
            Verdict::Fail(why) => ("fail", format!(",\"reason\":{}", json_str(why))),
        };
        let mut position = case.case.as_ref().map_or_else(String::new, |(k, _)| format!(",\"case\":{k}"));
        if case.property {
            position.push_str(&format!(",\"seed\":{seed}"));
        }
        if let Some((input, _)) = &r.input {
            position.push_str(&format!(",\"input\":{}", json_str(input)));
        }
        items.push(format!(
            "{{\"file\":{},\"line\":{},\"name\":{}{position},\"result\":\"{result}\"{why},\"time_ms\":{},\"output\":{}}}",
            json_str(&t.shown), case.line, json_str(&case.name), r.time.as_millis(), json_str(&r.output)
        ));
    }
    println!(
        "{{\"schema_version\":1,\"status\":\"{}\",\"passed\":{},\"failed\":{failed},\"tests\":[{}]}}",
        if failed == 0 { "ok" } else { "failed" }, outcomes.len() - failed, items.join(",")
    );
}
