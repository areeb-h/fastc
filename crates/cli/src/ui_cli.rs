//! `fastc ui`: compiler outputs for declarative views (docs/ui-design.md):
//! agent facts, generated browser code, the class inventory and a
//! content-hashed asset pipeline. Every command checks the whole program
//! first, so its output describes code that compiles.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use fastc_syntax::ui;
use fastc_syntax::SourceFile;

const USAGE: &str = "usage:
  fastc ui facts FILE [--view NAME] [--select a,b,…]
  fastc ui client FILE [-o OUT.js]
  fastc ui classes FILE [-o OUT.txt]
  fastc ui assets --out-dir DIR --url-prefix /PREFIX/ --module OUT.fc [--client FILE] [--css FILE]…

facts sections: params, state, derived, events, targets, dependencies, styles, effects, boundary";

pub(super) fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("facts") => facts(&args[1..]),
        Some("client") => single_output(&args[1..], Output::Client),
        Some("classes") => single_output(&args[1..], Output::Classes),
        Some("assets") => assets(&args[1..]),
        Some("--help") | Some("help") => {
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
    if parsed.0.views.is_empty() {
        if parsed.2.is_empty() {
            eprintln!("error: {path} declares no views");
            return Err(1);
        }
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
    let Some(file) = file else { return usage("a file is required") };
    let (_, module) = match checked_views(&file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let text = match what {
        Output::Classes => ui::facts::class_inventory(&module),
        Output::Client => match ui::client::javascript(&module) {
            Ok(Some(js)) => js,
            Ok(None) => {
                eprintln!("note: no view runs in the browser; no client code generated");
                String::new()
            }
            Err(_) => {
                eprintln!("error: browser code generation failed");
                return 1;
            }
        },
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
        match ui::client::javascript(&module) {
            Ok(Some(js)) => {
                let bytes = js.into_bytes();
                let name = format!("fastc-ui.{}.js", content_hash(&bytes));
                entries.push(("script".into(), file.clone(), format!("{prefix}{name}")));
                files.push((name, bytes));
            }
            Ok(None) => {}
            Err(_) => {
                eprintln!("error: browser code generation failed");
                return 1;
            }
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
