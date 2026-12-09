//! Explicit experimental entry point; existing check JSON contracts are unchanged.
use std::path::Path;
use fastc_syntax::{SourceFile, module_graph::GraphLimits,
    module_loader::{load, LoadLimits, LoadError}};

const LIMITS: LoadLimits = LoadLimits {
    graph: GraphLimits { nodes: 256, edges: 4096, depth: 64 },
    source_bytes: 8 * 1024 * 1024,
};

pub(super) fn check(args: &[String]) -> i32 {
    command(args, false)
}

pub(super) fn explain(args: &[String]) -> i32 {
    command(args, true)
}

fn command(args: &[String], emit: bool) -> i32 {
    let [root, entry] = args else {
        eprintln!("usage: fastc {} <root> <entry>", if emit { "explain-modules" } else { "check-modules" });
        return 2;
    };
    let graph = match load(Path::new(root), Path::new(entry), LIMITS) {
        Ok(graph) => graph,
        Err(error) => {
            report_load(&error);
            return 1;
        }
    };
    match fastc_check::check_modules(&graph) {
        Ok(prog) => {
            if emit {
                // Until HIR carries per-statement file identities, use an explicit
                // synthetic source label rather than misattribute imported code.
                print!("{}", fastc_emit_c::emit_with_options(&prog, "<module graph>", super::emit_options()));
            }
            0
        },
        Err(diagnostics) => {
            for d in diagnostics.iter().take(30) {
                if let Some(m) = graph.modules.get(d.module) {
                    let sf = SourceFile::new(m.path.to_string_lossy().into_owned(), m.source.clone());
                    eprintln!("{}", sf.render(&d.diagnostic));
                } else {
                    eprintln!("error: {}", d.diagnostic.message);
                }
            }
            if diagnostics.len() > 30 {
                eprintln!("… and {} more errors", diagnostics.len() - 30);
            }
            1
        }
    }
}

fn report_load(mut error: &LoadError) {
    loop {
        match error {
            LoadError::Import { path, span, cause } => {
                eprintln!("import in {} at byte {}", path.display(), span.start);
                error = cause.as_ref();
            }
            other => {
                eprintln!("module load failed: {other:?}");
                break;
            }
        }
    }
}
