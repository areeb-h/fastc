//! Local source graph loader for a trusted, stable project filesystem.
//! Canonicalization is not a sandbox against concurrent filesystem mutation.
use crate::{ast::Program, diag::{Diagnostic, Span}, module_decl::ModuleDeclarations,
    module_graph::{dependency_order, GraphError, GraphLimits}, parser::parse_module};
use std::{collections::BTreeMap, fs::{self, File}, io::{self, Read}, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug)]
pub struct LoadLimits {
    pub graph: GraphLimits,
    pub source_bytes: usize,
}

#[derive(Debug)]
pub enum LoadError {
    Io { path: PathBuf, error: io::Error },
    OutsideRoot(PathBuf),
    NotFile(PathBuf),
    Budget,
    Syntax { path: PathBuf, source: String, diagnostics: Vec<Diagnostic> },
    Import { path: PathBuf, span: Span, cause: Box<LoadError> },
    Graph(GraphError),
}

pub struct LoadedModule {
    pub path: PathBuf,
    pub source: String,
    pub program: Program,
    pub declarations: ModuleDeclarations,
    /// One target per import declaration, in source order.
    pub dependencies: Vec<usize>,
}

pub struct LoadedGraph {
    pub modules: Vec<LoadedModule>,
    pub order: Vec<usize>,
}

fn canonical(path: &Path) -> Result<PathBuf, LoadError> {
    fs::canonicalize(path).map_err(|error| LoadError::Io { path: path.into(), error })
}

fn read_module(path: PathBuf, remaining: &mut usize, overlays: &BTreeMap<PathBuf, String>) -> Result<LoadedModule, LoadError> {
    if let Some(source) = overlays.get(&path) {
        *remaining = remaining.checked_sub(source.len()).ok_or(LoadError::Budget)?;
        if source.len() >= u32::MAX as usize { return Err(LoadError::Budget); }
        return parse_source(path, source.clone());
    }
    let io_error = |error| LoadError::Io { path: path.clone(), error };
    if !fs::metadata(&path).map_err(io_error)?.is_file() {
        return Err(LoadError::NotFile(path));
    }
    let file = File::open(&path).map_err(io_error)?;
    let cap = remaining.saturating_add(1).min(u32::MAX as usize);
    let mut bytes = Vec::new();
    file.take(cap as u64).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len() > *remaining || bytes.len() == u32::MAX as usize {
        return Err(LoadError::Budget);
    }
    *remaining -= bytes.len();
    let source = String::from_utf8(bytes).map_err(|e| io_error(io::Error::new(io::ErrorKind::InvalidData, e)))?;
    parse_source(path, source)
}

fn parse_source(path: PathBuf, source: String) -> Result<LoadedModule, LoadError> {
    let (program, declarations, diagnostics) = parse_module(&source);
    if !diagnostics.is_empty() {
        return Err(LoadError::Syntax { path, source, diagnostics });
    }
    Ok(LoadedModule { path, source, program, declarations, dependencies: Vec::new() })
}

/// Entry is relative to root (or an absolute path inside it). Index zero is entry.
/// No package lookup, external fetch, or user code execution.
pub fn load(root: &Path, entry: &Path, limits: LoadLimits) -> Result<LoadedGraph, LoadError> {
    load_inner(root, entry, limits, None, &BTreeMap::new())
}

/// Reuse the exact entry snapshot already read and parsed by the caller.
pub fn load_parsed(root: &Path, entry: &Path, limits: LoadLimits,
    source: String, program: Program, declarations: ModuleDeclarations,
) -> Result<LoadedGraph, LoadError> {
    load_inner(root, entry, limits, Some((source, program, declarations)), &BTreeMap::new())
}

/// Capture a graph using an immutable set of editor source overrides.
 /// Paths are root-relative or absolute inside the canonical root.
 /// The caller must keep the project filesystem stable during capture.
pub fn load_overlays(root: &Path, entry: &Path, limits: LoadLimits,
    sources: &BTreeMap<PathBuf, String>) -> Result<LoadedGraph, LoadError> {
    let root = canonical(root)?;
    if sources.len() > limits.graph.nodes { return Err(LoadError::Budget); }
    let mut remaining = limits.source_bytes;
    let mut overlays = BTreeMap::new();
    for (path, source) in sources {
        remaining = remaining.checked_sub(source.len()).ok_or(LoadError::Budget)?;
        let path = resolve_source(&root, path, true)?;
        if overlays.insert(path, source.clone()).is_some() {
            return Err(LoadError::Budget);
        }
    }
    load_inner(&root, entry, limits, None, &overlays)
}

pub fn resolve_source(root: &Path, entry: &Path, allow_missing: bool) -> Result<PathBuf, LoadError> {
    let requested = root.join(entry);
    let entry = match canonical(&requested) {
        Ok(path) => path,
        Err(LoadError::Io { error, .. }) if allow_missing && error.kind() == io::ErrorKind::NotFound => {
            // Only a genuinely absent entry may use an in-memory snapshot.
            // A dangling symlink must not bypass canonical containment.
            match fs::symlink_metadata(&requested) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(LoadError::Io { path: requested, error }),
            }
            let parent = requested.parent().ok_or_else(|| LoadError::OutsideRoot(requested.clone()))?;
            let name = requested.file_name().ok_or_else(|| LoadError::OutsideRoot(requested.clone()))?;
            canonical(parent)?.join(name)
        }
        Err(error) => return Err(error),
    };
    if !entry.starts_with(root) {
        return Err(LoadError::OutsideRoot(entry));
    }
    if entry.exists() && !entry.is_file() {
        return Err(LoadError::NotFile(entry));
    }
    Ok(entry)
}

fn load_inner(root: &Path, entry: &Path, limits: LoadLimits,
    parsed: Option<(String, Program, ModuleDeclarations)>,
    overlays: &BTreeMap<PathBuf, String>,
) -> Result<LoadedGraph, LoadError> {
    let root = canonical(root)?;
    let entry = resolve_source(&root, entry, parsed.is_some() || !overlays.is_empty())?;
    if limits.graph.nodes == 0 {
        return Err(LoadError::Budget);
    }
    let mut remaining = limits.source_bytes;
    let mut edge_budget = limits.graph.edges;
    let mut ids = BTreeMap::new();
    ids.insert(entry.clone(), 0usize);
    let first = if let Some((source, program, declarations)) = parsed {
        remaining = remaining.checked_sub(source.len()).ok_or(LoadError::Budget)?;
        if source.len() >= u32::MAX as usize { return Err(LoadError::Budget); }
        LoadedModule { path: entry, source, program, declarations, dependencies: Vec::new() }
    } else {
        read_module(entry, &mut remaining, overlays)?
    };
    let mut modules = vec![first];
    let mut index = 0;
    while index < modules.len() {
        let count = modules[index].declarations.imports.len();
        edge_budget = edge_budget.checked_sub(count).ok_or(LoadError::Budget)?;
        for i in 0..count {
            let import = &modules[index].declarations.imports[i];
            let relative = import.path.relative_file();
            let span = import.span;
            let importer = modules[index].path.clone();
            let target = (|| {
                let path = resolve_source(&root, &relative, !overlays.is_empty())?;
                if !path.starts_with(&root) {
                    return Err(LoadError::OutsideRoot(path));
                }
                if let Some(&id) = ids.get(&path) {
                    return Ok(id);
                }
                if modules.len() >= limits.graph.nodes {
                    return Err(LoadError::Budget);
                }
                let id = modules.len();
                modules.push(read_module(path.clone(), &mut remaining, overlays)?);
                ids.insert(path, id);
                Ok(id)
            })().map_err(|cause| LoadError::Import { path: importer, span, cause: Box::new(cause) })?;
            modules[index].dependencies.push(target);
        }
        index += 1;
    }
    let edges: Vec<_> = modules.iter().map(|m| m.dependencies.clone()).collect();
    let order = dependency_order(&edges, limits.graph).map_err(LoadError::Graph)?;
    Ok(LoadedGraph { modules, order })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            loop {
                let path = std::env::temp_dir().join(format!("fastc-modules-{}-{}",
                    std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("fixture: {e}"),
                }
            }
        }
        fn write(&self, name: &str, source: &str) {
            fs::write(self.0.join(name), source).unwrap();
        }
        fn load(&self, limits: LoadLimits) -> Result<LoadedGraph, LoadError> {
            load(&self.0, Path::new("main.fc"), limits)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    const LIMITS: LoadLimits = LoadLimits {
        graph: GraphLimits { nodes: 8, edges: 16, depth: 8 },
        source_bytes: 4096,
    };

    #[test]
    fn unsaved_entry_resolves_existing_imports() {
        let f = Fixture::new();
        f.write("helper.fc", "export fn value() -> int = 1\n");
        let source = "import helper\n";
        let (program, declarations, diagnostics) = parse_module(source);
        assert!(diagnostics.is_empty());
        let graph = load_parsed(&f.0, Path::new("new.fc"), LIMITS,
            source.into(), program, declarations).unwrap();
        assert_eq!(graph.modules.len(), 2);
        assert_eq!(graph.modules[0].dependencies, vec![1]);
        assert!(!f.0.join("new.fc").exists());
    }

    #[test]
    fn overlays_capture_multiple_sources_without_writes() {
        let f = Fixture::new();
        f.write("main.fc", "import missing\n");
        f.write("helper.fc", "export fn value() -> int = 1\n");
        let sources = BTreeMap::from([
            (PathBuf::from("main.fc"), "import helper\nimport fresh\n".into()),
            (PathBuf::from("helper.fc"), "export fn value() -> int = 2\n".into()),
            (PathBuf::from("fresh.fc"), "export fn other() -> int = 3\n".into()),
        ]);
        let graph = load_overlays(&f.0, Path::new("main.fc"), LIMITS, &sources).unwrap();
        assert_eq!(graph.modules.len(), 3);
        assert_eq!(graph.modules[1].source, sources[Path::new("helper.fc")]);
        assert_eq!(graph.modules[2].source, sources[Path::new("fresh.fc")]);
        assert_eq!(fs::read_to_string(f.0.join("main.fc")).unwrap(), "import missing\n");
        assert!(!f.0.join("fresh.fc").exists());
        let identity = encode_graph_snapshot(&graph, &canonical(&f.0).unwrap()).unwrap();
        let mut changed = sources.clone();
        changed.insert("helper.fc".into(), "export fn value() -> int = 4\n".into());
        let next = load_overlays(&f.0, Path::new("main.fc"), LIMITS, &changed).unwrap();
        assert_ne!(Some(identity), encode_graph_snapshot(&next, &canonical(&f.0).unwrap()));
        assert_eq!(graph.modules[1].source, sources[Path::new("helper.fc")]);
    }

    #[test]
    fn overlays_enforce_budget_and_containment() {
        let f = Fixture::new();
        let outside = Fixture::new();
        let sources = BTreeMap::from([(outside.0.join("new.fc"), String::new())]);
        assert!(matches!(load_overlays(&f.0, Path::new("main.fc"), LIMITS, &sources),
            Err(LoadError::OutsideRoot(_))));
        let sources = BTreeMap::from([(PathBuf::from("main.fc"), " ".repeat(4097))]);
        assert!(matches!(load_overlays(&f.0, Path::new("main.fc"), LIMITS, &sources),
            Err(LoadError::Budget)));
    }

    #[test]
    fn diamond_loads_shared_source_once() {
        let f = Fixture::new();
        f.write("main.fc", "import a\nimport b\nfn main() {}\n");
        f.write("a.fc", "import common\n");
        f.write("b.fc", "import common\n");
        f.write("common.fc", "export fn value() -> int = 1\n");
        let g = f.load(LIMITS).unwrap();
        assert_eq!(g.modules.len(), 4);
        assert_eq!(g.modules[1].dependencies, vec![3]);
        assert_eq!(g.modules[2].dependencies, vec![3]);
        assert_eq!(g.order, vec![3, 1, 2, 0]);
    }

    #[test]
    fn cycle_and_missing_import_fail() {
        let f = Fixture::new();
        f.write("main.fc", "import a\n");
        assert!(matches!(f.load(LIMITS), Err(LoadError::Import { .. })));
        f.write("a.fc", "import main\n");
        assert!(matches!(f.load(LIMITS), Err(LoadError::Graph(GraphError::Cycle(_)))));
    }

    #[test]
    fn source_and_node_limits_fail_closed() {
        let f = Fixture::new();
        f.write("main.fc", "import a\n");
        f.write("a.fc", "");
        assert!(matches!(f.load(LoadLimits { source_bytes: 1, ..LIMITS }), Err(LoadError::Budget)));
        assert!(matches!(f.load(LoadLimits { graph: GraphLimits { nodes: 1, ..LIMITS.graph }, ..LIMITS }),
            Err(LoadError::Import { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape() {
        let f = Fixture::new();
        let outside = Fixture::new();
        outside.write("secret.fc", "");
        f.write("main.fc", "import secret\n");
        std::os::unix::fs::symlink(outside.0.join("secret.fc"), f.0.join("secret.fc")).unwrap();
        match f.load(LIMITS) {
            Err(LoadError::Import { cause, .. }) => assert!(matches!(*cause, LoadError::OutsideRoot(_))),
            _ => panic!("expected containment error"),
        }
    }
}


/// Compare exact source snapshots by stable root-relative path, independent
/// of graph discovery order. Roots must be canonical.
pub fn changed_sources(previous: &LoadedGraph, previous_root: &Path,
    current: &LoadedGraph, current_root: &Path) -> Vec<bool> {
    let old: BTreeMap<_, _> = previous.modules.iter().filter_map(|m|
        m.path.strip_prefix(previous_root).ok().map(|p| (p, m))
    ).collect();
    current.modules.iter().map(|m| {
        m.path.strip_prefix(current_root).ok()
            .and_then(|p| old.get(p))
            .is_none_or(|prior| {
                prior.source != m.source ||
                    prior.dependencies.len() != m.dependencies.len() ||
                    prior.dependencies.iter().zip(&m.dependencies).any(|(&a, &b)| {
                        let old_path = previous.modules.get(a)
                            .and_then(|d| d.path.strip_prefix(previous_root).ok());
                        let new_path = current.modules.get(b)
                            .and_then(|d| d.path.strip_prefix(current_root).ok());
                        old_path.is_none() || old_path != new_path
                    })
            })
    }).collect()
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    fn graph(entries: &[(&str, &str)]) -> LoadedGraph {
        LoadedGraph {
            modules: entries.iter().map(|(path, source)| {
                let (program, declarations, diagnostics) = parse_module(source);
                assert!(diagnostics.is_empty());
                LoadedModule { path: PathBuf::from(path), source: (*source).into(),
                    program, declarations, dependencies: Vec::new() }
            }).collect(),
            order: (0..entries.len()).collect(),
        }
    }

    #[test]
    fn compilation_identity_binds_entry_and_environment() {
        let g = graph(&[("/root/a.fc", ""), ("/root/b.fc", "")]);
        let root = Path::new("/root");
        let a = Path::new("/root/a.fc");
        let b = Path::new("/root/b.fc");
        let baseline = encode_compilation_identity(&g, root, a, b"debug");
        assert!(baseline.is_some());
        assert_ne!(baseline, encode_compilation_identity(&g, root, b, b"debug"));
        assert_ne!(baseline, encode_compilation_identity(&g, root, a, b"release"));
        assert!(encode_compilation_identity(&g, root, Path::new("/root/c.fc"), b"debug").is_none());
    }

    #[test]
    fn encoded_snapshot_is_stable_and_sensitive_to_changes() {
        let old = graph(&[("/old/a.fc", ""), ("/old/b.fc", "")]);
        let mut new = graph(&[("/new/b.fc", ""), ("/new/a.fc", "")]);
        let identity = encode_graph_snapshot(&old, Path::new("/old")).unwrap();
        assert_eq!(Some(identity.clone()), encode_graph_snapshot(&new, Path::new("/new")));
        new.modules[0].dependencies = vec![1];
        assert_ne!(Some(identity.clone()), encode_graph_snapshot(&new, Path::new("/new")));
        new.modules[0].dependencies.clear();
        new.modules[0].source.push('\n');
        assert_ne!(Some(identity), encode_graph_snapshot(&new, Path::new("/new")));
    }

    #[test]
    fn snapshot_is_order_independent_and_rejects_invalid_edges() {
        let mut old = graph(&[("/old/a.fc", ""), ("/old/b.fc", "")]);
        let mut new = graph(&[("/new/b.fc", ""), ("/new/a.fc", "")]);
        old.modules[0].dependencies = vec![1];
        new.modules[1].dependencies = vec![0];
        assert_eq!(graph_snapshot(&old, Path::new("/old")),
            graph_snapshot(&new, Path::new("/new")));
        new.modules[1].dependencies = vec![2];
        assert!(graph_snapshot(&new, Path::new("/new")).is_none());
    }

    #[test]
    fn resolved_dependency_changes_invalidate_unchanged_source() {
        let mut old = graph(&[("/old/a.fc", ""), ("/old/b.fc", ""), ("/old/c.fc", "")]);
        let mut new = graph(&[("/new/a.fc", ""), ("/new/c.fc", ""), ("/new/b.fc", "")]);
        old.modules[0].dependencies = vec![1];
        new.modules[0].dependencies = vec![2];
        assert_eq!(changed_sources(&old, Path::new("/old"), &new, Path::new("/new")),
            vec![false; 3]);
        new.modules[0].dependencies = vec![1];
        assert_eq!(changed_sources(&old, Path::new("/old"), &new, Path::new("/new")),
            vec![true, false, false]);
    }

    #[test]
    fn source_identity_survives_relocation_and_reordering() {
        let old = graph(&[("/old/a.fc", ""), ("/old/b.fc", "")]);
        let new = graph(&[("/new/b.fc", ""), ("/new/a.fc", "\n"), ("/new/c.fc", "")]);
        assert_eq!(changed_sources(&old, Path::new("/old"), &new, Path::new("/new")),
            vec![false, true, true]);
    }
}


/// Exact, deterministic module snapshot, independent of discovery order.
/// No hash collision assumptions; not yet a serialized artifact format.
#[derive(Debug, PartialEq, Eq)]
pub struct ModuleSnapshot<'a> {
    pub source: &'a str,
    pub dependencies: Vec<&'a Path>,
}

pub fn graph_snapshot<'a>(graph: &'a LoadedGraph, root: &Path)
    -> Option<BTreeMap<&'a Path, ModuleSnapshot<'a>>> {
    let mut result = BTreeMap::new();
    for module in &graph.modules {
        let path = module.path.strip_prefix(root).ok()?;
        let dependencies = module.dependencies.iter().map(|&id|
            graph.modules.get(id)?.path.strip_prefix(root).ok()
        ).collect::<Option<Vec<_>>>()?;
        if result.insert(path, ModuleSnapshot {
            source: &module.source, dependencies,
        }).is_some() {
            return None;
        }
    }
    Some(result)
}


/// Versioned, length-delimited exact identity for a loaded graph.
/// Non-UTF-8 paths conservatively disable this encoding. This is not yet
/// an artifact cache key: compiler and environment identity must be added.
pub fn encode_graph_snapshot(graph: &LoadedGraph, root: &Path) -> Option<Vec<u8>> {
    fn field(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    let snapshot = graph_snapshot(graph, root)?;
    let mut out = b"FASTC-GRAPH\x01".to_vec();
    out.extend_from_slice(&(snapshot.len() as u64).to_le_bytes());
    for (path, module) in snapshot {
        field(&mut out, path.to_str()?.as_bytes());
        field(&mut out, module.source.as_bytes());
        out.extend_from_slice(&(module.dependencies.len() as u64).to_le_bytes());
        for dependency in module.dependencies {
            field(&mut out, dependency.to_str()?.as_bytes());
        }
    }
    Some(out)
}


/// Bind an explicit entry and caller-supplied compilation environment to
/// the exact graph identity. The caller must supply a complete environment
/// manifest before this can authorize artifact reuse.
pub fn encode_compilation_identity(graph: &LoadedGraph, root: &Path,
    entry: &Path, environment: &[u8]) -> Option<Vec<u8>> {
    let relative = entry.strip_prefix(root).ok()?;
    if !graph.modules.iter().any(|m| m.path == entry) {
        return None;
    }
    let graph_bytes = encode_graph_snapshot(graph, root)?;
    let mut out = b"FASTC-COMPILATION\x01".to_vec();
    for bytes in [relative.to_str()?.as_bytes(), environment, graph_bytes.as_slice()] {
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    Some(out)
}
