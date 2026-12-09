//! Bridge from resolved module identities to existing HIR index spaces.
//! No source rewriting. Prelude types occupy the initial type slots.
use fastc_syntax::{module_decl::DefinitionKind, module_loader::LoadedGraph,
    module_symbols::DefinitionId};

#[derive(Debug)]
pub(crate) struct ModuleIndices {
    functions: Vec<(usize, usize)>,
    types: Vec<(usize, usize)>,
}

impl ModuleIndices {
    pub(crate) fn new(graph: &LoadedGraph, prelude_types: usize) -> Option<Self> {
        let mut functions = Vec::with_capacity(graph.modules.len());
        let mut types = Vec::with_capacity(graph.modules.len());
        let mut f = 0usize;
        let mut t = prelude_types;
        for module in &graph.modules {
            let nf = module.program.fns.len();
            let nt = module.program.types.len();
            functions.push((f, nf));
            types.push((t, nt));
            f = f.checked_add(nf)?;
            t = t.checked_add(nt)?;
        }
        Some(Self { functions, types })
    }

    pub(crate) fn index(&self, id: DefinitionId) -> Option<usize> {
        let ranges = match id.kind {
            DefinitionKind::Function => &self.functions,
            DefinitionKind::Type => &self.types,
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
