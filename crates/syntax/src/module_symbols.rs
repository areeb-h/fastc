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

/// Lookup only module-level names. The checker must resolve lexical locals first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookupError {
    InvalidModule,
    UnknownName,
    NotModule,
    NotExported,
    WrongKind,
}

pub fn lookup(
    tables: &[ModuleSymbols],
    module: usize,
    qualifier: Option<&str>,
    name: &str,
    kind: DefinitionKind,
) -> Result<DefinitionId, LookupError> {
    let scope = tables.get(module).ok_or(LookupError::InvalidModule)?;
    let id = if let Some(alias) = qualifier {
        let target = match scope.imports.get(alias) {
            Some(Binding::Module(target)) => *target,
            Some(Binding::Definition(_)) => return Err(LookupError::NotModule),
            None if scope.local.contains_key(alias) => return Err(LookupError::NotModule),
            None => return Err(LookupError::UnknownName),
        };
        *tables.get(target).ok_or(LookupError::InvalidModule)?
            .exports.get(name).ok_or(LookupError::NotExported)?
    } else if let Some(id) = scope.local.get(name) {
        *id
    } else {
        match scope.imports.get(name) {
            Some(Binding::Definition(id)) => *id,
            Some(Binding::Module(_)) => return Err(LookupError::WrongKind),
            None => return Err(LookupError::UnknownName),
        }
    };
    if id.kind != kind {
        return Err(LookupError::WrongKind);
    }
    Ok(id)
}

/// Project-relative identity independent of graph traversal and declaration order.
/// This is not a content fingerprint or a globally unique package identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StableDefinitionKey {
    pub module: std::path::PathBuf,
    pub kind: DefinitionKind,
    pub name: String,
}

pub fn stable_definition_key(
    canonical_root: &std::path::Path,
    graph: &LoadedGraph,
    id: DefinitionId,
) -> Option<StableDefinitionKey> {
    let module = graph.modules.get(id.module)?;
    let relative = module.path.strip_prefix(canonical_root).ok()?;
    let name = match id.kind {
        DefinitionKind::Function => &module.program.fns.get(id.index)?.name,
        DefinitionKind::Type => &module.program.types.get(id.index)?.name,
    };
    Some(StableDefinitionKey {
        module: relative.to_path_buf(),
        kind: id.kind,
        name: name.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_keys_survive_graph_and_declaration_reordering() {
        use crate::{module_loader::LoadedModule, parser::parse_module};
        use std::path::Path;
        let make = |path: &str, source: &str| {
            let (program, declarations, diagnostics) = parse_module(source);
            assert!(diagnostics.is_empty());
            LoadedModule {
                path: path.into(), source: source.into(), program, declarations,
                dependencies: Vec::new(),
            }
        };
        let a = LoadedGraph {
            modules: vec![make("/project/main.fc", "fn main() {}"),
                make("/project/math.fc", "export fn square(n: int) -> int = n * n")],
            order: vec![1, 0],
        };
        let b = LoadedGraph {
            modules: vec![make("/project/math.fc", "fn other() -> int = 0\nexport fn square(n: int) -> int = n * n"),
                make("/project/main.fc", "fn main() {}")],
            order: vec![0, 1],
        };
        let key = |g: &LoadedGraph, module, index| stable_definition_key(
            Path::new("/project"), g, DefinitionId { module, index, kind: DefinitionKind::Function });
        assert_eq!(key(&a, 1, 0), key(&b, 0, 1));
        assert_eq!(key(&a, 1, 0).unwrap().module, Path::new("math.fc"));
        assert_eq!(key(&a, 1, 0).unwrap().name, "square");
        assert!(key(&a, 1, 9).is_none());
        assert!(key(&a, 9, 0).is_none());
    }

    #[test]
    fn lookup_preserves_identity_and_visibility() {
        let mut a = ModuleSymbols::default();
        let mut b = ModuleSymbols::default();
        let mut c = ModuleSymbols::default();
        let local = DefinitionId { module: 0, kind: DefinitionKind::Type, index: 0 };
        let remote = DefinitionId { module: 1, kind: DefinitionKind::Type, index: 0 };
        let private = DefinitionId { module: 1, kind: DefinitionKind::Function, index: 0 };
        let transitive = DefinitionId { module: 2, kind: DefinitionKind::Type, index: 0 };
        a.local.insert("Account".into(), local);
        a.imports.insert("bank".into(), Binding::Module(1));
        a.imports.insert("OtherAccount".into(), Binding::Definition(remote));
        b.local.insert("Account".into(), remote);
        b.exports.insert("Account".into(), remote);
        b.local.insert("secret".into(), private);
        b.imports.insert("Hidden".into(), Binding::Definition(transitive));
        c.exports.insert("Hidden".into(), transitive);
        let tables = vec![a, b, c];
        let ty = DefinitionKind::Type;
        assert_eq!(lookup(&tables, 0, None, "Account", ty), Ok(local));
        assert_eq!(lookup(&tables, 0, Some("bank"), "Account", ty), Ok(remote));
        assert_eq!(lookup(&tables, 0, None, "OtherAccount", ty), Ok(remote));
        assert_eq!(lookup(&tables, 0, Some("bank"), "secret", DefinitionKind::Function),
            Err(LookupError::NotExported));
        assert_eq!(lookup(&tables, 0, Some("bank"), "Hidden", ty), Err(LookupError::NotExported));
        assert_eq!(lookup(&tables, 0, None, "Hidden", ty), Err(LookupError::UnknownName));
        assert_eq!(lookup(&tables, 0, Some("OtherAccount"), "Account", ty), Err(LookupError::NotModule));
        assert_eq!(lookup(&tables, 0, Some("bank"), "Account", DefinitionKind::Function),
            Err(LookupError::WrongKind));
    }
}
