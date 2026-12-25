//! `fastc symbols` over a module file or a whole project
//! (docs/next-batches.md 6.9): each module's own declarations, checked
//! with the modules it imports, in `fastc.symbols.v1`'s members.
use crate::module_cli::ParsedEntry;
use super::{failure, fits_budget, leave_properties, projection_scoped, quote, revision, tests_json, Scope};
use fastc_syntax::SourceFile;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// At most this many `.fc` files are read from a project, and folders
/// this deep: a project is source a tool was pointed at, bounded as any.
const MAX_FILES: usize = 4096;
const MAX_DEPTH: usize = 32;

/// The members (`"functions":…,"tests":[…]`, no braces) of the file at
/// `path`, checked with what it imports; its diagnostics (JSON objects,
/// one per diagnostic, as `check --json-v1` writes them) when it, or a
/// module it imports, doesn't check. `tests` is its `tests_json`, taken
/// from the whole file: `parsed` may already be without its properties.
pub(super) fn module_members(path: &str, src: &str, mut parsed: ParsedEntry, tests: &str, include_locals: bool, selected: Option<&str>) -> Result<String, Vec<String>> {
    let tests = if selected.is_some() { "" } else { tests };
    leave_properties(&mut parsed);
    if !parsed.2.is_empty() {
        return Err(items(&SourceFile::new(path, src), &parsed.2));
    }
    let members = |body: String| body[body.find(",\"functions\"").map_or(1, |i| i + 1)..body.len() - 1].to_string();
    if !crate::has_modules(&parsed) {
        // No imports or exports: a standalone file, its types after the
        // ones every program has.
        let sf = SourceFile::new(path, src);
        let mut program = parsed.0;
        fastc_syntax::testing::include(&mut program);
        let p = fastc_check::check(&program, &sf).map_err(|d| items(&sf, &d))?;
        let prelude = fastc_check::prelude_type_count();
        let scope = Scope { fn_names: p.fns.iter().map(|f| Some(f.name.clone())).collect(), types: (0..p.types.len()).map(|i| i >= prelude).collect() };
        return Ok(members(projection_scoped(&p, include_locals, tests, selected, false, BTreeSet::new(), Some(&scope))));
    }
    let unreadable = || vec![SourceFile::new(path, src).diagnostic_json(&fastc_syntax::Diagnostic::new(Default::default(), "the file's folder can't be read"))];
    let graph = match crate::module_cli::automatic_graph(path, src, parsed).ok_or_else(unreadable)? {
        Ok(graph) => graph,
        Err(error) => return Err(match error.located() {
            Some((path, source, diagnostics)) => items(&SourceFile::new(path.to_string_lossy(), &source), &diagnostics),
            None => vec![SourceFile::new(path, src).diagnostic_json(&fastc_syntax::Diagnostic::new(Default::default(), error.to_string()))],
        }),
    };
    let p = fastc_check::check_modules_for_symbols(&graph).map_err(|errors| {
        let files: Vec<_> = graph.modules.iter().map(|m| SourceFile::new(m.path.to_string_lossy(), &m.source)).collect();
        errors.iter().map(|e| files[e.module].diagnostic_json(&e.diagnostic)).collect::<Vec<_>>()
    })?;
    // The entry is module 0: its functions come first, by declaration.
    let (fn_modules, type_modules) = fastc_check::declared_modules(&graph);
    let names = graph.modules[0].program.fns.iter().map(|f| f.name.clone());
    let fn_names = fn_modules.iter().zip(names.map(Some).chain(std::iter::repeat(None))).map(|(&m, n)| n.filter(|_| m == 0)).collect();
    let scope = Scope { fn_names, types: type_modules.iter().map(|m| *m == Some(0)).collect() };
    Ok(members(projection_scoped(&p, include_locals, tests, selected, false, BTreeSet::new(), Some(&scope))))
}

fn items(sf: &SourceFile, diagnostics: &[fastc_syntax::Diagnostic]) -> Vec<String> {
    diagnostics.iter().map(|d| sf.diagnostic_json(d)).collect()
}

/// The `.fc` files under `root`, relative to it and sorted, skipping
/// hidden folders, `target` and links; `None` past the bounds.
fn project_files(root: &Path) -> Option<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![(PathBuf::new(), 0usize)];
    while let Some((dir, depth)) = pending.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(root.join(&dir)).ok()?.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name();
            let Some(text) = name.to_str() else { continue };
            let Ok(kind) = entry.file_type() else { continue };
            let relative = dir.join(&name);
            if kind.is_dir() && !text.starts_with('.') && text != "target" {
                if depth + 1 > MAX_DEPTH {
                    return None;
                }
                pending.push((relative, depth + 1));
            } else if kind.is_file() && text.ends_with(".fc") {
                found.push(relative);
                if found.len() > MAX_FILES {
                    return None;
                }
            }
        }
    }
    found.sort();
    Some(found)
}

/// `fastc symbols DIR --json` or `fastc symbols DIR/fastc.toml --json`:
/// every module of the project, by its module path.
pub(super) fn run_project(target: &Path, include_locals: bool, selected: Option<&str>, budget: Option<usize>) -> i32 {
    let root = if target.is_dir() { target.to_path_buf() } else { target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf() };
    if !target.is_dir() && !target.is_file() {
        failure("io_error", "FC_SOURCE_READ_FAILED");
        return 3;
    }
    let Some(files) = project_files(&root) else {
        failure("invocation_error", "FC_SYMBOLS_PROJECT_TOO_LARGE");
        return 2;
    };
    let mut modules = Vec::new();
    let mut diagnostics: Vec<String> = Vec::new();
    for relative in files {
        let path = root.join(&relative);
        let shown = path.to_string_lossy().into_owned();
        let Ok(src) = crate::read_bounded_source(&path) else {
            failure("io_error", "FC_SOURCE_READ_FAILED");
            return 3;
        };
        let module = relative.with_extension("").components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join(".");
        let file = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        let parsed = fastc_syntax::parser::parse_module(&src);
        let tests = tests_json(&src, &parsed.0);
        match module_members(&shown, &src, parsed, &tests, include_locals, selected) {
            Ok(members) => modules.push(format!("{{\"module\":{},\"file\":{},\"revision\":{},{members}}}", quote(&module), quote(&file), quote(&revision(&src)))),
            Err(found) => {
                for d in found {
                    if !diagnostics.contains(&d) {
                        diagnostics.push(d);
                    }
                }
            }
        }
    }
    let status = if diagnostics.is_empty() { "ok" } else { "source_error" };
    let diagnostics = if diagnostics.is_empty() { String::new() } else { format!(",\"diagnostics\":[{}]", diagnostics.join(",")) };
    let response = format!("{{\"schema\":\"fastc.symbols.v1\",\"status\":{},\"project\":{},\"modules\":[{}]{diagnostics}}}",
        quote(status), quote(&root.to_string_lossy()), modules.join(","));
    if !fits_budget(&response, budget) {
        eprintln!("error: semantic context exceeds byte budget");
        return 2;
    }
    println!("{response}");
    i32::from(status != "ok")
}
