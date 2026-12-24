//! Declaration-level resolution. Expression and type checking are separate.
use crate::{ast::TypeBody, diag::Span, module_decl::{DefinitionKind, ImportSelection},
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
    /// Functions sharing a name, every one of them, the first being the
    /// one in `local`. The checker requires different first-parameter
    /// types (ADR 0058, section 4a).
    pub overloads: BTreeMap<String, Vec<DefinitionId>>,
    pub exports: BTreeMap<String, DefinitionId>,
    pub imports: BTreeMap<String, Binding>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolveError {
    pub module: usize,
    pub span: Span,
    pub message: String,
    pub help: Option<String>,
}

/// The functions every program has. No definition or import may take
/// their names (ADR 0041).
pub const BUILTIN_FUNCTIONS: [&str; 3] = ["print", "eprint", "panic"];

pub fn resolve(graph: &LoadedGraph) -> Result<Vec<ModuleSymbols>, ResolveError> {
    let mut tables = Vec::with_capacity(graph.modules.len());
    for (module, m) in graph.modules.iter().enumerate() {
        let mut table = ModuleSymbols::default();
        let err = |span, message| ResolveError { module, span, message, help: None };
        let definitions = m.program.fns.iter().enumerate()
            .map(|(index, f)| (&f.name, f.name_span, DefinitionKind::Function, index))
            .chain(m.program.types.iter().enumerate()
                .map(|(index, t)| (&t.name, t.name_span, DefinitionKind::Type, index)))
            .chain(m.program.consts.iter().enumerate()
                .map(|(index, c)| (&c.name, c.name_span, DefinitionKind::Constant, index)));
        for (name, span, kind, index) in definitions {
            let id = DefinitionId { module, kind, index };
            match table.local.get(name) {
                None => {
                    table.local.insert(name.clone(), id);
                }
                Some(&first) if first.kind == DefinitionKind::Function && kind == DefinitionKind::Function => {
                    table.overloads.entry(name.clone()).or_insert_with(|| vec![first]).push(id);
                }
                Some(_) => {
                    return Err(ResolveError { help: Some("rename one of them".into()),
                        ..err(span, format!("`{name}` is defined twice")) });
                }
            }
        }
        let mut exported: BTreeMap<&str, usize> = BTreeMap::new();
        for export in &m.declarations.exports {
            let Some(&id) = table.local.get(&export.name) else {
                return Err(err(export.span, format!("`{}` is exported but not defined", export.name)));
            };
            let count = exported.entry(export.name.as_str()).or_insert(0);
            *count += 1;
            let shared = table.overloads.get(&export.name).map_or(1, Vec::len);
            if id.kind != export.kind || *count > shared {
                return Err(err(export.span, format!("`{}` is exported twice", export.name)));
            }
            table.exports.insert(export.name.clone(), id);
        }
        for (name, members) in &table.overloads {
            let count = exported.get(name.as_str()).copied().unwrap_or(0);
            if count != 0 && count != members.len() {
                let span = m.declarations.exports.iter().find(|e| e.name == *name).map(|e| e.span).unwrap_or_default();
                return Err(ResolveError { help: Some(format!("functions sharing a name are exported together: export every `{name}`, or none")),
                    ..err(span, format!("only some of the functions named `{name}` are exported")) });
            }
        }
        tables.push(table);
    }
    for (module, m) in graph.modules.iter().enumerate() {
        let err = |span, message, help: Option<String>| ResolveError { module, span, message, help };
        if m.dependencies.len() != m.declarations.imports.len() {
            return Err(err(Span::default(), "invalid import graph".into(), None));
        }
        let mut origins = BTreeMap::new();
        for (import, &target) in m.declarations.imports.iter().zip(&m.dependencies) {
            let Some(target_table) = tables.get(target) else {
                return Err(err(import.span, "invalid import target".into(), None));
            };
            let bindings = match &import.selection {
                ImportSelection::Module => {
                    let span = import.alias.as_ref().map_or(import.span, |(_, s)| *s);
                    vec![(import.module_name(), span, Binding::Module(target), import.alias.is_some())]
                }
                ImportSelection::Names(names) => {
                    let mut bindings = Vec::with_capacity(names.len());
                    for name in names {
                        let Some(&id) = target_table.exports.get(&name.name) else {
                            let (message, help) = not_importable(graph, target, target_table, &import.path.qualified(), &name.name);
                            return Err(err(name.span, message, help));
                        };
                        bindings.push((name.bound().to_owned(), name.bound_span(), Binding::Definition(id), name.alias.is_some()));
                    }
                    bindings
                }
            };
            let table = &mut tables[module];
            for (name, span, binding, aliased) in bindings {
                let from = import.path.qualified();
                if BUILTIN_FUNCTIONS.contains(&name.as_str()) {
                    let help = if aliased { "choose another name after `as`".to_owned() } else { format!("rename `{name}` in {}", from.replace('.', "/") + ".fc") };
                    return Err(err(span, format!("this import would hide the builtin `{name}`"), Some(help)));
                }
                if table.local.contains_key(&name) {
                    return Err(err(span, format!("`{name}` is imported from {from} but also defined here"),
                        Some("rename the definition, import it under another name with `as`, or import the module whole and write the qualified name".into())));
                }
                if let Some(earlier) = origins.get(&name) {
                    return Err(err(span, format!("`{name}` is imported from both {earlier} and {from}"),
                        Some("import one of them under another name with `as`, or import one of the modules whole and write the qualified name".into())));
                }
                // One module, or one export, under two names (ADR 0116).
                if let Some((earlier, _)) = table.imports.iter().find(|(_, b)| **b == binding) {
                    let (what, help) = match binding {
                        Binding::Module(_) => (format!("{from} is already imported whole"), "import a module whole once, under one name"),
                        Binding::Definition(_) => (format!("this export of {from} is already imported"), "import each name once, under one name"),
                    };
                    return Err(err(span, format!("{what}, as `{earlier}`"), Some(help.into())));
                }
                origins.insert(name.clone(), from);
                table.imports.insert(name, binding);
            }
        }
    }
    Ok(tables)
}

/// Why `name` can't be imported from `path`, and what to write instead.
fn not_importable(graph: &LoadedGraph, target: usize, table: &ModuleSymbols, path: &str, name: &str)
    -> (String, Option<String>) {
    let file = crate::packages::source_name(path, &graph.modules[target].path);
    for t in &graph.modules[target].program.types {
        let TypeBody::Sum(variants) = &t.body else { continue };
        if variants.iter().any(|v| v.name == name) {
            let help = if table.exports.contains_key(&t.name) {
                format!("import its type, which brings its variants: `import {path}.{{{}}}`", t.name)
            } else {
                format!("export `{}` from {file}, then import it", t.name)
            };
            return (format!("`{name}` is a variant of `{}`, so it can't be imported by itself", t.name), Some(help));
        }
    }
    if table.local.contains_key(name) {
        return (format!("`{name}` is in {path} but isn't exported"), Some(format!("write `export` before it in {file}")));
    }
    // ADR 0083 Revision 4 moved what every engine shares into std.sql.
    if path == "std.sqlite" && MOVED_TO_SQL.contains(&name) {
        return (format!("std.sqlite has no `{name}`: it is std.sql's, shared by every database engine"),
            Some(format!("import it from std.sql: `import std.sql.{{{name}}}`")));
    }
    (format!("{path} has no `{name}`"), None)
}

/// What std.sqlite exported before std.sql held it (ADR 0083 Revision 4).
const MOVED_TO_SQL: [&str; 6] = ["Sql", "SqlError", "Value", "trusted", "contains", "retryable"];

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
    let relative = crate::std_library::module_key(canonical_root, &module.path)?;
    let name = match id.kind {
        DefinitionKind::Function => &module.program.fns.get(id.index)?.name,
        DefinitionKind::Type => &module.program.types.get(id.index)?.name,
        DefinitionKind::Constant => &module.program.consts.get(id.index)?.name,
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
            root: "/project".into(),
        };
        let b = LoadedGraph {
            modules: vec![make("/project/math.fc", "fn other() -> int = 0\nexport fn square(n: int) -> int = n * n"),
                make("/project/main.fc", "fn main() {}")],
            order: vec![0, 1],
            root: "/project".into(),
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
