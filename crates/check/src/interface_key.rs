//! Experimental semantic interface encoding. Not a native artifact cache key.
use crate::{hir::*, nominal_identities, function_exports, NominalIdentity};
use crate::effects::ExecutionEffects;
use fastc_syntax::module_loader::LoadedGraph;
use std::collections::BTreeSet;

struct Encoder<'a> {
    bytes: Vec<u8>,
    program: &'a HProgram,
    identities: &'a [NominalIdentity],
    seen: BTreeSet<usize>,
}

impl Encoder<'_> {
    fn number(&mut self, n: usize) { self.bytes.extend_from_slice(&(n as u64).to_le_bytes()); }
    fn blob(&mut self, b: &[u8]) { self.number(b.len()); self.bytes.extend_from_slice(b); }
    fn tag(&mut self, b: u8) { self.bytes.push(b); }
    fn types(&mut self, ts: &[Ty]) -> Option<()> {
        self.number(ts.len());
        for t in ts { self.ty(t)?; }
        Some(())
    }
    fn ty(&mut self, t: &Ty) -> Option<()> {
        match t {
            Ty::Int => self.tag(b'i'),
            Ty::Float => self.tag(b'f'),
            Ty::Bool => self.tag(b'b'),
            Ty::Str => self.tag(b's'),
            Ty::Unit => self.tag(b'u'),
            Ty::Decimal(d) => { self.tag(b'd'); self.number(d.digits as usize); self.number(d.scale as usize); }
            Ty::Fixed(w) => { self.tag(b'w'); self.blob(w.name().as_bytes()); }
            Ty::Array(e) => { self.tag(b'a'); self.ty(e)?; }
            Ty::Opt(e) => { self.tag(b'o'); self.ty(e)?; }
            Ty::Block(e) => { self.tag(b'k'); self.ty(e)?; }
            Ty::Map(k, v) => { self.tag(b'm'); self.ty(k)?; self.ty(v)?; }
            Ty::Tuple(ts) => { self.tag(b't'); self.types(ts)?; }
            Ty::Errs(ts) => { self.tag(b'e'); self.types(ts)?; }
            Ty::Fail(ok, es) => { self.tag(b'x'); self.ty(ok)?; self.types(es)?; }
            Ty::Handle(h) => { self.tag(b'h'); self.blob(h.name.as_bytes()); }
            Ty::Record(r) | Ty::Sum(r) => {
                self.tag(if matches!(t, Ty::Record(_)) { b'r' } else { b'v' });
                match self.identities.get(r.id)?.clone() {
                    NominalIdentity::PreludeInvalidUtf8 => self.tag(0),
                    NominalIdentity::Source { path, name } => {
                        self.tag(1); self.blob(&path); self.blob(name.as_bytes());
                    }
                }
                self.tag(u8::from(r.drop));
                let fresh = self.seen.insert(r.id);
                self.tag(u8::from(fresh));
                if fresh {
                    let layout = self.program.types.get(r.id)?.clone();
                    self.tag(u8::from(layout.sum));
                    self.tag(u8::from(layout.drop));
                    self.number(layout.variants.len());
                    for v in &layout.variants {
                        self.blob(v.name.as_bytes());
                        self.number(v.fields.len());
                        for (name, ty) in &v.fields {
                            self.blob(name.as_bytes()); self.ty(ty)?;
                        }
                    }
                }
            }
            Ty::Fn(..) | Ty::Param(_) | Ty::Error => return None,
        }
        Some(())
    }
}

/// Exact bytes, not a hash. Preserves ordered error tags and field order.
/// Graph and HIR must originate from the same successful module check.
pub fn function_interface_key(graph: &LoadedGraph, program: &HProgram, module: usize,
    seeds: &[ExecutionEffects]) -> Option<Vec<u8>> {
    let exports = function_exports(graph, program, module, seeds)?;
    let identities = nominal_identities(graph);
    encode_interface(graph, program, module, &identities, exports)
}

/// Extract all interfaces with one symbol resolution and execution analysis.
pub fn function_interface_keys(graph: &LoadedGraph, program: &HProgram,
    seeds: &[ExecutionEffects]) -> Option<Vec<Option<Vec<u8>>>> {
    let exports = crate::module_check::all_function_exports(graph, program, seeds)?;
    let identities = nominal_identities(graph);
    if identities.len() != program.types.len() { return None; }
    Some(exports.into_iter().enumerate().map(|(module, exports)|
        encode_interface(graph, program, module, &identities, exports?)).collect())
}

fn encode_interface(graph: &LoadedGraph, program: &HProgram, module: usize,
    identities: &[NominalIdentity], exports: Vec<crate::FunctionExport>) -> Option<Vec<u8>> {
    if identities.len() != program.types.len() { return None; }
    let mut e = Encoder { bytes: b"fastc-function-interface-v1".to_vec(), program,
        identities, seen: BTreeSet::new() };
    e.blob(graph.modules.get(module)?.path.as_os_str().as_encoded_bytes());
    e.number(exports.len());
    for f in exports {
        e.blob(f.name.as_bytes());
        e.types(&f.params)?;
        e.ty(&f.ret)?;
        e.tag(u8::from(f.errors.is_some()));
        if let Some(errors) = f.errors { e.types(&errors)?; }
        e.tag(u8::from(f.execution.may_suspend));
        e.tag(u8::from(f.execution.may_block));
    }
    // Every constant of the module, exported or not (a use holds its
    // value, so changing it changes the modules that read it).
    let consts: Vec<_> = program.constants.iter().filter(|k| k.module == module).collect();
    e.number(consts.len());
    for k in consts {
        e.blob(k.name.as_bytes());
        e.ty(&k.ty)?;
        e.blob(format!("{:?}", k.value).as_bytes());
    }
    Some(e.bytes)
}


/// Advisory invalidation after two successful whole-graph checks.
/// Unknown interfaces propagate conservatively, even for unchanged source.
/// This does not authorize skipping checking or native artifact verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticChange {
    pub source_changed: bool,
    pub interface_changed: bool,
    pub affected: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn semantic_changes(
    previous: &LoadedGraph, old: &HProgram, old_seeds: &[ExecutionEffects],
    current: &LoadedGraph, new: &HProgram, new_seeds: &[ExecutionEffects],
    limits: fastc_syntax::module_graph::GraphLimits,
) -> Option<Vec<SemanticChange>> {
    let a = SemanticSnapshot::capture(previous, old, old_seeds, limits)?;
    let b = SemanticSnapshot::capture(current, new, new_seeds, limits)?;
    a.compare(&b, limits)
}

/// Owned, graph-independent advisory facts. Not a checked HIR cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticSnapshot {
    modules: Vec<SnapshotModule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SnapshotModule {
    path: Vec<u8>,
    source: String,
    dependencies: Vec<Vec<u8>>,
    interface: Option<Vec<u8>>,
}

impl SemanticSnapshot {
    pub fn capture(graph: &LoadedGraph, program: &HProgram, seeds: &[ExecutionEffects],
        limits: fastc_syntax::module_graph::GraphLimits) -> Option<Self> {
        let edges: Vec<_> = graph.modules.iter().map(|m| m.dependencies.clone()).collect();
        fastc_syntax::module_graph::dependency_order(&edges, limits).ok()?;
        let keys = function_interface_keys(graph, program, seeds)?;
        let paths: Vec<_> = graph.modules.iter().map(|m| m.path.as_os_str().as_encoded_bytes().to_vec()).collect();
        if paths.iter().collect::<BTreeSet<_>>().len() != paths.len() { return None; }
        Some(Self { modules: graph.modules.iter().zip(keys).enumerate().map(|(i, (m, interface))|
            SnapshotModule { path: paths[i].clone(), source: m.source.clone(),
                dependencies: m.dependencies.iter().map(|&d| paths[d].clone()).collect(), interface }
        ).collect() })
    }

    /// Versioned advisory format. The caller supplies the maximum byte budget.
    pub fn encode(&self, max_bytes: usize) -> Option<Vec<u8>> {
        fn blob(out: &mut Vec<u8>, b: &[u8], max: usize) -> Option<()> {
            if out.len().checked_add(8)?.checked_add(b.len())? > max { return None; }
            out.extend_from_slice(&(b.len() as u64).to_le_bytes());
            out.extend_from_slice(b);
            Some(())
        }
        let mut out = b"FCSNAP01".to_vec();
        blob(&mut out, &(self.modules.len() as u64).to_le_bytes(), max_bytes)?;
        for m in &self.modules {
            blob(&mut out, &m.path, max_bytes)?;
            blob(&mut out, m.source.as_bytes(), max_bytes)?;
            blob(&mut out, &(m.dependencies.len() as u64).to_le_bytes(), max_bytes)?;
            for d in &m.dependencies { blob(&mut out, d, max_bytes)?; }
            match &m.interface {
                Some(key) => { blob(&mut out, &[1], max_bytes)?; blob(&mut out, key, max_bytes)?; }
                None => blob(&mut out, &[0], max_bytes)?,
            }
        }
        Some(out)
    }

    /// Reject malformed, oversized, cyclic and trailing input.
    /// Decoded facts remain advisory and cannot authorize compiler reuse.
    pub fn decode(bytes: &[u8], max_bytes: usize,
        limits: fastc_syntax::module_graph::GraphLimits) -> Option<Self> {
        fn blob<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
            let (head, rest) = input.split_at_checked(8)?;
            let n = usize::try_from(u64::from_le_bytes(head.try_into().ok()?)).ok()?;
            let (value, tail) = rest.split_at_checked(n)?;
            *input = tail;
            Some(value)
        }
        fn count(input: &mut &[u8]) -> Option<usize> {
            usize::try_from(u64::from_le_bytes(blob(input)?.try_into().ok()?)).ok()
        }
        if bytes.len() > max_bytes { return None; }
        let mut input = bytes.strip_prefix(b"FCSNAP01")?;
        let n = count(&mut input)?;
        if n > limits.nodes { return None; }
        let mut modules = Vec::new();
        let mut total_edges = 0usize;
        for _ in 0..n {
            let path = blob(&mut input)?.to_vec();
            let source = String::from_utf8(blob(&mut input)?.to_vec()).ok()?;
            let edges = count(&mut input)?;
            total_edges = total_edges.checked_add(edges)?;
            if total_edges > limits.edges { return None; }
            let mut dependencies = Vec::new();
            for _ in 0..edges { dependencies.push(blob(&mut input)?.to_vec()); }
            let interface = match blob(&mut input)? {
                [0] => None,
                [1] => Some(blob(&mut input)?.to_vec()),
                _ => return None,
            };
            modules.push(SnapshotModule { path, source, dependencies, interface });
        }
        if !input.is_empty() { return None; }
        let snapshot = Self { modules };
        snapshot.compare(&snapshot, limits)?;
        Some(snapshot)
    }

    /// Results follow the current snapshot's module order.
    pub fn compare(&self, current: &Self, limits: fastc_syntax::module_graph::GraphLimits)
        -> Option<Vec<SemanticChange>> {
        use std::collections::BTreeMap;
        use fastc_syntax::module_graph::{dependency_order, affected_modules};
        let index = |s: &Self| -> Option<BTreeMap<Vec<u8>, usize>> {
            let map: BTreeMap<_, _> = s.modules.iter().enumerate().map(|(i,m)| (m.path.clone(),i)).collect();
            (map.len() == s.modules.len()).then_some(map)
        };
        let old_index = index(self)?;
        let new_index = index(current)?;
        let edges = |s: &Self, map: &BTreeMap<Vec<u8>, usize>| -> Option<Vec<Vec<usize>>> {
            s.modules.iter().map(|m| m.dependencies.iter().map(|d| map.get(d).copied()).collect()).collect()
        };
        dependency_order(&edges(self, &old_index)?, limits).ok()?;
        let current_edges = edges(current, &new_index)?;
        let mut changes: Vec<_> = current.modules.iter().map(|m| {
            let (source_changed, interface_changed) = if let Some(&j) = old_index.get(&m.path) {
                let prior = &self.modules[j];
                let same_edges = prior.dependencies == m.dependencies;
                (prior.source != m.source || !same_edges,
                    !same_edges || !matches!((&prior.interface, &m.interface), (Some(a), Some(b)) if a == b))
            } else { (true, true) };
            SemanticChange { source_changed, interface_changed, affected: false }
        }).collect();
        let seeds: Vec<_> = changes.iter().map(|c| c.interface_changed).collect();
        let affected = affected_modules(&current_edges, &seeds, limits).ok()?;
        for (c, dependent) in changes.iter_mut().zip(affected) {
            c.affected = c.source_changed || dependent;
        }
        Some(changes)
    }
}


#[cfg(test)]
mod change_tests {
    use super::*;
    use fastc_syntax::module_loader::LoadedModule;
    use fastc_syntax::module_graph::GraphLimits;
    fn graph(body: &str) -> LoadedGraph {
        let modules = [
            ("main.fc", "import data\nfn main() { print(data.value()) }\n", vec![1]),
            ("data.fc", body, vec![]),
        ].into_iter().map(|(path, source, dependencies)| {
            let (program, declarations, diagnostics) = fastc_syntax::parser::parse_module(source);
            assert!(diagnostics.is_empty());
            LoadedModule { path: path.into(), source: source.into(), program, declarations, dependencies }
        }).collect();
        LoadedGraph { modules, order: vec![1, 0], root: std::path::PathBuf::new() }
    }
    fn compare(a: &LoadedGraph, b: &LoadedGraph) -> Vec<SemanticChange> {
        let old = crate::check_modules(a).unwrap();
        let new = crate::check_modules(b).unwrap();
        semantic_changes(a, &old, &vec![ExecutionEffects::default(); old.fns.len()],
            b, &new, &vec![ExecutionEffects::default(); new.fns.len()],
            GraphLimits { nodes: 8, edges: 16, depth: 8 }).unwrap()
    }
    #[test]
    fn snapshot_codec_roundtrip_and_rejects_bad_input() {
        let g = graph("export fn value() -> int = 42\n");
        let p = crate::check_modules(&g).unwrap();
        let limits = GraphLimits { nodes: 8, edges: 16, depth: 8 };
        let snapshot = SemanticSnapshot::capture(&g, &p,
            &vec![ExecutionEffects::default(); p.fns.len()], limits).unwrap();
        let bytes = snapshot.encode(65536).unwrap();
        assert_eq!(SemanticSnapshot::decode(&bytes, 65536, limits), Some(snapshot.clone()));
        assert!(snapshot.encode(bytes.len() - 1).is_none());
        assert!(SemanticSnapshot::decode(&bytes, bytes.len() - 1, limits).is_none());
        for n in 0..bytes.len() {
            assert!(SemanticSnapshot::decode(&bytes[..n], 65536, limits).is_none());
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(SemanticSnapshot::decode(&trailing, 65536, limits).is_none());
        let mut bad = bytes;
        bad[0] = 0;
        assert!(SemanticSnapshot::decode(&bad, 65536, limits).is_none());
        let mut cyclic = snapshot;
        let entry = cyclic.modules[0].path.clone();
        cyclic.modules[1].dependencies.push(entry);
        let bytes = cyclic.encode(65536).unwrap();
        assert!(SemanticSnapshot::decode(&bytes, 65536, limits).is_none());
    }
    #[test]
    fn snapshots_compare_without_live_graphs() {
        let capture = |body| {
            let g = graph(body);
            let p = crate::check_modules(&g).unwrap();
            SemanticSnapshot::capture(&g, &p, &vec![ExecutionEffects::default(); p.fns.len()],
                GraphLimits { nodes: 8, edges: 16, depth: 8 }).unwrap()
        };
        let a = capture("export fn value() -> int = 42\n");
        let mut b = capture("export fn value() -> int = 43\n");
        b.modules.reverse();
        let changes = a.compare(&b, GraphLimits { nodes: 8, edges: 16, depth: 8 }).unwrap();
        assert!(changes[0].affected && !changes[0].interface_changed);
        assert!(!changes[1].affected);
    }
    #[test]
    fn batched_keys_match_individual_keys() {
        for body in [
            "export fn value() -> int = 42\n",
            "export fn value() -> int = 42\nexport fn apply(x: int, f: fn(int) -> int) -> int = f(x)\n",
        ] {
            let g = graph(body);
            let p = crate::check_modules(&g).unwrap();
            let seeds = vec![ExecutionEffects::default(); p.fns.len()];
            let batch = function_interface_keys(&g, &p, &seeds).unwrap();
            let individual: Vec<_> = (0..g.modules.len())
                .map(|i| function_interface_key(&g, &p, i, &seeds)).collect();
            assert_eq!(batch, individual);
        }
    }
    #[test]
    fn private_edit_does_not_propagate() {
        let a = graph("export fn value() -> int = 42\n");
        let b = graph("export fn value() -> int = 43\n");
        let changes = compare(&a, &b);
        assert!(!changes[0].affected);
        assert!(changes[1].source_changed && changes[1].affected);
        assert!(!changes[1].interface_changed);
    }
    #[test]
    fn execution_contract_change_propagates() {
        let a = graph("export fn value() -> int = 42\n");
        let b = graph("export fn value() -> int {\n print(1)\n return 42\n}\n");
        let changes = compare(&a, &b);
        assert!(changes[0].affected && !changes[0].source_changed);
        assert!(changes[1].interface_changed);
    }
    #[test]
    fn unsupported_generic_interface_is_conservative() {
        let a = graph("export fn value() -> int = 42\nexport fn apply(x: int, f: fn(int) -> int) -> int = f(x)\n");
        let changes = compare(&a, &a);
        assert!(changes.iter().all(|c| c.affected && !c.source_changed));
    }
}
