//! Declaration-level resolution. Expression and type checking are separate.
use crate::{diag::Span, module_decl::{DefinitionKind, ImportSelection},
    module_loader::LoadedGraph};
use std::collections::BTreeMap;

/// Graph-local identity, not a persistent package or revision identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefinitionId {
    pub module: usize,
    pub kind: DefinitionKind,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    Definition(DefinitionId),
    Module(usize),
}

#[derive(Debug, Default)]
pub struct ModuleSymbols {
    pub local: BTreeMap<String, DefinitionId>,
    pub exports: BTreeMap<String, DefinitionId>,
    pub imports: BTreeMap<String, Binding>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolveError {
    pub module: usize,
    pub span: Span,
    pub message: String,
}

pub fn resolve(graph: &LoadedGraph) -> Result<Vec<ModuleSymbols>, ResolveError> {
    let mut tables = Vec::with_capacity(graph.modules.len());
    for (module, m) in graph.modules.iter().enumerate() {
        let mut table = ModuleSymbols::default();
        let err = |span, message| ResolveError { module, span, message };
        let definitions = m.program.fns.iter().enumerate()
            .map(|(index, f)| (&f.name, f.name_span, DefinitionKind::Function, index))
            .chain(m.program.types.iter().enumerate()
                .map(|(index, t)| (&t.name, t.name_span, DefinitionKind::Type, index)));
        for (name, span, kind, index) in definitions {
            if table.local.insert(name.clone(), DefinitionId { module, kind, index }).is_some() {
                return Err(err(span, format!("duplicate definition: {name}")));
            }
        }
        for export in &m.declarations.exports {
            let Some(&id) = table.local.get(&export.name) else {
                return Err(err(export.span, format!("unknown export: {}", export.name)));
            };
            if id.kind != export.kind || table.exports.insert(export.name.clone(), id).is_some() {
                return Err(err(export.span, format!("invalid or duplicate export: {}", export.name)));
            }
        }
        tables.push(table);
    }
    for (module, m) in graph.modules.iter().enumerate() {
        let err = |span, message| ResolveError { module, span, message };
        if m.dependencies.len() != m.declarations.imports.len() {
            return Err(err(Span::default(), "invalid import graph".into()));
        }
        for (import, &target) in m.declarations.imports.iter().zip(&m.dependencies) {
            let Some(target_table) = tables.get(target) else {
                return Err(err(import.span, "invalid import target".into()));
            };
            let bindings = match &import.selection {
                ImportSelection::Module => {
                    let path = import.path.qualified();
                    let name = path.rsplit('.').next().unwrap_or(&path).to_owned();
                    vec![(name, import.span, Binding::Module(target))]
                }
                ImportSelection::Names(names) => {
                    let mut bindings = Vec::with_capacity(names.len());
                    for name in names {
                        let Some(&id) = target_table.exports.get(&name.name) else {
                            return Err(err(name.span, format!("not exported by {}: {}",
                                import.path.qualified(), name.name)));
                        };
                        bindings.push((name.name.clone(), name.span, Binding::Definition(id)));
                    }
                    bindings
                }
            };
            let table = &mut tables[module];
            for (name, span, binding) in bindings {
                if table.local.contains_key(&name) || table.imports.contains_key(&name) {
                    return Err(err(span, format!("conflicting import binding: {name}")));
                }
                table.imports.insert(name, binding);
            }
        }
    }
    Ok(tables)
}
