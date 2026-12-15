//! The `fastc` binary: compiler, runner, checker and formatter in one.

mod artifact_identity;
mod database_cli;
mod runtime_build;
use runtime_build::{runtime_dir, runtime_objects};
mod cpu_target;
mod doctor_cli;
use cpu_target::target_cpu_flag;
mod terminal;
mod example_cli;
mod symbols_cli;
mod editor_cli;
mod protocol_frame;
mod protocol_json;
mod protocol_rpc;
mod protocol_lifecycle;
mod lsp_cli;
mod lsp_position;
mod lsp_diagnostics;
mod lsp_uri;
mod lsp_documents;
mod docs_cli;
mod docs_logs;
mod std_docs;
mod executable_cache;
#[cfg(test)]
mod artifact_store;
#[cfg(test)]
mod toolchain_identity;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{exit, Command};
use std::{env, fs};

use fastc_syntax::SourceFile;
mod module_cli;
mod export_cli;
mod cache_paths;
mod build_lock;
mod extern_build;
mod info_cli;
mod log_build;
mod explain_resources;
mod fact_use;
mod manifest;
mod package_cli;
mod package_fetch;
mod project;
use fastc_data::sha256;
mod test_cli;
mod ui_cli;
mod fmt_cli;
use cache_paths::{prepare_cache, validate_path};

// Opt-in timing records go to a separate file, never program output.
// The phases recorded inside checking and emission since the last record
// (ADR 0095) come first, each a line of its own, then this one.
fn timing(phase: &str, start: std::time::Instant) {
    use std::io::Write;
    if let Some(path) = env::var_os("FASTC_TIMING_FILE") {
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path)
            .expect("open FASTC_TIMING_FILE");
        let pid = std::process::id();
        let mut records: String = fastc_check::profile::take().into_iter()
            .map(|(inner, micros)| format!("{pid}\t{inner}\t{micros}\n")).collect();
        records.push_str(&format!("{pid}\t{phase}\t{}\n", start.elapsed().as_micros()));
        file.write_all(records.as_bytes()).expect("write FASTC_TIMING_FILE");
    }
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The C runtime, embedded so the binary is the whole toolchain.
const RUNTIME: &[(&str, &str)] = &[
    ("include/fastc/core.h", include_str!("../../../runtime/include/fastc/core.h")),
    ("include/fastc/alloc.h", include_str!("../../../runtime/include/fastc/alloc.h")),
    ("include/fastc/rt.h", include_str!("../../../runtime/include/fastc/rt.h")),
    ("src/alloc.c", include_str!("../../../runtime/src/alloc.c")),
    ("src/rt.c", include_str!("../../../runtime/src/rt.c")),
    ("src/fmt.c", include_str!("../../../runtime/src/fmt.c")),
    ("src/out.c", include_str!("../../../runtime/src/out.c")),
    ("src/str.c", include_str!("../../../runtime/src/str.c")),
    ("src/map.c", include_str!("../../../runtime/src/map.c")),
];

const HELP: &str = "\
fastc — a readable language that compiles to C

usage:
  fastc run [--debug|--fast] [file] [args…]   compile (cached) and run; no file: the project's main.fc; --fast builds quickest
  fastc build [file] [-o out] [--debug|--fast] [--log level]  compile to a native binary; --log warn leaves debug and info logging out
  fastc check [file] [--json|--json-v1]           type-check without compiling
  fastc test [file|dir|module]… [--filter text] [--release] [--timeout s] [--verbose] [--json]  run the tests
  fastc new <name>                     start a project: fastc.toml and main.fc (experimental)
  fastc add <name> --git <url> [--rev <commit>] | --path <dir>   add a dependency (experimental)
  fastc sync                           fetch what fastc.lock pins; lock new dependencies (experimental)
  fastc verify                         check packages against fastc.lock (experimental)
  fastc run-modules <root> <entry> [--debug] [-- args…] experimental cached run
  fastc check-modules <root> <entry>    experimental local module check
  fastc explain-modules <root> <entry>  experimental module graph C output
  fastc build-modules <root> <entry> -o <out> [--debug]  experimental native build
  fastc fmt <file>… [--check|--stdout]  format in place, check, or print
  fastc explain-c <file>                print the generated C (experimental)
  fastc explain resources|layout|sql <file> each retain, release and copy; each record's bytes; or each sql block's statement, checked (experimental)
  fastc db validate | schema NAME | status NAME FILE | migrate NAME FILE  the project's databases and their migrations (experimental)
  fastc export-classifier <file> <name> experimental native C export
  fastc capabilities --json            machine-readable feature discovery
  fastc docs <receiver> --json [--signatures] discover builtin APIs (experimental)
  fastc docs std.<module> --source     the std module's shipped source and C shim (experimental)
  fastc docs --openapi [3.1] app.fc    OpenAPI for the routes app.fc serves, without running it (experimental)
  fastc docs --logs [--check-index] app.fc  every log event app.fc writes, without running it (experimental)
  fastc check-buffer <file>           check UTF-8 stdin as entry source (JSON v1)\n  fastc symbols <file> --json [--locals] [--name exact] inspect checked standalone declarations (experimental)
  fastc examples [name]              list or print embedded source examples
  fastc lsp                          native stdio protocol foundation (experimental)
  fastc agent [--json | topics | topic NAME | query SECTION [KEY] | context BYTES TOPIC... | recipes | recipe NAME] offline agent reference and lookups
  fastc ui facts|client|classes|assets  experimental view facts, browser code and assets
  fastc doctor                       inspect toolchain configuration
  fastc version                       the compiler's version

--debug builds with AddressSanitizer, UBSan and the leak tracker.
Environment: CC (C compiler, default `cc`), FASTC_CACHE (cache directory),
FASTC_TIMING_FILE (append PID, phase and microseconds as TSV, check and emit phases included),
FASTC_STRICT=1 (compile generated C with -Wall -Wextra -Werror),
FASTC_TARGET_CPU (portable default; x86-64-v2/v3/v4 on x86_64),

Optimizations are selected automatically. No tuning is required.

";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Mode {
    Release,
    Debug,
    /// `--fast` (ADR 0103, experimental): a development build, compiled
    /// with little optimization and without the sanitizers, for the
    /// shortest build. The program behaves the same; it runs slower.
    Fast,
}

/// The mode `--debug` and `--fast` choose, or why they can't be combined.
fn build_mode(debug: bool, fast: bool) -> Result<Mode, i32> {
    match (debug, fast) {
        (true, true) => {
            eprintln!("error: `--debug` and `--fast` are different builds; use one\nhelp: `--debug` checks memory and undefined behaviour, `--fast` builds quickest");
            Err(2)
        }
        (true, false) => Ok(Mode::Debug),
        (false, true) => Ok(Mode::Fast),
        (false, false) => Ok(Mode::Release),
    }
}

fn main() {
    if env::var_os("FASTC_TIMING_FILE").is_some() {
        fastc_check::profile::enable();
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprint!("{HELP}");
        exit(2);
    };
    let rest = &args[1..];
    if let Some(usage) = command_help(cmd, rest) {
        print!("{usage}");
        exit(0);
    }
    // Validate the complete policy before compilation or cache side effects.
    if matches!(cmd.as_str(), "run" | "build" | "run-modules" | "build-modules" | "explain-c" | "explain-modules" | "explain") {
        let _ = emit_options();
        let _ = cflags(Mode::Release);
    }
    if matches!(cmd.as_str(), "run" | "build" | "test" | "run-modules" | "build-modules" | "db") {
        if let Err(e) = prepare_cache() {
            eprintln!("error: unsafe or unavailable build cache: {e}");
            exit(1);
        }
    }
    // A project's databases are described when compiling (ADR 0083 DB3).
    if matches!(cmd.as_str(), "run" | "build" | "check" | "test" | "check-buffer" | "lsp" | "run-modules" | "check-modules"
        | "build-modules" | "explain-c" | "explain-modules" | "explain" | "symbols" | "docs" | "db") {
        package_cli::settle_project(rest);
        if let Err(e) = database_cli::load() {
            eprintln!("error: {e}");
            exit(1);
        }
    }
    let code = match cmd.as_str() {
        "run" => cmd_run(rest),
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "test" => test_cli::run(rest),
        "check-buffer" => editor_cli::run(rest),
        "lsp" => lsp_cli::run(rest),
        "run-modules" => module_cli::run(rest),
        "check-modules" => module_cli::check(rest),
        "explain-modules" => module_cli::explain(rest),
        "build-modules" => module_cli::build(rest),
        "fmt" => fmt_cli::cmd_fmt(rest),
        "doctor" => doctor_cli::cmd_doctor(rest),
        "agent" => info_cli::cmd_agent(rest),
        "ui" => ui_cli::run(rest),
        "examples" => example_cli::run(rest),
        "symbols" => symbols_cli::run(rest),
        "docs" => docs_cli::run(rest),
        "capabilities" => info_cli::cmd_capabilities(rest),
        "new" => package_cli::new(rest),
        "add" => package_cli::add(rest),
        "sync" => package_cli::sync(rest),
        "verify" => package_cli::verify(rest),
        "explain-c" => cmd_explain(rest),
        "explain" => explain_resources::run(rest),
        "db" => database_cli::run(rest),
        "export-classifier" => export_cli::run(rest),
        "version" | "--version" | "-V" => info_cli::cmd_version(rest),
        "help" | "--help" | "-h" => {
            print!("{}", terminal::heading("Fastc"));
            print!("{}", HELP.strip_prefix("fastc").unwrap_or(HELP));
            0
        }
        other => {
            let hint = if Path::new(other).exists() || Path::new(&format!("{other}.fc")).exists() {
                format!("\nhelp: to run it: fastc run {other}")
            } else {
                String::new()
            };
            eprintln!("error: unknown command `{other}`{hint}\n");
            eprint!("{HELP}");
            2
        }
    };
    exit(code);
}

/// `fastc CMD --help` (or `-h`) as the only argument prints CMD's lines of
/// the usage list, before the command reads files, stdin or its cache.
/// Commands with their own longer usage (`agent`, `capabilities`,
/// `examples`, `explain`, `ui`) print that instead.
fn command_help(cmd: &str, rest: &[String]) -> Option<String> {
    let [flag] = rest else { return None };
    if !matches!(flag.as_str(), "--help" | "-h")
        || matches!(cmd, "agent" | "capabilities" | "examples" | "explain" | "ui") {
        return None;
    }
    let prefix = format!("  fastc {cmd} ");
    let lines: Vec<&str> = HELP.lines()
        .filter(|l| l.starts_with(&prefix) || l.trim_end() == prefix.trim_end())
        .map(str::trim_start)
        .collect();
    if lines.is_empty() { return None; }
    Some(format!("usage:\n{}\n", lines.iter().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n")))
}

#[test]
fn every_listed_command_has_help() {
    for line in HELP.lines().filter_map(|l| l.strip_prefix("  fastc ")) {
        let cmd = line.split_whitespace().next().unwrap();
        let usage = command_help(cmd, &["--help".into()]);
        if matches!(cmd, "agent" | "capabilities" | "examples" | "explain" | "ui") {
            assert!(usage.is_none(), "{cmd}");
        } else {
            assert!(usage.unwrap().contains(&format!("fastc {cmd}")), "{cmd}");
        }
    }
    assert!(command_help("check-buffer", &["--help".into()]).unwrap().contains("stdin"));
    assert!(command_help("explain-c", &["-h".into()]).unwrap().starts_with("usage:\n  fastc explain-c <file>"));
    assert!(command_help("check", &["app.fc".into()]).is_none());
    assert!(command_help("run", &["app.fc".into(), "--help".into()]).is_none());
}

// ---------------------------------------------------------------- commands

fn cmd_run(args: &[String]) -> i32 {
    let mut debug = false;
    let mut fast = false;
    let mut file = None;
    let mut prog_args = Vec::new();
    for a in args {
        if file.is_none() && a == "--debug" {
            debug = true;
        } else if file.is_none() && a == "--fast" {
            fast = true;
        } else if file.is_none() {
            file = Some(a.clone());
        } else {
            prog_args.push(a.clone());
        }
    }
    let Some(file) = file.or_else(|| package_cli::project_entry().map(String::from)) else {
        eprintln!("error: `fastc run` needs a file\nhelp: fastc run app.fc");
        return 2;
    };
    let mode = match build_mode(debug, fast) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let (path, src) = match read_source(&file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let parsed = fastc_syntax::parser::parse_module(&src);
    if has_modules(&parsed) {
        let result = module_cli::automatic_cached(&path, &src, parsed).expect("module entry");
        return match result.and_then(|c| executable_cache::get_or_build(&c, mode)) {
            Ok(bin) => exec(&bin, &prog_args),
            Err(code) => code,
        };
    }
    // The cache key is the generated C itself (plus everything that turns it
    // into a binary), so a changed compiler can never reuse a stale binary.
    let started = std::time::Instant::now();
    let sf = SourceFile::new(path.clone(), src);
    let prog = match check_parsed(&sf, parsed) {
        Ok(p) => p,
        Err(d) => {
            report(&sf, &d);
            return 1;
        }
    };
    timing("frontend", started);
    let started = std::time::Instant::now();
    let c = fastc_emit_c::emit_with_options(&prog, &path, emit_options());
    timing("emit", started);
    match executable_cache::get_or_build(&c, mode) {
        Ok(bin) => exec(&bin, &prog_args),
        Err(code) => code,
    }
}

fn cmd_build(args: &[String]) -> i32 {
    let mut debug = false;
    let mut fast = false;
    let mut out = None;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--debug" => debug = true,
            "--fast" => fast = true,
            "-o" => out = it.next().cloned(),
            "--log" => {
                if let Err(e) = log_build::set_flag(it.next().map_or("", String::as_str)) {
                    eprintln!("error: {e}");
                    return 2;
                }
            }
            _ if file.is_none() => file = Some(a.clone()),
            _ => {
                eprintln!("error: unexpected argument `{a}`");
                return 2;
            }
        }
    }
    let Some(file) = file.or_else(|| package_cli::project_entry().map(String::from)) else {
        eprintln!("error: `fastc build` needs a file\nhelp: fastc build app.fc -o app");
        return 2;
    };
    let (path, src) = match read_source(&file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let out = out.unwrap_or_else(|| {
        Path::new(&path)
            .with_extension("")
            .to_string_lossy()
            .into_owned()
    });
    let mode = match build_mode(debug, fast) {
        Ok(m) => m,
        Err(code) => return code,
    };
    match compile(&path, &src, mode, Path::new(&out)) {
        Ok(()) => 0,
        Err(code) => code,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CheckOutput {
    Human,
    Json,
    JsonV1,
}

fn check_args(args: &[String]) -> Result<(&str, CheckOutput), &'static str> {
    let mut file = None;
    let mut json = CheckOutput::Human;
    let mut positional = false;
    for arg in args {
        match arg.as_str() {
            "--" if !positional => positional = true,
            "--json" if !positional && json == CheckOutput::Human => json = CheckOutput::Json,
            "--json-v1" if !positional && json == CheckOutput::Human => json = CheckOutput::JsonV1,
            "--json" | "--json-v1" if !positional => return Err("conflicting output options"),
            option if !positional && option.starts_with('-') => {
                return Err("unknown option for fastc check");
            }
            path => {
                if file.replace(path).is_some() {
                    return Err("fastc check accepts exactly one file");
                }
            }
        }
    }
    match file {
        Some(path) => Ok((path, json)),
        None => package_cli::project_entry().map(|path| (path, json)).ok_or("fastc check needs a file"),
    }
}

#[test]
fn check_argument_contract() {
    fn parse(args: &[&str]) -> Result<(String, CheckOutput), &'static str> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        check_args(&args).map(|(path, json)| (path.to_owned(), json))
    }
    assert_eq!(parse(&["a.fc", "--json"]), Ok(("a.fc".into(), CheckOutput::Json)));
    assert_eq!(parse(&["--json", "a.fc"]), Ok(("a.fc".into(), CheckOutput::Json)));
    assert_eq!(parse(&["--", "-a.fc"]), Ok(("-a.fc".into(), CheckOutput::Human)));
    assert_eq!(parse(&["a.fc", "--json-v1"]), Ok(("a.fc".into(), CheckOutput::JsonV1)));
    assert!(parse(&["a.fc", "--json", "--json-v1"]).is_err());
    for args in [&[][..], &["--json"][..], &["a.fc", "b.fc"][..],
        &["a.fc", "--jsno"][..], &["--json", "--json", "a.fc"][..]] {
        assert!(parse(args).is_err(), "{args:?}");
    }
}

fn cmd_check(args: &[String]) -> i32 {
    let (file, json) = match check_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            if args.iter().take_while(|a| a.as_str() != "--").any(|a| a == "--json-v1") {
                println!("{{\"schema_version\":1,\"status\":\"invocation_error\",\"diagnostics\":[],\"error_code\":\"FC_INVALID_CHECK_ARGUMENTS\"}}");
            }
            eprintln!("error: {message}");
            return 2;
        }
    };
    let (path, src) = match read_source(file) {
        Ok(x) => x,
        Err(code) => {
            if json == CheckOutput::JsonV1 {
                println!("{{\"schema_version\":1,\"status\":\"io_error\",\"diagnostics\":[],\"error_code\":\"FC_SOURCE_READ_FAILED\"}}");
                return 3;
            }
            return code;
        }
    };
    let mut parsed = fastc_syntax::parser::parse_module(&src);
    fastc_syntax::testing::include(&mut parsed.0);
    let require_main = module_cli::needs_main(&path, &parsed);
    if has_modules(&parsed) {
        return if json == CheckOutput::Human {
            module_cli::automatic_check(&path, &src, parsed, require_main).expect("module entry").map_or_else(|code| code, |_| 0)
        } else {
            module_cli::diagnostic_json(&path, &src, json == CheckOutput::JsonV1, parsed, require_main).expect("module entry")
        };
    }
    let sf = SourceFile::new(path, src);
    let diags = if require_main {
        check_parsed(&sf, parsed).err().unwrap_or_default()
    } else {
        validate_parsed(&sf, parsed)
    };
    match json {
        CheckOutput::Human => report(&sf, &diags),
        CheckOutput::Json => println!("{}", sf.to_json(&diags)),
        CheckOutput::JsonV1 => println!(
            "{{\"schema_version\":1,\"status\":\"{}\",\"diagnostics\":{}}}",
            if diags.is_empty() { "ok" } else { "source_error" },
            sf.to_json(&diags)
        ),
    }
    if diags.is_empty() {
        0
    } else {
        1
    }
}

fn cmd_explain(args: &[String]) -> i32 {
    let Some(file) = args.first() else {
        eprintln!("error: `fastc explain-c` needs a file");
        return 2;
    };
    let (path, src) = match read_source(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let parsed = fastc_syntax::parser::parse_module(&src);
    if has_modules(&parsed) {
        let result = module_cli::automatic(&path, &src, parsed).expect("module entry");
        return match result {
            Ok(c) => { print!("{c}"); 0 }
            Err(code) => code,
        };
    }
    let started = std::time::Instant::now();
    let sf = SourceFile::new(path.clone(), src);
    let checked = check_parsed(&sf, parsed);
    timing("frontend", started);
    match checked {
        Ok(prog) => {
            let started = std::time::Instant::now();
            let c = fastc_emit_c::emit_with_options(&prog, &path, emit_options());
            timing("emit", started);
            print!("{c}");
            0
        }
        Err(d) => {
            report(&sf, &d);
            1
        }
    }
}

// ---------------------------------------------------------------- pipeline

/// `app` finds `app.fc`; the extension is appended, never substituted.
// Match the module loader's aggregate source budget for single-file input.
const SOURCE_LIMIT: usize = 8 * 1024 * 1024;

fn read_bounded_source(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() > SOURCE_LIMIT as u64 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,
            "source must be a regular file of at most 8 MiB"));
    }
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(SOURCE_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > SOURCE_LIMIT {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,
            "source exceeds 8 MiB"));
    }
    String::from_utf8(bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

fn read_source(file: &str) -> Result<(String, String), i32> {
    let path = if Path::new(file).exists() || file.ends_with(".fc") {
        file.to_string()
    } else {
        format!("{file}.fc")
    };
    match read_bounded_source(Path::new(&path)) {
        Ok(src) => Ok((path, src)),
        Err(e) => {
            eprintln!("error: can't read {path}: {e}");
            Err(1)
        }
    }
}

// Native export intentionally retains standalone-only parsing semantics.
fn front_end(sf: &SourceFile) -> Result<fastc_check::hir::HProgram, Vec<fastc_syntax::Diagnostic>> {
    let (ast, diags) = fastc_syntax::parse(&sf.text);
    if !diags.is_empty() {
        return Err(diags);
    }
    fastc_check::check(&ast, sf)
}

fn has_modules(parsed: &module_cli::ParsedEntry) -> bool {
    !parsed.1.imports.is_empty() || !parsed.1.exports.is_empty()
}

fn check_parsed(sf: &SourceFile, (ast, _, diags): module_cli::ParsedEntry) -> Result<fastc_check::hir::HProgram, Vec<fastc_syntax::Diagnostic>> {
    if !diags.is_empty() {
        return Err(diags);
    }
    fastc_check::check(&ast, sf)
}

/// A library file's diagnostics: everything `check_parsed` reports but
/// a missing `main`.
fn validate_parsed(sf: &SourceFile, (ast, _, diags): module_cli::ParsedEntry) -> Vec<fastc_syntax::Diagnostic> {
    if !diags.is_empty() {
        return diags;
    }
    fastc_check::validate_source(&ast, sf).err().unwrap_or_default()
}

fn report(sf: &SourceFile, diags: &[fastc_syntax::Diagnostic]) {
    for d in diags.iter().take(30) {
        eprintln!("{}", sf.render(d));
    }
    if diags.len() > 30 {
        eprintln!("… and {} more errors", diags.len() - 30);
    }
}

fn compile(path: &str, src: &str, mode: Mode, out: &Path) -> Result<(), i32> {
    let parsed = fastc_syntax::parser::parse_module(src);
    if has_modules(&parsed) {
        let result = module_cli::automatic(path, src, parsed).expect("module entry");
        return build_c(&result?, mode, out);
    }
    let sf = SourceFile::new(path, src);
    let prog = match check_parsed(&sf, parsed) {
        Ok(p) => p,
        Err(d) => {
            report(&sf, &d);
            return Err(1);
        }
    };
    let c = fastc_emit_c::emit_with_options(&prog, path, emit_options());
    build_c(&c, mode, out)
}

fn build_c(c: &str, mode: Mode, out: &Path) -> Result<(), i32> {
    let started = std::time::Instant::now();
    let objs = runtime_objects(mode).map_err(|e| {
        eprintln!("error: building the runtime failed:\n{e}");
        1
    })?;
    timing("runtime_objects", started);
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = fs::create_dir_all(dir);
    }
    let c_path = cache_dir().join("c").join(format!("{:016x}.c", hash_of(c)));
    validate_path(&c_path, false).map_err(|e| { eprintln!("error: {e}"); 1 })?;
    build_lock::publish_source(&c_path, c.as_bytes()).map_err(|e| {
        eprintln!("error: {e}");
        1
    })?;
    let stage = NativeStage::new(out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))
        .map_err(|e| { eprintln!("error: native staging: {e}"); 1 })?;
    let tmp_out = stage.path.join("artifact");
    let (include, lib) = extern_build::library_dirs(c);
    let command = |lto: bool| {
        let mut cmd = Command::new(cc());
        cmd.args(cflags(mode));
        if lto {
            cmd.arg("-flto=auto");
        }
        cmd.arg("-I")
            .arg(runtime_dir().join("include"))
            .args(&include)
            .arg(&c_path);
        if matches!(mode, Mode::Release) && cfg!(target_os = "linux") {
            cmd.arg("-Wl,--gc-sections");
        }
        if cfg!(target_os = "linux") {
            cmd.args(["-pie", "-Wl,-z,relro,-z,now,-z,noexecstack"]);
        }
        cmd.args(&objs).args(&lib).args(extern_build::c_links(c).iter().map(|lib| format!("-l{lib}"))).arg("-lm").arg("-o").arg(&tmp_out);
        cmd
    };
    let run = |mut cmd: Command| cmd.output().map_err(|e| {
        eprintln!(
            "error: can't run the C compiler `{}`: {e}\nhelp: install gcc or clang, or set CC",
            cc()
        );
        1
    });
    let started = std::time::Instant::now();
    // ADR 0104 (NB-B): a large release build optimizes at link time, which
    // GCC spreads over the cores. If that build fails for any reason (no
    // LTO plugin, an older GCC), the plain build runs and its result is
    // the one reported, so a failure reads exactly as it did before.
    let output = match lto_wanted(c, mode) {
        true => {
            let output = run(command(true))?;
            if output.status.success() {
                timing("native_lto", started);
                output
            } else {
                timing("native_lto_fallback", started);
                let _ = fs::remove_file(&tmp_out);
                run(command(false))?
            }
        }
        false => run(command(false))?,
    };
    timing("native_compile_link", started);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if let Some(errors) = extern_build::explain(c, &stderr) {
            eprintln!("{}", errors.join("\n\n"));
            let _ = fs::remove_file(&tmp_out);
            return Err(1);
        }
        eprintln!("error: the C compiler rejected the generated code (this is a fastc bug)");
        eprintln!("{stderr}");
        eprintln!("generated C: {}", c_path.display());
        let _ = fs::remove_file(&tmp_out);
        return Err(1);
    }
    fs::rename(&tmp_out, out).map_err(|e| {
        eprintln!("error: can't write {}: {e}", out.display());
        1
    })?;
    Ok(())
}

/// Bytes of the program's own function definitions in its C: the lines
/// from a definition's first line (at the margin, ending `) {`, not
/// `static` and not `main`) to its closing brace. Shims, types and the
/// runtime's headers are left out; they cost little to optimize.
fn function_bytes(c: &str) -> usize {
    let mut total = 0;
    let mut inside = false;
    for line in c.lines() {
        if !inside && line.ends_with(") {") && !line.starts_with([' ', '\t', '#', '}'])
            && !line.starts_with("static") && !line.starts_with("int main(") {
            inside = true;
        }
        if inside {
            total += line.len() + 1;
            if line == "}" {
                inside = false;
            }
        }
    }
    total
}

/// Function C from which link-time optimization builds faster than one
/// `cc` process (ADR 0104): measured slower or equal up to 0.5 MB, at
/// 1.8–2.8 MB 2.3–2.5× faster.
const LTO_MIN_FUNCTION_BYTES: usize = 1024 * 1024;

/// Whether a release build of `c` optimizes at link time: a GCC driver
/// (Clang's `-flto` is not spread over the cores the same way) and at
/// least [`LTO_MIN_FUNCTION_BYTES`] of the program's own C. Research
/// builds read `FASTC_LTO=on|off`.
fn lto_wanted(c: &str, mode: Mode) -> bool {
    if mode != Mode::Release {
        return false;
    }
    if cfg!(feature = "research-controls") {
        match env::var("FASTC_LTO").as_deref() {
            Ok("on") => return true,
            Ok("off") => return false,
            Ok(_) => { eprintln!("error: FASTC_LTO must be on or off"); exit(2); }
            Err(_) => {}
        }
    }
    function_bytes(c) >= LTO_MIN_FUNCTION_BYTES && driver_is_gcc()
}

/// Whether `cc --version` names the Free Software Foundation, as GCC's
/// does and Clang's (also when installed as `gcc`) doesn't.
fn driver_is_gcc() -> bool {
    Command::new(cc()).arg("--version").output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("Free Software Foundation"))
}

#[test]
fn function_bytes_count_only_the_programs_functions() {
    let c = "static inline int shim(int x) {\n    return x;\n}\ntypedef struct { int a; } T;\n\
int64_t sq_fn(int64_t x_0) {\n    return x_0 * x_0;\n}\nint main(void) {\n    return 0;\n}\n";
    let def = "int64_t sq_fn(int64_t x_0) {\n    return x_0 * x_0;\n}\n";
    assert_eq!(function_bytes(c), def.len());
    assert_eq!(function_bytes(&c.repeat(3)), 3 * def.len());
    assert!(!lto_wanted(c, Mode::Debug) && !lto_wanted(c, Mode::Fast));
}

fn exec(bin: &Path, args: &[String]) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = Command::new(bin).args(args).exec();
        eprintln!("error: can't run {}: {err}", bin.display());
        1
    }
    #[cfg(not(unix))]
    {
        match Command::new(bin).args(args).status() {
            Ok(s) => s.code().unwrap_or(1),
            Err(e) => {
                eprintln!("error: can't run {}: {e}", bin.display());
                1
            }
        }
    }
}

// ---------------------------------------------------------------- runtime & cache

fn cc() -> String {
    env::var("CC").unwrap_or_else(|_| "cc".into())
}

/// A setting that is misspelled fails loudly instead of meaning "off".
fn strict() -> bool {
    match env::var("FASTC_STRICT").as_deref() {
        Err(_) | Ok("" | "0") => false,
        Ok("1") => true,
        Ok(other) => {
            eprintln!("error: FASTC_STRICT is `{other}`; it must be 1 (on) or 0 (off)");
            std::process::exit(2);
        }
    }
}

// Internal research controls: retained for differential testing, not public CLI policy.
fn optimization_flag(name: &str, default: bool) -> bool {
    if !cfg!(feature = "research-controls") {
        return default;
    }
    let canonical = match env::var("FASTC_OPT_PROFILE").as_deref() {
        Err(env::VarError::NotPresent) | Ok("auto") => false,
        Ok("canonical") => true,
        _ => { eprintln!("error: FASTC_OPT_PROFILE must be auto or canonical"); exit(2); }
    };
    match resolve_optimization_flag(env::var(name).as_deref(), default, canonical) {
        Ok(enabled) => enabled,
        Err(reason) => { eprintln!("error: {name}: {reason}"); exit(2); }
    }
}

fn resolve_optimization_flag(value: Result<&str, &env::VarError>, default: bool, canonical: bool) -> Result<bool, &'static str> {
    let enabled = match value {
        Err(env::VarError::NotPresent) => default && !canonical,
        Ok("0") => false,
        Ok("1") => true,
        _ => return Err("must be 1 (on) or 0 (off)"),
    };
    if canonical && enabled {
        return Err("explicit enable conflicts with canonical optimization profile");
    }
    Ok(enabled)
}

#[test]
fn optimization_policy_matrix() {
    for canonical in [false, true] {
        for default in [false, true] {
            assert_eq!(resolve_optimization_flag(Err(&env::VarError::NotPresent), default, canonical), Ok(default && !canonical));
            assert_eq!(resolve_optimization_flag(Ok("0"), default, canonical), Ok(false));
            assert_eq!(resolve_optimization_flag(Ok("1"), default, canonical).ok(), if canonical { None } else { Some(true) });
            for invalid in ["", "true", "2", " 1"] {
                assert!(resolve_optimization_flag(Ok(invalid), default, canonical).is_err());
            }
        }
    }
}

fn emit_options() -> fastc_emit_c::EmitOptions {
    fastc_emit_c::EmitOptions {
        pipeline_layout: optimization_flag("FASTC_PIPELINE_LAYOUT", true),
        ownership_borrow: fact_use::mode("FASTC_OWNERSHIP_BORROW"),
        ownership_move: fact_use::mode("FASTC_OWNERSHIP_MOVE"),
        pipeline_fusion: fact_use::mode("FASTC_PIPELINE_FUSION"),
        ownership_reuse: fact_use::mode("FASTC_OWNERSHIP_REUSE"),
        string_match: optimization_flag("FASTC_STRING_MATCH", true),
        tests: false,
        log_floor: log_build::floor(),
        log_defaults: log_build::defaults(),
        explain: false,
    }
}

/// `--fast`'s optimization level (ADR 0103).
const FAST_LEVEL: &str = "-O0";

fn cflags(mode: Mode) -> Vec<&'static str> {
    // Each float operation rounds on its own (numerical-semantics.md): GCC
    // would otherwise fuse a multiply and an add on targets with FMA.
    let mut f = vec!["-std=gnu11", "-ffp-contract=off"];
    if let Some(flag) = target_cpu_flag() { f.push(flag); }
    if cfg!(target_os = "linux") {
        f.extend(["-fstack-protector-strong", "-fPIE"]);
    }
    match mode {
        Mode::Release => {
            f.extend(["-O3"]);
            // ELF linkers can discard unreachable runtime functions and data.
            // Keep debug instrumentation intact and other hosts unchanged.
            if cfg!(target_os = "linux") {
                f.extend(["-ffunction-sections", "-fdata-sections"]);
            }
        }
        // The level is ADR 0103's measured choice: the shortest build that
        // keeps the program's behaviour, without the sanitizers' cost.
        Mode::Fast => f.push(FAST_LEVEL),
        Mode::Debug => f.extend([
            "-O0",
            "-g",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
            "-fno-omit-frame-pointer",
            "-DFC_DEBUG",
        ]),
    }
    if optimization_flag("FASTC_SYMBOLIC", true) { f.push("-DFC_SYMBOLIC"); }
    if optimization_flag("FASTC_PREDICATE", true) { f.push("-DFC_PREDICATE"); }
    if optimization_flag("FASTC_SIMD", true) { f.push("-DFC_SIMD"); }
    if optimization_flag("FASTC_SIMD_WIDE", true) { f.push("-DFC_SIMD_WIDE"); }
    if optimization_flag("FASTC_SIMD_MAX", true) { f.push("-DFC_SIMD_MAX"); }
    if optimization_flag("FASTC_SIMD_MASK", true) { f.push("-DFC_SIMD_MASK"); }
    if optimization_flag("FASTC_SIMD_UNROLL", true) { f.push("-DFC_SIMD_UNROLL"); }
    if optimization_flag("FASTC_SIMD_NARROW", false) { f.push("-DFC_SIMD_NARROW"); }
    if optimization_flag("FASTC_SIMD_DIRECT_TUNE", true) { f.push("-DFC_SIMD_DIRECT_TUNE"); }
    if strict() {
        f.extend(["-Wall", "-Wextra", "-Werror"]);
    }
    f
}

fn hash_of<T: Hash + ?Sized>(v: &T) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn cache_dir() -> PathBuf {
    if let Ok(d) = env::var("FASTC_CACHE") {
        return PathBuf::from(d);
    }
    if let Ok(d) = env::var("XDG_CACHE_HOME") {
        return PathBuf::from(d).join("fastc");
    }
    env::var_os("HOME").map(PathBuf::from)
        .map(|h| h.join(".cache").join("fastc"))
        .unwrap_or_default()
}

/// Exclusive directory on the destination filesystem, so publication is a rename.
/// Parent directories remain part of the trusted filesystem boundary.
struct NativeStage { path: PathBuf }
impl NativeStage {
    fn new(parent: &Path) -> std::io::Result<Self> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..64 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".fastc-stage-{}-{n}", std::process::id()));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "native staging budget exceeded"))
    }
}
impl Drop for NativeStage {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.path); }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    use std::io::Write;
    // Exclusive creation prevents following a pre-existing temporary symlink.
    // A stale or hostile staging name fails closed rather than being overwritten.
    // Unique per call, too: threads of one process may write the same file.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp{}-{n}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let result = file.write_all(data);
    drop(file);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod security_tests {
    use super::*;
    #[test]
    fn bounded_source_rejects_large_and_invalid_inputs() {
        let dir = NativeStage::new(&env::temp_dir()).unwrap();
        let path = dir.path.join("source.fc");
        fs::write(&path, b"fn main() {}").unwrap();
        assert_eq!(read_bounded_source(&path).unwrap(), "fn main() {}");
        fs::write(&path, [0xff]).unwrap();
        assert!(read_bounded_source(&path).is_err());
        fs::File::create(&path).unwrap().set_len(SOURCE_LIMIT as u64 + 1).unwrap();
        assert!(read_bounded_source(&path).is_err());
        assert!(read_bounded_source(&dir.path).is_err());
    }
    #[test]
    fn exclusive_native_stages_are_distinct_and_cleaned() {
        let parent = NativeStage::new(&env::temp_dir()).unwrap();
        let a = NativeStage::new(&parent.path).unwrap();
        let b = NativeStage::new(&parent.path).unwrap();
        assert_ne!(a.path, b.path);
        let path = a.path.clone();
        drop(a);
        assert!(!path.exists());
        assert!(b.path.is_dir());
    }
    #[cfg(unix)]
    #[test]
    fn atomic_write_does_not_follow_staging_symlink() {
        use std::os::unix::fs::symlink;
        let dir = NativeStage::new(&env::temp_dir()).unwrap();
        let victim = dir.path.join("victim");
        fs::write(&victim, b"original").unwrap();
        let target = dir.path.join("target");
        // Links at the staging names this process could use next.
        for n in 0..64 {
            symlink(&victim, target.with_extension(format!("tmp{}-{n}", std::process::id()))).unwrap();
        }
        let _ = write_atomic(&target, b"replacement");
        assert_eq!(fs::read(&victim).unwrap(), b"original");
        assert!(!fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()));
    }
}
