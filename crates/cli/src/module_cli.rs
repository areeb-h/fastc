//! Explicit experimental entry point; existing check JSON contracts are unchanged.
use std::path::Path;
use fastc_syntax::{SourceFile, module_graph::GraphLimits,
    module_loader::{load, LoadLimits, LoadError}};

const LIMITS: LoadLimits = LoadLimits {
    graph: GraphLimits { nodes: 256, edges: 4096, depth: 64 },
    source_bytes: 8 * 1024 * 1024,
};

pub(super) fn check(args: &[String]) -> i32 {
    let [root, entry] = args else {
        eprintln!("usage: fastc check-modules <root> <entry>");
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
        Ok(_) => 0,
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
