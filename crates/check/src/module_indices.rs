//! Bridge from resolved module identities to existing HIR index spaces.
//! No source rewriting. Prelude types occupy the initial type slots.
use fastc_syntax::{module_decl::DefinitionKind, module_loader::LoadedGraph,
    module_symbols::DefinitionId};

#[derive(Debug)]
pub(crate) struct ModuleIndices {
    functions: Vec<(usize, usize)>,
    types: Vec<(usize, usize)>,
    /// Constants (ADR 0116), numbered across modules from 0.
    constants: Vec<(usize, usize)>,
}

impl ModuleIndices {
    pub(crate) fn new(graph: &LoadedGraph, prelude_types: usize) -> Option<Self> {
        let mut functions = Vec::with_capacity(graph.modules.len());
        let mut types = Vec::with_capacity(graph.modules.len());
        let mut constants = Vec::with_capacity(graph.modules.len());
        let mut f = 0usize;
        let mut t = prelude_types;
        let mut k = 0usize;
        for module in &graph.modules {
            let nf = module.program.fns.len();
            let nt = module.program.types.len();
            let nk = module.program.consts.len();
            functions.push((f, nf));
            types.push((t, nt));
            constants.push((k, nk));
            f = f.checked_add(nf)?;
            t = t.checked_add(nt)?;
            k = k.checked_add(nk)?;
        }
        Some(Self { functions, types, constants })
    }

    pub(crate) fn index(&self, id: DefinitionId) -> Option<usize> {
        let ranges = match id.kind {
            DefinitionKind::Function => &self.functions,
            DefinitionKind::Type => &self.types,
            DefinitionKind::Constant => &self.constants,
        };
        let &(base, count) = ranges.get(id.module)?;
        if id.index >= count {
            return None;
        }
        base.checked_add(id.index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_modules_and_kind_spaces() {
        let indices = ModuleIndices {
            functions: vec![(0, 2), (2, 1)],
            types: vec![(1, 1), (2, 2)],
            constants: vec![(0, 0), (0, 0)],
        };
        let id = |module, kind, index| DefinitionId { module, kind, index };
        assert_eq!(indices.index(id(0, DefinitionKind::Function, 0)), Some(0));
        assert_eq!(indices.index(id(1, DefinitionKind::Function, 0)), Some(2));
        assert_eq!(indices.index(id(0, DefinitionKind::Type, 0)), Some(1));
        assert_eq!(indices.index(id(1, DefinitionKind::Type, 1)), Some(3));
        assert_eq!(indices.index(id(0, DefinitionKind::Type, 1)), None);
        assert_eq!(indices.index(id(2, DefinitionKind::Function, 0)), None);
    }
}

/// Materialize only names visible in a module, retaining global dense indices.
/// Qualified names and sum constructors need separate resolution.
pub(crate) fn visible_indices(
    indices: &ModuleIndices,
    scope: &fastc_syntax::module_symbols::ModuleSymbols,
    kind: DefinitionKind,
) -> Option<std::collections::HashMap<String, usize>> {
    use fastc_syntax::module_symbols::Binding;
    let mut result = std::collections::HashMap::new();
    for (name, id) in scope.local.iter().map(|(n, id)| (n, *id))
        .chain(scope.imports.iter().filter_map(|(n, binding)| match binding {
            Binding::Definition(id) => Some((n, *id)),
            Binding::Module(_) => None,
        }))
    {
        if id.kind == kind && result.insert(name.clone(), indices.index(id)?).is_some() {
            return None;
        }
    }
    Some(result)
}

#[cfg(test)]
#[test]
fn visible_indices_do_not_include_module_names_or_other_kinds() {
    use fastc_syntax::module_symbols::{Binding, ModuleSymbols};
    let indices = ModuleIndices { functions: vec![(0, 1), (1, 1)], types: vec![(1, 1), (2, 0)], constants: vec![(0, 0), (0, 0)] };
    let mut scope = ModuleSymbols::default();
    scope.local.insert("local".into(), DefinitionId { module: 0, kind: DefinitionKind::Function, index: 0 });
    scope.local.insert("Record".into(), DefinitionId { module: 0, kind: DefinitionKind::Type, index: 0 });
    scope.imports.insert("remote".into(), Binding::Definition(DefinitionId { module: 1, kind: DefinitionKind::Function, index: 0 }));
    scope.imports.insert("other".into(), Binding::Module(1));
    let names = visible_indices(&indices, &scope, DefinitionKind::Function).unwrap();
    assert_eq!(names.len(), 2);
    assert_eq!(names.get("local"), Some(&0));
    assert_eq!(names.get("remote"), Some(&1));
    assert!(!names.contains_key("other"));
    assert!(!names.contains_key("Record"));
}


/// Stable nominal declaration identity within a canonical source tree.
/// Paths are exact platform bytes; this is not a relocatable package identity.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NominalIdentity {
    PreludeInvalidUtf8,
    Source { path: Vec<u8>, name: String },
}

/// Dense HIR type index to declaration identity. Layout is deliberately
/// separate: identical identities do not imply compatible representations.
pub fn nominal_identities(graph: &LoadedGraph) -> Vec<NominalIdentity> {
    let mut result = vec![NominalIdentity::PreludeInvalidUtf8];
    for module in &graph.modules {
        for ty in &module.program.types {
            result.push(NominalIdentity::Source {
                path: module.path.as_os_str().as_encoded_bytes().to_vec(),
                name: ty.name.clone(),
            });
        }
    }
    result
}
