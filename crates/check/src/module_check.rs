//! First vertical slice: selective function imports, builtin and prelude types.
use super::*;
use fastc_syntax::{module_decl::{DefinitionKind, ImportSelection},
    module_loader::LoadedGraph, module_symbols};
use crate::module_indices::{ModuleIndices, visible_indices};

#[derive(Debug)]
pub struct ModuleDiagnostic {
    pub module: usize,
    pub diagnostic: Diagnostic,
}

fn error(module: usize, span: Span, message: impl Into<String>) -> Vec<ModuleDiagnostic> {
    vec![ModuleDiagnostic { module, diagnostic: Diagnostic::new(span, message) }]
}

/// Restricted initial checker API. Unsupported module features fail closed.
pub fn check_modules(graph: &LoadedGraph) -> Result<HProgram, Vec<ModuleDiagnostic>> {
    if graph.modules.is_empty() {
        return Err(error(0, Span::default(), "empty module graph"));
    }
    let tables = module_symbols::resolve(graph)
        .map_err(|e| error(e.module, e.span, e.message))?;
    for (i, m) in graph.modules.iter().enumerate() {
        if let Some(t) = m.program.types.first() {
            return Err(error(i, t.span, "user types in module graphs are not supported yet"));
        }
        for import in &m.declarations.imports {
            if matches!(&import.selection, ImportSelection::Module) {
                return Err(error(i, import.span, "use selective imports for now"));
            }
        }
    }
    let indices = ModuleIndices::new(graph, 1)
        .ok_or_else(|| error(0, Span::default(), "module index overflow"))?;
    let mut scopes = Vec::new();
    for (i, table) in tables.iter().enumerate() {
        scopes.push(visible_indices(&indices, table, DefinitionKind::Function)
            .ok_or_else(|| error(i, Span::default(), "invalid function scope"))?);
    }
    let sources: Vec<_> = graph.modules.iter().map(|m|
        SourceFile::new(m.path.to_string_lossy().into_owned(), m.source.clone())).collect();
    let files: Vec<_> = sources.iter().collect();
    let declarations: Vec<_> = graph.modules.iter().enumerate()
        .flat_map(|(m, source)| source.program.fns.iter().map(move |f| (m, f))).collect();
    let mut c = Checker {
        files: &files, diagnostic_files: Vec::new(), current_module: 0,
        sigs: Vec::new(), fn_names: declarations.iter().map(|(_, f)| f.name.clone()).collect(),
        grew: false, fn_index: HashMap::new(), type_ids: HashMap::new(),
        ctors: HashMap::new(), type_names: Vec::new(), type_drop: Vec::new(),
        type_sum: Vec::new(), types: Vec::new(), map_keys: Vec::new(), diags: Vec::new(),
    };
    let (prelude, _) = fastc_syntax::parse(PRELUDE);
    c.collect_types(&prelude);
    for &(module, f) in &declarations {
        c.current_module = module;
        c.collect_signature(f);
        let mut seen = std::collections::BTreeSet::new();
        for p in &f.params {
            if !seen.insert(&p.name) {
                c.err(p.span, format!("parameter `{}` appears twice", p.name), "");
            }
        }
    }
    let baseline = c.diags.len();
    let mut fns = loop {
        c.grew = false;
        c.diags.truncate(baseline);
        c.diagnostic_files.truncate(baseline);
        let mut fns = Vec::new();
        for (i, &(module, f)) in declarations.iter().enumerate() {
            if c.current_module != module || i == 0 {
                c.current_module = module;
                c.fn_index.clone_from(&scopes[module]);
            }
            fns.push(c.function(f, i));
        }
        if !c.grew { break fns; }
    };
    for (i, &(module, f)) in declarations.iter().enumerate() {
        c.current_module = module;
        let sig = &c.sigs[i];
        if sig.infer && sig.errs.as_ref().is_some_and(|e| e.is_empty()) {
            c.err(f.fails.as_ref().map(|x| x.span).unwrap_or(f.name_span),
                format!("`{}` never fails", f.name), "remove the `!`");
        }
    }
    c.current_module = 0;
    let main = match tables[0].local.get("main")
        .filter(|id| id.kind == DefinitionKind::Function)
        .and_then(|id| indices.index(*id)) {
        Some(i) => {
            if !c.sigs[i].params.is_empty() || c.sigs[i].ret != Ty::Unit {
                c.err(declarations[i].1.name_span, "main must take no parameters and return no value", "");
            }
            i
        }
        None => {
            c.err(Span::default(), "entry module has no main function", "");
            0
        }
    };
    if c.diags.is_empty() {
        // Unique internal names for native emission; call indices remain unchanged.
        for (i, f) in fns.iter_mut().enumerate() {
            if i != main { f.name = format!("fcmod_{i}_{}", f.name); }
        }
        match specialize::run(fns) {
            Ok(result) => return Ok(HProgram { fns: result, types: c.types, main }),
            Err(i) => {
                let (module, f) = declarations[i];
                c.current_module = module;
                c.err(f.name_span, "function specialization never ends", "");
            }
        }
    }
    let mut diagnostics: Vec<_> = c.diagnostic_files.into_iter().zip(c.diags)
        .map(|(module, diagnostic)| ModuleDiagnostic { module, diagnostic }).collect();
    diagnostics.sort_by_key(|d| (d.module, d.diagnostic.span.start));
    Err(diagnostics)
}
