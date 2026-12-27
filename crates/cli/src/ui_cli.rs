//! `fastc ui`: compiler outputs for declarative views (docs/ui-design.md):
//! agent facts, the page enhancement script, the class inventory and a
//! content-hashed asset pipeline. Every command checks the whole program
//! first, so its output describes code that compiles.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use fastc_syntax::ui;
use fastc_syntax::SourceFile;

const USAGE: &str = "usage:
  fastc ui facts FILE [--view NAME] [--select a,b,…]
  fastc ui client FILE [-o OUT.js] [--wasm-url /PATH.wasm]
  fastc ui wasm FILE -o OUT.wasm
  fastc ui classes FILE [-o OUT.txt]
  fastc ui assets --out-dir DIR --url-prefix /PREFIX/ --module OUT.fc [--client FILE] [--css FILE]…

`wasm` and `assets` build a file's client views for the browser with a C
compiler and linker for wasm32: FASTC_WASM_CC (default `clang
--target=wasm32`; a compiler named here must target wasm32 itself) and
FASTC_WASM_LD (default `wasm-ld`).

facts sections: params, state, derived, events, fields, dependencies, styles, effects, boundary";

pub(super) fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("facts") => facts(&args[1..]),
        Some("client") => single_output(&args[1..], Output::Client),
        Some("wasm") => wasm(&args[1..]),
        Some("classes") => single_output(&args[1..], Output::Classes),
        Some("assets") => assets(&args[1..]),
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            0
        }
        _ => {
            eprintln!("error: expected a `fastc ui` command\n{USAGE}");
            2
        }
    }
}

/// Check the whole program (with its modules), then resolve its views.
fn checked_views(file: &str) -> Result<(String, ui::ir::Module), i32> {
    let (path, src) = super::read_source(file)?;
    let parsed = fastc_syntax::parser::parse_module(&src);
    if parsed.0.views.is_empty() && parsed.2.is_empty() {
        eprintln!("error: {path} declares no views");
        return Err(1);
    }
    let program = parsed.0.clone();
    match super::module_cli::automatic_validate(&path, &src, parsed) {
        Some(Ok(())) => {}
        Some(Err(code)) => return Err(code),
        None => {
            eprintln!("error: {path} needs module-aware compilation");
            return Err(1);
        }
    }
    let mut diags = Vec::new();
    let module = ui::analyze(&program, &mut diags);
    if !diags.is_empty() {
        super::report(&SourceFile::new(path.clone(), src.clone()), &diags);
        return Err(1);
    }
    Ok((src, module))
}

fn facts(args: &[String]) -> i32 {
    let mut file = None;
    let mut view = None;
    let mut select: BTreeSet<String> = BTreeSet::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--view" => match it.next() {
                Some(v) => view = Some(v.clone()),
                None => return usage("--view needs a name"),
            },
            "--select" => match it.next() {
                Some(v) => {
                    for s in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        if !ui::facts::SECTIONS.contains(&s) {
                            return usage(&format!("unknown facts section `{s}`"));
                        }
                        select.insert(s.to_owned());
                    }
                }
                None => return usage("--select needs sections"),
            },
            o if o.starts_with('-') => return usage(&format!("unknown option `{o}`")),
            f if file.is_none() => file = Some(f.to_owned()),
            f => return usage(&format!("unexpected argument `{f}`")),
        }
    }
    let Some(file) = file else { return usage("fastc ui facts needs a file") };
    let (src, module) = match checked_views(&file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let select: BTreeSet<&str> = select.iter().map(String::as_str).collect();
    match ui::facts::facts(&module, &src, view.as_deref(), &select) {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[derive(Clone, Copy)]
enum Output {
    Client,
    Classes,
}

fn single_output(args: &[String], what: Output) -> i32 {
    let mut file = None;
    let mut out = None;
    let mut wasm_url = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => match it.next() {
                Some(o) => out = Some(o.clone()),
                None => return usage("-o needs a path"),
            },
            "--wasm-url" if matches!(what, Output::Client) => match it.next() {
                Some(u) if valid_asset_url(u) => wasm_url = Some(u.clone()),
                _ => return usage("--wasm-url needs a local path such as /assets/app.wasm"),
            },
            o if o.starts_with('-') => return usage(&format!("unknown option `{o}`")),
            f if file.is_none() => file = Some(f.to_owned()),
            f => return usage(&format!("unexpected argument `{f}`")),
        }
    }
    let Some(file) = file else { return usage("a file is required") };
    let (_, module) = match checked_views(&file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let text = match what {
        Output::Classes => ui::facts::class_inventory(&module),
        Output::Client => {
            if module.views.iter().any(|v| v.client()) && wasm_url.is_none() {
                eprintln!("error: {file} has client views; give the URL their WebAssembly build is served at with --wasm-url");
                return 1;
            }
            match ui::client::javascript(&module, wasm_url.as_deref()) {
                Some(js) => js,
                None => {
                    eprintln!("note: no view is interactive; no enhancement script generated");
                    String::new()
                }
            }
        }
    };
    write_or_print(out.as_deref(), text.as_bytes())
}

fn write_or_print(out: Option<&str>, bytes: &[u8]) -> i32 {
    match out {
        Some(path) => match write_atomic(Path::new(path), bytes) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("error: can't write {path}: {e}");
                1
            }
        },
        None => {
            print!("{}", String::from_utf8_lossy(bytes));
            0
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if super::output_path::writes_in_place(path) {
        return super::output_path::write_into(path, bytes);
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("fastc-tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn usage(msg: &str) -> i32 {
    eprintln!("error: {msg}\n{USAGE}");
    2
}

fn content_hash(bytes: &[u8]) -> String {
    let mut h = super::sha256::Sha256::new();
    h.update(bytes);
    h.hex()[..16].to_owned()
}

/// A URL prefix for local assets: `/` then safe path segments, ending `/`.
fn valid_prefix(p: &str) -> bool {
    p.starts_with('/') && p.ends_with('/') && !p.starts_with("//") && p.len() <= 128
        && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
        && !p.contains("..")
}

/// A local asset URL: `/` then safe path segments.
fn valid_asset_url(u: &str) -> bool {
    u.starts_with('/') && !u.starts_with("//") && u.len() <= 256 && !u.contains("..")
        && u.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

/// File stems used in asset names: ASCII letters, digits, `-` and `_`.
fn safe_stem(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    (!stem.is_empty() && stem.len() <= 64 && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| stem.to_owned())
}

const MAX_ASSET_BYTES: usize = 8 * 1024 * 1024;

/// `fastc ui assets`: copy stylesheets and generated client code under
/// content-hashed names, write a manifest and a Fastc module exposing the
/// URLs, so pages always reference the exact bytes that were built.
fn assets(args: &[String]) -> i32 {
    let mut out_dir: Option<PathBuf> = None;
    let mut prefix: Option<String> = None;
    let mut module_out: Option<PathBuf> = None;
    let mut client: Option<String> = None;
    let mut css: Vec<PathBuf> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned();
        match a.as_str() {
            "--out-dir" => out_dir = value().map(PathBuf::from),
            "--url-prefix" => prefix = value(),
            "--module" => module_out = value().map(PathBuf::from),
            "--client" => client = value(),
            "--css" => match value() {
                Some(p) => css.push(PathBuf::from(p)),
                None => return usage("--css needs a file"),
            },
            o => return usage(&format!("unexpected argument `{o}`")),
        }
    }
    let (Some(out_dir), Some(prefix), Some(module_out)) = (out_dir, prefix, module_out) else {
        return usage("--out-dir, --url-prefix and --module are required");
    };
    if !valid_prefix(&prefix) {
        return usage("--url-prefix must be a local path such as /assets/");
    }
    let mut entries: Vec<(String, String, String)> = Vec::new(); // (kind, source, url)
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for path in &css {
        let Some(stem) = safe_stem(path) else {
            eprintln!("error: stylesheet names may use letters, digits, `-` and `_`: {}", path.display());
            return 1;
        };
        if path.extension().and_then(|e| e.to_str()) != Some("css") {
            eprintln!("error: {} is not a .css file", path.display());
            return 1;
        }
        let bytes = match fs::read(path) {
            Ok(b) if b.len() <= MAX_ASSET_BYTES => b,
            Ok(_) => {
                eprintln!("error: {} exceeds the {MAX_ASSET_BYTES}-byte asset limit", path.display());
                return 1;
            }
            Err(e) => {
                eprintln!("error: can't read {}: {e}", path.display());
                return 1;
            }
        };
        let name = format!("{stem}.{}.css", content_hash(&bytes));
        entries.push(("stylesheet".into(), path.display().to_string(), format!("{prefix}{name}")));
        files.push((name, bytes));
    }
    if let Some(file) = &client {
        let (_, module) = match checked_views(file) {
            Ok(x) => x,
            Err(code) => return code,
        };
        // Client views run in the browser from a WebAssembly build of the
        // same program; the script loads it from its content-hashed URL.
        let mut wasm_url = None;
        if module.views.iter().any(|v| v.client()) {
            let bytes = match build_wasm(file) {
                Ok(b) => b,
                Err(code) => return code,
            };
            let name = format!("fastc-ui.{}.wasm", content_hash(&bytes));
            let url = format!("{prefix}{name}");
            entries.push(("wasm".into(), file.clone(), url.clone()));
            files.push((name, bytes));
            wasm_url = Some(url);
        }
        if let Some(js) = ui::client::javascript(&module, wasm_url.as_deref()) {
            let bytes = js.into_bytes();
            let name = format!("fastc-ui.{}.js", content_hash(&bytes));
            entries.push(("script".into(), file.clone(), format!("{prefix}{name}")));
            files.push((name, bytes));
        }
    }
    for (name, bytes) in &files {
        if let Err(e) = write_atomic(&out_dir.join(name), bytes) {
            eprintln!("error: can't write {}: {e}", out_dir.join(name).display());
            return 1;
        }
    }
    let js = ui::client::js_str;
    let manifest = format!(
        "{{\"schema\":\"fastc-ui-assets-1\",\"assets\":[{}]}}\n",
        entries.iter().map(|(k, s, u)| format!("{{\"kind\":{},\"source\":{},\"url\":{}}}", js(k), js(s), js(u))).collect::<Vec<_>>().join(",")
    );
    if let Err(e) = write_atomic(&out_dir.join("manifest.json"), manifest.as_bytes()) {
        eprintln!("error: can't write manifest: {e}");
        return 1;
    }
    let list = |kind: &str| entries.iter().filter(|(k, _, _)| k == kind).map(|(_, _, u)| js(u)).collect::<Vec<_>>().join(", ");
    let module = format!(
        "# Generated by `fastc ui assets`; do not edit.\nexport fn stylesheet_urls() -> [str] = [{}]\nexport fn script_urls() -> [str] = [{}]\n",
        list("stylesheet"),
        list("script")
    );
    if let Err(e) = write_atomic(&module_out, module.as_bytes()) {
        eprintln!("error: can't write {}: {e}", module_out.display());
        return 1;
    }
    for (_, _, url) in &entries {
        println!("{url}");
    }
    0
}

/// The freestanding C library the browser build links instead of a
/// system libc (runtime/wasm, ADR 0076).
const WASM_SHIM: &[(&str, &str)] = &[
    ("include/stdio.h", include_str!("../../../runtime/wasm/include/stdio.h")),
    ("include/stdlib.h", include_str!("../../../runtime/wasm/include/stdlib.h")),
    ("include/string.h", include_str!("../../../runtime/wasm/include/string.h")),
    ("include/unistd.h", include_str!("../../../runtime/wasm/include/unistd.h")),
    ("include/math.h", include_str!("../../../runtime/wasm/include/math.h")),
    ("include/sys/mman.h", include_str!("../../../runtime/wasm/include/sys/mman.h")),
    ("include/sys/types.h", include_str!("../../../runtime/wasm/include/sys/types.h")),
    ("libc.c", include_str!("../../../runtime/wasm/libc.c")),
];

const MAX_WASM_BYTES: u64 = 16 * 1024 * 1024;

/// `fastc ui wasm`: the browser build of a file's client views.
fn wasm(args: &[String]) -> i32 {
    let mut file = None;
    let mut out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => match it.next() {
                Some(o) => out = Some(o.clone()),
                None => return usage("-o needs a path"),
            },
            o if o.starts_with('-') => return usage(&format!("unknown option `{o}`")),
            f if file.is_none() => file = Some(f.to_owned()),
            f => return usage(&format!("unexpected argument `{f}`")),
        }
    }
    let (Some(file), Some(out)) = (file, out) else { return usage("fastc ui wasm needs a file and -o OUT.wasm") };
    match build_wasm(&file) {
        Ok(bytes) => write_or_print(Some(&out), &bytes),
        Err(code) => code,
    }
}

/// Compiles a file's client views to WebAssembly: the file's program, with
/// a generated `main` that renders the client view the browser names, is
/// emitted as C like any native build, then compiled for wasm32 with the
/// runtime and its freestanding C library.
fn build_wasm(file: &str) -> Result<Vec<u8>, i32> {
    let (_, module) = checked_views(file)?;
    let Some(entry) = ui::client::wasm_entry(&module) else {
        eprintln!("error: {file} declares no client views");
        return Err(1);
    };
    let (path, src) = super::read_source(file)?;
    let mut parsed = fastc_syntax::parser::parse_module(&src);
    let generated = fastc_syntax::parser::parse_module(&entry);
    if !generated.2.is_empty() {
        eprintln!("internal error: the generated browser entry does not parse");
        return Err(1);
    }
    // The browser build's entry replaces the file's own `main`.
    parsed.0.fns.retain(|f| f.name != "main");
    parsed.0.fns.extend(generated.0.fns);
    let c = match super::module_cli::automatic(&path, &src, parsed) {
        Some(Ok(c)) => c,
        Some(Err(code)) => return Err(code),
        None => {
            eprintln!("error: {path} needs module-aware compilation");
            return Err(1);
        }
    };
    // The build is a public asset: messages name the program's files
    // relative to its directory, not by where it was built.
    let c = match fs::canonicalize(&path).ok().and_then(|p| p.parent().map(|d| format!("{}/", d.display()))) {
        Some(prefix) if prefix.len() > 1 => c.replace(&prefix, ""),
        _ => c,
    };
    let dir = scratch_dir().map_err(|e| {
        eprintln!("error: can't create a build directory: {e}");
        1
    })?;
    let result = compile_wasm(&dir, &c);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn scratch_dir() -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let base = std::env::temp_dir();
    for _ in 0..64 {
        let dir = base.join(format!("fastc-wasm-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free build directory name"))
}

fn compile_wasm(dir: &Path, c: &str) -> Result<Vec<u8>, i32> {
    let write = |rel: String, text: &str| -> Result<(), i32> {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| { eprintln!("error: can't write {}: {e}", p.display()); 1 })?;
        }
        fs::write(&p, text).map_err(|e| { eprintln!("error: can't write {}: {e}", p.display()); 1 })
    };
    for (rel, text) in super::RUNTIME {
        write(format!("rt/{rel}"), text)?;
    }
    for (rel, text) in WASM_SHIM {
        write(format!("wasm/{rel}"), text)?;
    }
    write("app.c".into(), c)?;
    let (cc, cc_args): (String, Vec<String>) = match std::env::var("FASTC_WASM_CC") {
        Ok(cc) if !cc.is_empty() => (cc, Vec::new()),
        _ => ("clang".into(), vec!["--target=wasm32".into()]),
    };
    let ld = std::env::var("FASTC_WASM_LD").ok().filter(|l| !l.is_empty()).unwrap_or_else(|| "wasm-ld".into());
    // Paths are relative to the build directory, so the build doesn't
    // depend on where it ran (`__FILE__` reaches the runtime's messages).
    let mut sources: Vec<String> = super::RUNTIME.iter().filter(|(r, _)| r.ends_with(".c")).map(|(r, _)| format!("rt/{r}")).collect();
    sources.push("wasm/libc.c".into());
    sources.push("app.c".into());
    let endless = Some(crate::native_flags::ENDLESS_LOOPS).filter(|f| crate::native_flags::accepts(&cc, f));
    let mut objects = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        let obj = format!("{i}.o");
        // Each float operation rounds on its own, as natively.
        let mut args = cc_args.clone();
        args.extend(["-std=gnu11", "-ffp-contract=off", "-O2", "-ffreestanding", "-ffunction-sections", "-fdata-sections", "-isystem", "wasm/include", "-I", "rt/include", "-c"].map(String::from));
        args.extend(endless.map(String::from));
        args.extend([src.clone(), "-o".into(), obj.clone()]);
        run_tool(dir, &cc, &args, "compile")?;
        objects.push(obj);
    }
    let out = dir.join("app.wasm");
    // The stack sits below the data, so overflowing it traps instead of
    // overwriting memory.
    let mut args: Vec<String> = ["--no-entry", "--gc-sections", "--stack-first", "-z", "stack-size=1048576", "--strip-all"].map(String::from).to_vec();
    args.extend(objects);
    args.extend(["-o".into(), "app.wasm".into()]);
    run_tool(dir, &ld, &args, "link")?;
    match fs::metadata(&out) {
        Ok(m) if m.len() <= MAX_WASM_BYTES => fs::read(&out).map_err(|e| { eprintln!("error: can't read {}: {e}", out.display()); 1 }),
        Ok(_) => {
            eprintln!("error: the client views' WebAssembly exceeds {MAX_WASM_BYTES} bytes");
            Err(1)
        }
        Err(e) => {
            eprintln!("error: {ld} produced no WebAssembly: {e}");
            Err(1)
        }
    }
}

fn run_tool(dir: &Path, program: &str, args: &[String], what: &str) -> Result<(), i32> {
    match std::process::Command::new(program).args(args).current_dir(dir).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => {
            eprintln!("error: {program} could not {what} the client views for wasm32");
            Err(1)
        }
        Err(e) => {
            eprintln!("error: can't run {program} ({e}); client views need a C compiler and linker for wasm32, such as clang and wasm-ld, or those FASTC_WASM_CC and FASTC_WASM_LD name");
            Err(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_names_and_prefixes_are_restricted() {
        assert!(valid_prefix("/assets/") && valid_prefix("/a/b-c/"));
        for bad in ["assets/", "/assets", "//evil/", "/a/../b/", "/a b/", "/a?x/"] {
            assert!(!valid_prefix(bad), "{bad}");
        }
        assert_eq!(safe_stem(Path::new("dir/app-main.css")).as_deref(), Some("app-main"));
        assert_eq!(safe_stem(Path::new("dir/a b.css")), None);
        assert_eq!(content_hash(b"x").len(), 16);
    }

    #[test]
    fn argument_contract() {
        assert_eq!(run(&[]), 2);
        assert_eq!(run(&["facts".into()]), 2);
        assert_eq!(run(&["facts".into(), "a.fc".into(), "--select".into(), "bogus".into()]), 2);
        assert_eq!(run(&["assets".into(), "--out-dir".into(), "x".into()]), 2);
    }
}
