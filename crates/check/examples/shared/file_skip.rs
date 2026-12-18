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
    if !prog.externs.is_empty() {
        return Some("extern");
    }
    if prog.database.is_some() || !prog.predicates.is_empty() {
        return Some("database");
    }
    if prog.types.iter().any(|t| matches!(t.body, fastc_syntax::ast::TypeBody::Interface(_))) {
        return Some("interface");
    }
    if prog.fns.iter().any(|f| f.builtin.is_some()) || prog.types.iter().any(|t| t.builtin.is_some()) {
        return Some("builtin");
    }
    let a = |t: &fastc_syntax::ast::TypeDecl| {
        let x = &t.access;
        x.sealed.is_some() || x.opaque.is_some() || x.literal.is_some() || x.without.is_some() || x.layout.is_some() || x.table.is_some() || !t.json.is_empty()
    };
    if prog.types.iter().any(a) {
        return Some("clause");
    }
    None
}

/// The graph a file with an import or an export is checked as, loaded as
/// `fastc check` loads it (module_cli.rs): from the file's folder, with
/// the compiler's std, and the CLI's limits (ADR 0097 section 19). The
/// repository has no `fastc.toml`, so there are no packages. Only
/// `decls_dump.rs` loads graphs until SH4e-2 brings bodies over them.
#[allow(dead_code)]
pub fn load_graph(path: &str) -> Option<fastc_syntax::module_loader::LoadedGraph> {
    use fastc_syntax::module_graph::GraphLimits;
    use fastc_syntax::module_loader::{load, LoadLimits};
    let limits = LoadLimits { graph: GraphLimits { nodes: 256, edges: 4096, depth: 64 }, source_bytes: 8 * 1024 * 1024 };
    let entry = std::path::Path::new(path);
    let folder = entry.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    load(folder, std::path::Path::new(entry.file_name()?), limits).ok()
}

/// Why a graph is outside SH4 so far: the first module, in graph order,
/// that the file rule skips for a reason other than being a module.
#[allow(dead_code)]
pub fn graph_skip(graph: &fastc_syntax::module_loader::LoadedGraph) -> Option<&'static str> {
    graph.modules.iter().find_map(|m| skip(&m.program, 0, 0, 0))
}
