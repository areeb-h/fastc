//! Self-hosting reference dump for the C generator (ADR 0097), in the
//! form `compiler/drivers/emit_dump.fc` prints for the port written in
//! Fastc. `scripts/self-host-emit.sh` compares the two. Not a public
//! command.
//!
//! For each file named: `== PATH`, then `skip REASON` for a file or a
//! function outside the port so far (`bodies_dump.rs`'s rules), or the
//! checker's diagnostics, each with its module (0 for one file), or the C.
//! A program without `main` is checked as a library.

#[path = "../../check/examples/bodies_dump.rs"]
#[allow(dead_code)]
mod bodies_dump;

use bodies_dump::file_skip;
use fastc_check::hir::HProgram;
use fastc_syntax::parser::parse_module;
use fastc_syntax::{Diagnostic, SourceFile};

fn shown(checked: Result<HProgram, Vec<(usize, Diagnostic)>>, src: &str, modules: &[String]) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('\n', "\\n");
    match checked {
        Ok(prog) => {
            // Each declared function's file, by its name in the program.
            let paths = modules.iter().enumerate().map(|(i, path)| (prog.fns[i].name.clone(), path.clone())).collect();
            fastc_emit_c::selfhost::program(&prog, src, &paths)
        }
        Err(diags) => {
            let mut lines: Vec<String> = diags.iter().map(|(m, d)| format!("diag {m} {} {} {} | {}\n", d.span.start, d.span.end,
                esc(&d.message), esc(d.help.as_deref().unwrap_or("")))).collect();
            // What the passes refuse of two copies of one function is
            // reported twice here; the port reports an error once.
            lines.dedup();
            lines.concat()
        }
    }
}

/// `skip fn`, when a function is outside the port.
fn checked(skipped: &[String], src: &str, modules: &[String], check: impl FnOnce() -> Result<HProgram, Vec<(usize, Diagnostic)>>) -> String {
    if skipped.iter().any(|why| !why.is_empty()) { "skip fn\n".to_string() } else { shown(check(), src, modules) }
}

fn dump(path: &str, std: &[fastc_syntax::std_library::StdSource]) -> String {
    let Ok(src) = std::fs::read_to_string(path) else { return "skip unreadable\n".to_string() };
    let (prog, decls, diags) = parse_module(&src);
    let has_main = prog.fns.iter().any(|f| f.name == "main");
    if diags.is_empty() && prog.views.is_empty() && decls.imports.len() + decls.exports.len() > 0 {
        let Some(g) = file_skip::load_graph(path, std) else { return "skip load\n".to_string() };
        if let Some(why) = file_skip::graph_skip(&g) {
            return format!("skip {why}\n");
        }
        let modules: Vec<String> = g.modules.iter().flat_map(|m| m.program.fns.iter().map(|_| m.path.to_string_lossy().into_owned())).collect();
        return checked(&bodies_dump::graph_reasons(&g), "<module graph>", &modules, || {
            let made = if has_main { fastc_check::check_modules(&g) } else { fastc_check::check_modules_for_symbols(&g) };
            made.map_err(|ds| ds.into_iter().map(|d| (d.module, d.diagnostic)).collect())
        });
    }
    if let Some(why) = file_skip::skip(&prog, decls.imports.len(), decls.exports.len(), diags.len()) {
        return format!("skip {why}\n");
    }
    checked(&bodies_dump::file_reasons(&prog), path, &[], || {
        let file = SourceFile::new(path.to_string(), src.clone());
        fastc_check::selfhost::program(&prog, &file, has_main).map_err(|ds| ds.into_iter().map(|d| (0, d)).collect())
    })
}

fn main() {
    let (std, files) = file_skip::std_and_files(std::env::args().skip(1).collect());
    for path in files {
        print!("== {path}\n{}", dump(&path, &std));
    }
}
