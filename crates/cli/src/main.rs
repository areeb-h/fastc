//! The `fastc` binary: compiler, runner, checker and formatter in one.

mod artifact_identity;
mod database_cli;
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

use fastc_syntax::{fmt, SourceFile};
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
use cache_paths::{prepare_cache, validate_path};

// Opt-in timing records go to a separate file, never program output.
fn timing(phase: &str, start: std::time::Instant) {
    use std::io::Write;
    if let Some(path) = env::var_os("FASTC_TIMING_FILE") {
        let mut file = fs::OpenOptions::new().create(true).append(true).open(path)
            .expect("open FASTC_TIMING_FILE");
        let record = format!("{}\t{}\t{}\n", std::process::id(), phase, start.elapsed().as_micros());
        file.write_all(record.as_bytes()).expect("write FASTC_TIMING_FILE");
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
  fastc run [--debug] [file] [args…]   compile (cached) and run; no file: the project's main.fc
  fastc build [file] [-o out] [--debug] [--log level]  compile to a native binary; --log warn leaves debug and info logging out
  fastc check [file] [--json|--json-v1]           type-check without compiling
  fastc test [file|dir]… [--filter text] [--release] [--timeout s] [--json]  run the tests (experimental)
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
  fastc capabilities --json            machine-readable feature discovery (experimental)
  fastc docs <receiver> --json [--signatures] discover builtin APIs (experimental)
  fastc docs std.<module> --source     the std module's shipped source and C shim (experimental)
  fastc docs --openapi [3.1] app.fc    OpenAPI for the routes app.fc serves, without running it (experimental)
  fastc docs --logs [--check-index] app.fc  every log event app.fc writes, without running it (experimental)
  fastc check-buffer <file>           check UTF-8 stdin as entry source (JSON v1) (experimental)\n  fastc symbols <file> --json [--locals] [--name exact] inspect checked standalone declarations (experimental)
  fastc examples [name]              list or print embedded source examples
  fastc lsp                          native stdio protocol foundation (experimental)
  fastc agent [--json | topics | topic NAME | query SECTION [KEY] | context BYTES TOPIC... | recipes | recipe NAME] offline agent reference and lookups
  fastc ui facts|client|classes|assets  experimental view facts, browser code and assets
  fastc doctor                       inspect toolchain configuration
  fastc version (experimental)

--debug builds with AddressSanitizer, UBSan and the leak tracker.
Environment: CC (C compiler, default `cc`), FASTC_CACHE (cache directory),
FASTC_TIMING_FILE (append PID, phase and microseconds as TSV),
FASTC_STRICT=1 (compile generated C with -Wall -Wextra -Werror),
FASTC_TARGET_CPU (portable default; x86-64-v2/v3/v4 on x86_64),

Optimizations are selected automatically. No tuning is required.

";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Mode {
    Release,
    Debug,
}

fn main() {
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
        "fmt" => cmd_fmt(rest),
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
        "version" | "--version" | "-V" => {
            println!("fastc {VERSION}");
            0
        }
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
    let mut file = None;
    let mut prog_args = Vec::new();
    for a in args {
        if file.is_none() && a == "--debug" {
            debug = true;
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
    let mode = if debug { Mode::Debug } else { Mode::Release };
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
    let mut out = None;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--debug" => debug = true,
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
    let mode = if debug { Mode::Debug } else { Mode::Release };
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
    if has_modules(&parsed) {
        return if json == CheckOutput::Human {
            module_cli::automatic_frontend(&path, &src, parsed).expect("module entry").map_or_else(|code| code, |_| 0)
        } else {
            module_cli::automatic_json(&path, &src, json == CheckOutput::JsonV1, parsed).expect("module entry")
        };
    }
    let sf = SourceFile::new(path, src);
    let diags = match check_parsed(&sf, parsed) {
        Ok(_) => Vec::new(),
        Err(d) => d,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormatOutput { Write, Check, Stdout }

fn fmt_args(args: &[String]) -> Result<(Vec<&str>, FormatOutput), &'static str> {
    let mut files = Vec::new();
    let mut mode = FormatOutput::Write;
    let mut positional = false;
    for arg in args {
        match arg.as_str() {
            "--" if !positional => positional = true,
            "--check" | "--stdout" if !positional => {
                if mode != FormatOutput::Write { return Err("conflicting format options"); }
                mode = if arg == "--check" { FormatOutput::Check } else { FormatOutput::Stdout };
            }
            option if !positional && option.starts_with('-') => return Err("unknown format option"),
            file => files.push(file),
        }
    }
    if files.is_empty() { return Err("fastc fmt needs at least one file"); }
    if mode == FormatOutput::Stdout && files.len() != 1 {
        return Err("--stdout requires exactly one file");
    }
    Ok((files, mode))
}

fn cmd_fmt(args: &[String]) -> i32 {
    let (files, mode) = match fmt_args(args) {
        Ok(parsed) => parsed,
        Err(message) => { eprintln!("error: {message}"); return 2; }
    };
    let mut code = 0;
    for f in files {
        let (path, src) = match read_source(f) {
            Ok(x) => x,
            Err(c) => return c,
        };
        let out = fmt::format(&src);
        if mode == FormatOutput::Stdout {
            print!("{out}");
        } else if out != src {
            if mode == FormatOutput::Check {
                println!("{path}: would be reformatted");
                code = 1;
            } else if let Err(e) = fs::write(&path, out) {
                eprintln!("error: can't write {path}: {e}");
                return 1;
            }
        }
    }
    code
}

#[test]
fn format_argument_contract() {
    fn parse(args: &[&str]) -> Result<(Vec<String>, FormatOutput), &'static str> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        fmt_args(&args).map(|(files, mode)| (files.into_iter().map(str::to_owned).collect(), mode))
    }
    assert_eq!(parse(&["--stdout", "a.fc"]), Ok((vec!["a.fc".into()], FormatOutput::Stdout)));
    assert_eq!(parse(&["a.fc", "--check"]), Ok((vec!["a.fc".into()], FormatOutput::Check)));
    assert_eq!(parse(&["--", "-a.fc"]), Ok((vec!["-a.fc".into()], FormatOutput::Write)));
    for args in [&[][..], &["--stdout", "a.fc", "b.fc"][..], &["a.fc", "--chek"][..], &["a.fc", "--check", "--stdout"][..]] {
        assert!(parse(args).is_err(), "{args:?}");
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
    let sf = SourceFile::new(path.clone(), src);
    match check_parsed(&sf, parsed) {
        Ok(prog) => {
            print!("{}", fastc_emit_c::emit_with_options(&prog, &path, emit_options()));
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
    let mut cmd = Command::new(cc());
    cmd.args(cflags(mode))
        .arg("-I")
        .arg(runtime_dir().join("include"))
        .arg(&c_path);
    if matches!(mode, Mode::Release) && cfg!(target_os = "linux") {
        cmd.arg("-Wl,--gc-sections");
    }
    if cfg!(target_os = "linux") {
        cmd.args(["-pie", "-Wl,-z,relro,-z,now,-z,noexecstack"]);
    }
    cmd.args(&objs).args(extern_build::c_links(c).iter().map(|lib| format!("-l{lib}"))).arg("-lm").arg("-o").arg(&tmp_out);
    let started = std::time::Instant::now();
    let output = cmd.output().map_err(|e| {
        eprintln!(
            "error: can't run the C compiler `{}`: {e}\nhelp: install gcc or clang, or set CC",
            cc()
        );
        1
    })?;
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

fn runtime_hash() -> u64 {
    hash_of(RUNTIME)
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

fn runtime_dir() -> PathBuf {
    cache_dir().join(format!("rt-{:016x}", runtime_hash()))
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

/// Unpack the embedded runtime once and compile it once per mode.
// Only generated-code feature defines are excluded. Keep every other flag,
// including sanitizers, debug, strict warnings and future unknown flags.
fn runtime_cflags(mode: Mode) -> Vec<&'static str> {
    cflags(mode).into_iter().filter(|flag| !matches!(*flag,
        "-DFC_SYMBOLIC" | "-DFC_PREDICATE" | "-DFC_SIMD" |
        "-DFC_SIMD_WIDE" | "-DFC_SIMD_MAX" | "-DFC_SIMD_MASK" |
        "-DFC_SIMD_UNROLL" | "-DFC_SIMD_NARROW" | "-DFC_SIMD_DIRECT_TUNE" |
        "-DFC_PIPELINE_LAYOUT"
    )).collect()
}

// The embedded runtime must remain independent of generated-code feature
// defines. If this changes, revisit runtime_cflags before sharing objects.
#[cfg(test)]
mod runtime_flag_tests {
    use super::RUNTIME;

    #[test]
    fn runtime_does_not_depend_on_generated_code_flags() {
        for (path, source) in RUNTIME {
            for flag in [
                "FC_SYMBOLIC", "FC_PREDICATE", "FC_SIMD", "FC_PIPELINE_LAYOUT",
                "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_STRING_MATCH",
            ] {
                assert!(!source.contains(flag),
                    "{path} depends on {flag}; revisit runtime cache isolation");
            }
        }
    }
}

fn runtime_objects(mode: Mode) -> Result<Vec<PathBuf>, String> {
    let dir = runtime_dir();
    for (rel, text) in RUNTIME {
        let p = dir.join(rel);
        validate_path(&p, false).map_err(|e| e.to_string())?;
        match fs::symlink_metadata(&p) {
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    return Err(format!("invalid cached runtime source: {}", p.display()));
                }
                if meta.len() != text.len() as u64 {
                    return Err(format!("cached runtime source has unexpected length: {}", p.display()));
                }
                use std::io::Read;
                let mut bytes = Vec::new();
                fs::File::open(&p).and_then(|f| f.take(text.len() as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|e| e.to_string())?;
                if bytes != text.as_bytes() {
                    return Err(format!("cached runtime source differs from embedded source: {}", p.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                write_atomic(&p, text.as_bytes()).map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let flags = runtime_cflags(mode);
    let identity = executable_cache::runtime_identity(mode)
        .map_err(|_| "cannot identify native toolchain".to_owned())?;
    let obj_dir = dir.join(format!("obj-v2-{:016x}", hash_of(&(flags.clone(), identity))));
    let mut objs = Vec::new();
    let mut misses = Vec::new();
    for (rel, _) in RUNTIME.iter().filter(|(r, _)| r.ends_with(".c")) {
        let name = Path::new(rel).file_stem().unwrap().to_string_lossy();
        let obj = obj_dir.join(format!("{name}.o"));
        if !validate_path(&obj, false).map_err(|e| e.to_string())? {
            misses.push((*rel, obj.clone()));
        }
        objs.push(obj);
    }
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    let queue = std::sync::Mutex::new(misses.into_iter());
    let count = queue.lock().map_err(|_| "runtime queue poisoned")?.len().min(workers);
    std::thread::scope(|scope| -> Result<(), String> {
        let handles: Vec<_> = (0..count).map(|_| {
            let (queue, dir, obj_dir, flags) = (&queue, &dir, &obj_dir, &flags);
            scope.spawn(move || -> Result<(), String> {
                loop {
                    let next = queue.lock().map_err(|_| "runtime queue poisoned")?.next();
                    let Some((rel, obj)) = next else { break };
                    let _lock = build_lock::acquire(&obj).map_err(|e| e.to_string())?;
                    if validate_path(&obj, false).map_err(|e| e.to_string())? { continue; }
                    let stage = NativeStage::new(obj_dir).map_err(|e| e.to_string())?;
                    let tmp = stage.path.join("object.o");
                    let out = Command::new(cc()).args(flags)
                        .arg("-I").arg(dir.join("include"))
                        .arg("-c").arg(dir.join(rel)).arg("-o").arg(&tmp)
                        .output().map_err(|e| format!("can't run `{}`: {e}", cc()))?;
                    if !out.status.success() {
                        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
                    }
                    fs::rename(&tmp, &obj).map_err(|e| e.to_string())?;
                }
                Ok(())
            })
        }).collect();
        let mut result = Ok(());
        for handle in handles {
            let status = handle.join().unwrap_or_else(|_| Err("runtime worker panicked".into()));
            if result.is_ok() { result = status; }
        }
        result
    })?;
    Ok(objs)
}
