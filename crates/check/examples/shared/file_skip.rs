//! The rule by which the checker's self-hosting dumps skip a whole file
//! (ADR 0097 section 5), shared by `decls_dump.rs` and `bodies_dump.rs`.

use fastc_syntax::ast::Program;

/// Why a file is outside SH4a, checked in this order.
pub fn skip(prog: &Program, imports: usize, exports: usize, diagnostics: usize) -> Option<&'static str> {
    if !prog.views.is_empty() {
        return Some("view");
    }
    if imports + exports > 0 {
        return Some("module");
    }
    if diagnostics > 0 {
        return Some("syntax");
    }
    if prog.database.is_some() || !prog.predicates.is_empty() {
        return Some("database");
    }
    // Constants (ADR 0116) are outside SH4 so far.
    if !prog.consts.is_empty() {
        return Some("constant");
    }
    // Operator constraints (ADR 0120) are interfaces the compiler declares,
    // outside SH4 so far like the declared ones.
    let operator = |ps: &[fastc_syntax::ast::TypeParam]| ps.iter().flat_map(|p| &p.bounds)
        .any(|(b, _)| ["Add", "Sub", "Mul", "Div", "Rem", "Neg"].contains(&b.as_str()));
    if prog.fns.iter().any(|f| operator(&f.generics)) || prog.types.iter().any(|t| operator(&t.generics)) {
        return Some("operator");
    }
    let a = |t: &fastc_syntax::ast::TypeDecl| {
        let x = &t.access;
        x.layout.is_some() || x.table.is_some()
    };
    if prog.types.iter().any(a) {
        return Some("clause");
    }
    None
}

/// The graph a file with an import or an export is checked as, loaded as
/// `fastc check` loads it (module_cli.rs): from the file's folder, with
/// the compiler's std, and the CLI's limits (ADR 0097 section 19). The
/// repository has no `fastc.toml`, so there are no packages.
#[allow(dead_code)]
pub fn load_graph(path: &str, std: &[fastc_syntax::std_library::StdSource]) -> Option<fastc_syntax::module_loader::LoadedGraph> {
    use fastc_syntax::module_graph::GraphLimits;
    use fastc_syntax::module_loader::{load_with_std, LoadLimits};
    let limits = LoadLimits { graph: GraphLimits { nodes: 256, edges: 4096, depth: 64 }, source_bytes: 8 * 1024 * 1024 };
    let entry = std::path::Path::new(path);
    let folder = entry.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    load_with_std(folder, std::path::Path::new(entry.file_name()?), limits, std).ok()
}

/// The std sources the files named after `--std` hold, up to `--`, or
/// the embedded ones (ADR 0097 section 24: a fixture std reaches the
/// refusals of a std module that disagrees with the compiler). The
/// files named after them are returned too.
#[allow(dead_code)]
pub fn std_and_files(args: Vec<String>) -> (Vec<fastc_syntax::std_library::StdSource>, Vec<String>) {
    let Some(end) = args.iter().position(|a| a == "--").filter(|_| args.first().is_some_and(|a| a == "--std")) else {
        return (fastc_syntax::std_library::STD_SOURCES.to_vec(), args);
    };
    let std = args[1..end].iter().map(|path| {
        let name = std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let source = std::fs::read_to_string(path).unwrap_or_default();
        (&*Box::leak(name.into_boxed_str()), &*Box::leak(source.into_boxed_str()))
    }).collect();
    (std, args[end + 1..].to_vec())
}

/// Why a graph is outside SH4 so far: the first module, in graph order,
/// that is std.memory or that the file rule skips for a reason other
/// than being a module.
#[allow(dead_code)]
pub fn graph_skip(graph: &fastc_syntax::module_loader::LoadedGraph) -> Option<&'static str> {
    graph.modules.iter().find_map(|m| {
        // std.memory's blocks wait for SH4f's sixth step (ADR 0097 section 25).
        let memory = fastc_syntax::std_library::is_std(&m.path) && m.path.file_stem().is_some_and(|s| s == "memory");
        if memory { Some("memory") } else { skip(&m.program, 0, 0, 0) }
    })
}
