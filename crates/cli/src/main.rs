//! The `fastc` binary: compiler, runner, checker and formatter in one.

#[cfg(test)]
mod artifact_identity;
#[cfg(test)]
mod artifact_store;
#[cfg(test)]
mod toolchain_identity;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{exit, Command};
use std::{env, fs};

use fastc_syntax::{fmt, parse, SourceFile};
mod module_cli;
mod export_cli;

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
    ("src/str.c", include_str!("../../../runtime/src/str.c")),
    ("src/map.c", include_str!("../../../runtime/src/map.c")),
];

const HELP: &str = "\
fastc — a readable language that compiles to C

usage:
  fastc run <file> [--debug] [args…]   compile (cached) and run
  fastc build <file> [-o out] [--debug] compile to a native binary
  fastc check <file> [--json|--json-v1]           type-check without compiling
  fastc check-modules <root> <entry>    experimental local module check
  fastc explain-modules <root> <entry>  experimental module graph C output
  fastc build-modules <root> <entry> -o <out> [--debug]  experimental native build
  fastc fmt <file>… [--check]           format in place (or just check)
  fastc explain-c <file>                print the generated C
  fastc export-classifier <file> <name> experimental native C export
  fastc version

--debug builds with AddressSanitizer, UBSan and the leak tracker.
Environment: CC (C compiler, default `cc`), FASTC_CACHE (cache directory),
FASTC_TIMING_FILE (append PID, phase and microseconds as TSV),
FASTC_STRICT=1 (compile generated C with -Wall -Wextra -Werror),
FASTC_SYMBOLIC=1 (experimental guarded symbolic reductions; default off).
FASTC_PREDICATE=1 (experimental predicated bounded reductions; requires symbolic mode; default off).
FASTC_SIMD=1 (experimental explicit vector reductions; requires symbolic mode; default off).
FASTC_SIMD_WIDE=1 (experimental CPU-dispatched AVX2; requires SIMD and symbolic mode; default off).
FASTC_SIMD_MAX=1 (experimental CPU-dispatched AVX-512; requires wide SIMD; default off).
FASTC_SIMD_MASK=1 (experimental proof-driven vector mask elision; requires SIMD; default off).
FASTC_SIMD_UNROLL=1 (experimental independent wide vector accumulators; requires wide SIMD; default off).
FASTC_SIMD_NARROW=1 (experimental mixed precision AVX-512; requires max SIMD; default off).
FASTC_PIPELINE_LAYOUT=1 (experimental narrow local pipeline storage; default off).
FASTC_OWNERSHIP_TRANSFER=1 (experimental fresh local array return transfer; default off).
FASTC_STRING_MATCH=1 (experimental literal string dispatch and classifier substring views; default off).
FASTC_SIMD_DIRECT_TUNE=1 (experimental explicit AVX-512 widening and packed horizontal reduction; default off).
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
    if matches!(cmd.as_str(), "run" | "build" | "build-modules") {
        if let Err(e) = prepare_cache() {
            eprintln!("error: unsafe or unavailable build cache: {e}");
            exit(1);
        }
    }
    let code = match cmd.as_str() {
        "run" => cmd_run(rest),
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "check-modules" => module_cli::check(rest),
        "explain-modules" => module_cli::explain(rest),
        "build-modules" => module_cli::build(rest),
        "fmt" => cmd_fmt(rest),
        "explain-c" => cmd_explain(rest),
        "export-classifier" => export_cli::run(rest),
        "version" | "--version" | "-V" => {
            println!("fastc {VERSION}");
            0
        }
        "help" | "--help" | "-h" => {
            print!("{HELP}");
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
    let Some(file) = file else {
        eprintln!("error: `fastc run` needs a file\nhelp: fastc run app.fc");
        return 2;
    };
    let mode = if debug { Mode::Debug } else { Mode::Release };
    let (path, src) = match read_source(&file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    // The cache key is the generated C itself (plus everything that turns it
    // into a binary), so a changed compiler can never reuse a stale binary.
    let started = std::time::Instant::now();
    let sf = SourceFile::new(path.clone(), src);
    let prog = match front_end(&sf) {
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
    let key = hash_of(&(c.as_str(), mode, runtime_hash(), cc(), cflags(mode)));
    let bin = cache_dir().join("bin").join(format!("{key:016x}"));
    if !bin.exists() {
        if let Err(code) = build_c(&c, mode, &bin) {
            return code;
        }
    }
    exec(&bin, &prog_args)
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
            _ if file.is_none() => file = Some(a.clone()),
            _ => {
                eprintln!("error: unexpected argument `{a}`");
                return 2;
            }
        }
    }
    let Some(file) = file else {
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
    file.map(|path| (path, json)).ok_or("fastc check needs a file")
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
    let sf = SourceFile::new(path, src);
    let diags = match front_end(&sf) {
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

fn cmd_fmt(args: &[String]) -> i32 {
    let check_only = args.iter().any(|a| a == "--check");
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if files.is_empty() {
        eprintln!("error: `fastc fmt` needs at least one file");
        return 2;
    }
    let mut code = 0;
    for f in files {
        let (path, src) = match read_source(f) {
            Ok(x) => x,
            Err(c) => return c,
        };
        let out = fmt::format(&src);
        if out != src {
            if check_only {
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

fn cmd_explain(args: &[String]) -> i32 {
    let Some(file) = args.first() else {
        eprintln!("error: `fastc explain-c` needs a file");
        return 2;
    };
    let (path, src) = match read_source(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let sf = SourceFile::new(path.clone(), src);
    match front_end(&sf) {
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

fn front_end(sf: &SourceFile) -> Result<fastc_check::hir::HProgram, Vec<fastc_syntax::Diagnostic>> {
    let (ast, diags) = parse(&sf.text);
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
    let sf = SourceFile::new(path, src);
    let prog = match front_end(&sf) {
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
    write_atomic(&c_path, c.as_bytes()).map_err(|e| {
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
    cmd.args(&objs).arg("-lm").arg("-o").arg(&tmp_out);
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
        eprintln!("error: the C compiler rejected the generated code (this is a fastc bug)");
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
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

fn emit_options() -> fastc_emit_c::EmitOptions {
    let string_match = match env::var("FASTC_STRING_MATCH").as_deref() {
        Err(_) | Ok("" | "0") => false,
        Ok("1") => true,
        Ok(other) => {
            eprintln!("error: FASTC_STRING_MATCH is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    };
    fastc_emit_c::EmitOptions {
        pipeline_layout: pipeline_layout(), ownership_transfer: ownership_transfer(), string_match,
    }
}

fn ownership_transfer() -> bool {
    match env::var("FASTC_OWNERSHIP_TRANSFER").as_deref() {
        Err(_) | Ok("" | "0") => false,
        Ok("1") => true,
        Ok(other) => {
            eprintln!("error: FASTC_OWNERSHIP_TRANSFER is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
}

fn pipeline_layout() -> bool {
    match env::var("FASTC_PIPELINE_LAYOUT").as_deref() {
        Err(_) | Ok("" | "0") => false,
        Ok("1") => true,
        Ok(other) => {
            eprintln!("error: FASTC_PIPELINE_LAYOUT is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
}

fn cflags(mode: Mode) -> Vec<&'static str> {
    let mut f = vec!["-std=gnu11"];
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
    match env::var("FASTC_SYMBOLIC").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SYMBOLIC"),
        Ok(other) => {
            eprintln!("error: FASTC_SYMBOLIC is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_PREDICATE").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_PREDICATE"),
        Ok(other) => {
            eprintln!("error: FASTC_PREDICATE is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD_WIDE").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD_WIDE"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD_WIDE is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD_MAX").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD_MAX"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD_MAX is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD_MASK").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD_MASK"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD_MASK is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD_UNROLL").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD_UNROLL"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD_UNROLL is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD_NARROW").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD_NARROW"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD_NARROW is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
    match env::var("FASTC_SIMD_DIRECT_TUNE").as_deref() {
        Err(_) | Ok("" | "0") => {}
        Ok("1") => f.push("-DFC_SIMD_DIRECT_TUNE"),
        Ok(other) => {
            eprintln!("error: FASTC_SIMD_DIRECT_TUNE is `{other}`; it must be 1 (on) or 0 (off)");
            exit(2);
        }
    }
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

// This is a local-user trust boundary, not protection against a compromised
// account or concurrent mutation by a trusted owner.
fn prepare_cache() -> std::io::Result<()> {
    let root = cache_dir();
    if root.as_os_str().is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,
            "set FASTC_CACHE or HOME; shared temporary cache is disabled"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(&root)?;
        let meta = fs::symlink_metadata(&root)?;
        if !meta.is_dir() || meta.mode() & 0o022 != 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                "cache must be a real directory without group/other write access"));
        }
        // Compare ownership with a newly created exclusive file, avoiding
        // reliance on environment variables for the effective user identity.
        let probe = root.join(format!(".owner-probe-{}", std::process::id()));
        let file = fs::OpenOptions::new().write(true).create_new(true).open(&probe)?;
        let owner = file.metadata().map(|m| m.uid());
        drop(file);
        fs::remove_file(&probe)?;
        let owner = owner?;
        let mut pending = vec![(root, 0usize)];
        let mut entries = 0usize;
        while let Some((dir, depth)) = pending.pop() {
            if depth > 32 { return Err(cache_limit()); }
            let Some(m) = cache_scan_entry(fs::symlink_metadata(&dir), depth != 0)? else { continue };
            if !m.is_dir() || m.uid() != owner || m.mode() & 0o022 != 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                    format!("unsafe cache directory: {}", dir.display())));
            }
            let Some(children) = cache_scan_entry(fs::read_dir(&dir), depth != 0)? else { continue };
            for entry in children {
                entries += 1;
                if entries > 100_000 { return Err(cache_limit()); }
                let entry = entry?;
                let Some(m) = cache_scan_entry(fs::symlink_metadata(entry.path()), true)? else { continue };
                if m.is_dir() {
                    pending.push((entry.path(), depth + 1));
                } else if !m.is_file() || m.uid() != owner || m.mode() & 0o022 != 0 || m.nlink() != 1 {
                    return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                        format!("unsafe cache entry: {}", entry.path().display())));
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(&root)?;
        if !fs::symlink_metadata(&root)?.is_dir() {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                "cache must be a real directory"));
        }
    }
    Ok(())
}

// Concurrent trusted builders may remove staging entries after enumeration.
 // Only disappearance of descendants is tolerated; root and all other errors
 // remain fatal. This scan is not protection against a hostile same-UID writer.
#[cfg(unix)]
fn cache_scan_entry<T>(result: std::io::Result<T>, descendant: bool) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if descendant && e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(all(test, unix))]
#[test]
fn cache_scan_tolerates_only_disappearing_descendants() {
    use std::io::{Error, ErrorKind};
    assert_eq!(cache_scan_entry(Ok(7), true).unwrap(), Some(7));
    assert_eq!(cache_scan_entry::<()>(Err(Error::from(ErrorKind::NotFound)), true).unwrap(), None);
    assert!(cache_scan_entry::<()>(Err(Error::from(ErrorKind::NotFound)), false).is_err());
    assert!(cache_scan_entry::<()>(Err(Error::from(ErrorKind::PermissionDenied)), true).is_err());
}

fn cache_limit() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, "cache validation budget exceeded")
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
        let tmp = target.with_extension(format!("tmp{}", std::process::id()));
        symlink(&victim, &tmp).unwrap();
        assert!(write_atomic(&target, b"replacement").is_err());
        assert_eq!(fs::read(victim).unwrap(), b"original");
        assert!(!target.exists());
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
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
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
                "FASTC_OWNERSHIP_TRANSFER", "FASTC_STRING_MATCH",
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
    let obj_dir = dir.join(format!("obj-{:016x}", hash_of(&(flags.clone(), cc()))));
    let mut objs = Vec::new();
    for (rel, _) in RUNTIME.iter().filter(|(r, _)| r.ends_with(".c")) {
        let name = Path::new(rel)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let obj = obj_dir.join(format!("{name}.o"));
        if !obj.exists() {
            fs::create_dir_all(&obj_dir).map_err(|e| e.to_string())?;
            let stage = NativeStage::new(&obj_dir).map_err(|e| e.to_string())?;
            let tmp = stage.path.join("object.o");
            let out = Command::new(cc())
                .args(&flags)
                .arg("-I")
                .arg(dir.join("include"))
                .arg("-c")
                .arg(dir.join(rel))
                .arg("-o")
                .arg(&tmp)
                .output()
                .map_err(|e| format!("can't run `{}`: {e}", cc()))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).into_owned());
            }
            fs::rename(&tmp, &obj).map_err(|e| e.to_string())?;
        }
        objs.push(obj);
    }
    Ok(objs)
}
