//! Shared semantic capture for future editor and agent adapters.
//! Capture assumes a trusted, stable filesystem; snapshots never reread disk.
use std::{collections::BTreeMap, path::{Path, PathBuf}};
use fastc_syntax::{module_loader::{self, LoadedGraph, LoadError, LoadLimits}, packages::Packages};
use crate::{validate_modules, ModuleDiagnostic};

pub struct SemanticWorkspace {
    root: PathBuf,
    limits: LoadLimits,
    environment: Vec<u8>,
    packages_at: fn(&Path) -> Packages,
}

fn no_packages(_: &Path) -> Packages {
    Packages::default()
}

/// A capture bound to the document generation that supplied its overlays.
pub struct DocumentRevision {
    generation: u64,
    revision: SemanticRevision,
}

impl DocumentRevision {
    pub fn generation(&self) -> u64 { self.generation }
    pub fn revision(&self) -> &SemanticRevision { &self.revision }
}

pub struct SemanticRevision {
    graph: LoadedGraph,
    identity: Vec<u8>,
}

#[derive(Debug)]
pub enum CaptureError {
    Load(LoadError),
    Identity,
}

impl SemanticWorkspace {
    pub fn new(root: &Path, limits: LoadLimits, environment: &[u8]) -> Result<Self, CaptureError> {
        if environment.len() > 65536 {
            return Err(CaptureError::Identity);
        }
        let root = std::fs::canonicalize(root).map_err(|error|
            CaptureError::Load(LoadError::Io { path: root.into(), error }))?;
        if !root.is_dir() {
            return Err(CaptureError::Load(LoadError::NotFile(root)));
        }
        Ok(Self { root, limits, environment: environment.to_vec(), packages_at: no_packages })
    }

    /// How to find the packages a project's modules import (ADR 0051),
    /// given the project's root.
    pub fn with_packages(mut self, packages_at: fn(&Path) -> Packages) -> Self {
        self.packages_at = packages_at;
        self
    }

    /// The folder `entry`'s imports resolve from: its project's root, the
    /// nearest folder at or above it holding `fastc.toml`, as the project's
    /// build resolves them; else the workspace root.
    pub fn module_root(&self, entry: &Path) -> PathBuf {
        let at = self.root.join(entry);
        at.parent().and_then(|dir| fastc_syntax::packages::project_root(dir, None)).unwrap_or_else(|| self.root.clone())
    }

    /// Resolve a document using the same containment policy as graph capture.
    pub fn document_path(&self, path: &Path) -> Result<PathBuf, CaptureError> {
        module_loader::resolve_source(&self.root, path, true).map_err(CaptureError::Load)
    }

    pub fn capture_documents(&self, entry: &Path, documents: &Documents)
        -> Result<DocumentRevision, CaptureError> {
        Ok(DocumentRevision { generation: documents.generation(),
            revision: self.capture(entry, documents.sources())? })
    }

    pub fn capture(&self, entry: &Path, overlays: &BTreeMap<PathBuf, String>)
        -> Result<SemanticRevision, CaptureError> {
        let root = self.module_root(entry);
        let entry = self.root.join(entry);
        // Open files of other projects aren't this one's modules.
        let overlays: BTreeMap<PathBuf, String> = overlays.iter()
            .map(|(path, source)| (self.root.join(path), source))
            .filter(|(path, _)| path.starts_with(&root))
            .map(|(path, source)| (path, source.clone())).collect();
        let mut graph = module_loader::load_overlays(&root, &entry, self.limits, &overlays, &(self.packages_at)(&root))
            .map_err(CaptureError::Load)?;
        // The open file's tests are checked too (ADR 0052).
        if let Some(first) = graph.modules.first_mut() {
            fastc_syntax::testing::include(&mut first.program);
        }
        let entry = &graph.modules.first().ok_or(CaptureError::Identity)?.path;
        let identity = module_loader::encode_compilation_identity(
            &graph, &root, entry, &self.environment).ok_or(CaptureError::Identity)?;
        Ok(SemanticRevision { graph, identity })
    }
}

impl SemanticRevision {
    pub fn identity(&self) -> &[u8] { &self.identity }
    pub fn graph(&self) -> &LoadedGraph { &self.graph }
    pub fn validate(&self) -> Result<(), Vec<ModuleDiagnostic>> {
        validate_modules(&self.graph)
    }
}

/// Session-owned FIFO retention. IDs never repeat within a store.
/// The byte budget accounts for source and exact identity bytes, not AST heap.
pub struct RevisionStore {
    entries: std::collections::VecDeque<(u64, usize, DocumentRevision)>,
    next: u64,
    bytes: usize,
    max_bytes: usize,
    max_entries: usize,
}

impl RevisionStore {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self { entries: Default::default(), next: 0, bytes: 0, max_bytes, max_entries }
    }

    pub fn insert(&mut self, revision: DocumentRevision) -> Result<u64, DocumentError> {
        let size = revision.revision.graph.modules.iter().try_fold(
            revision.revision.identity.len(), |n, m| n.checked_add(m.source.len()))
            .ok_or(DocumentError::Budget)?;
        if self.max_entries == 0 || size > self.max_bytes {
            return Err(DocumentError::Budget);
        }
        let id = self.next.checked_add(1).ok_or(DocumentError::GenerationExhausted)?;
        while self.entries.len() >= self.max_entries || self.bytes > self.max_bytes - size {
            let (_, old_size, _) = self.entries.pop_front().expect("retention accounting");
            self.bytes -= old_size;
        }
        self.entries.push_back((id, size, revision));
        self.bytes += size;
        self.next = id;
        Ok(id)
    }

    pub fn get(&self, id: u64) -> Option<&DocumentRevision> {
        self.entries.iter().find(|(key, _, _)| *key == id).map(|(_, _, revision)| revision)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    pub fn bytes(&self) -> usize { self.bytes }
}

/// Session-local full-text document store. Paths are logical keys; the
/// workspace loader performs canonical containment and alias checks at capture.
pub struct Documents {
    sources: BTreeMap<PathBuf, String>,
    versions: BTreeMap<PathBuf, i64>,
    bytes: usize,
    max_bytes: usize,
    max_documents: usize,
    generation: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DocumentError {
    AlreadyOpen,
    NotOpen,
    StaleVersion,
    Budget,
    GenerationExhausted,
}

impl Documents {
    pub fn new(max_documents: usize, max_bytes: usize) -> Self {
        Self { sources: BTreeMap::new(), versions: BTreeMap::new(),
            bytes: 0, max_bytes, max_documents, generation: 0 }
    }

    pub fn open(&mut self, path: PathBuf, version: i64, source: String)
        -> Result<(), DocumentError> {
        if self.sources.contains_key(&path) { return Err(DocumentError::AlreadyOpen); }
        if self.sources.len() >= self.max_documents { return Err(DocumentError::Budget); }
        let bytes = self.bytes.checked_add(source.len()).filter(|n| *n <= self.max_bytes)
            .ok_or(DocumentError::Budget)?;
        let generation = self.next_generation()?;
        self.versions.insert(path.clone(), version);
        self.sources.insert(path, source);
        self.bytes = bytes;
        self.generation = generation;
        Ok(())
    }

    pub fn replace(&mut self, path: &Path, version: i64, source: String)
        -> Result<(), DocumentError> {
        let generation = self.next_generation()?;
        let previous = self.versions.get_mut(path).ok_or(DocumentError::NotOpen)?;
        if version <= *previous { return Err(DocumentError::StaleVersion); }
        let old = self.sources.get_mut(path).ok_or(DocumentError::NotOpen)?;
        let bytes = (self.bytes - old.len()).checked_add(source.len())
            .filter(|n| *n <= self.max_bytes).ok_or(DocumentError::Budget)?;
        *old = source;
        *previous = version;
        self.bytes = bytes;
        self.generation = generation;
        Ok(())
    }

    pub fn close(&mut self, path: &Path) -> Result<(), DocumentError> {
        let generation = self.next_generation()?;
        let source = self.sources.remove(path).ok_or(DocumentError::NotOpen)?;
        self.versions.remove(path);
        self.bytes -= source.len();
        self.generation = generation;
        Ok(())
    }

    fn next_generation(&self) -> Result<u64, DocumentError> {
        self.generation.checked_add(1).ok_or(DocumentError::GenerationExhausted)
    }

    /// Session-local epoch. Any successful mutation invalidates prior analysis.
    pub fn generation(&self) -> u64 { self.generation }

    pub fn version(&self, path: &Path) -> Option<i64> {
        self.versions.get(path).copied()
    }

    pub fn sources(&self) -> &BTreeMap<PathBuf, String> { &self.sources }
    pub fn bytes(&self) -> usize { self.bytes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastc_syntax::module_graph::GraphLimits;

    #[test]
    fn generation_rejects_reopened_and_dependency_stale_results() {
        let mut docs = Documents::new(2, 32);
        let a = PathBuf::from("a.fc");
        let b = PathBuf::from("b.fc");
        docs.open(a.clone(), 1, "a".into()).unwrap();
        let initial = docs.generation();
        docs.open(b.clone(), 1, "b".into()).unwrap();
        assert_ne!(docs.generation(), initial);
        let before = docs.generation();
        assert_eq!(docs.replace(&b, 1, "c".into()), Err(DocumentError::StaleVersion));
        assert_eq!(docs.generation(), before);
        docs.close(&a).unwrap();
        docs.open(a.clone(), 1, "a".into()).unwrap();
        assert_ne!(docs.generation(), before);
        assert_eq!(docs.version(&a), Some(1));
        docs.generation = u64::MAX;
        assert_eq!(docs.close(&a), Err(DocumentError::GenerationExhausted));
        assert_eq!(docs.version(&a), Some(1));
    }

    #[test]
    fn document_updates_are_bounded_and_atomic_on_rejection() {
        let mut docs = Documents::new(1, 4);
        let path = PathBuf::from("a.fc");
        docs.open(path.clone(), 1, "abc".into()).unwrap();
        assert_eq!(docs.replace(&path, 1, "x".into()), Err(DocumentError::StaleVersion));
        assert_eq!(docs.replace(&path, 2, "abcde".into()), Err(DocumentError::Budget));
        assert_eq!(docs.version(&path), Some(1));
        assert_eq!(docs.sources()[&path], "abc");
        assert_eq!(docs.bytes(), 3);
        assert_eq!(docs.open("b.fc".into(), 1, String::new()), Err(DocumentError::Budget));
        docs.replace(&path, 2, "x".into()).unwrap();
        assert_eq!(docs.bytes(), 1);
        docs.close(&path).unwrap();
        assert_eq!(docs.bytes(), 0);
        assert_eq!(docs.version(&path), None);
        docs.open("b.fc".into(), 1, "1234".into()).unwrap();
    }

    #[test]
    fn revision_retention_is_bounded_and_ids_are_not_reused() {
        let workspace = SemanticWorkspace::new(&std::env::temp_dir(), LoadLimits {
            graph: GraphLimits { nodes: 4, edges: 4, depth: 4 },
            source_bytes: 4096,
        }, b"retention-v1").unwrap();
        let entry = PathBuf::from(format!("fastc-retention-{}.fc", std::process::id()));
        let mut docs = Documents::new(1, 4096);
        docs.open(entry.clone(), 1, "export fn value() -> int = 1\n".into()).unwrap();
        let capture = || workspace.capture_documents(&entry, &docs).unwrap();
        let mut store = RevisionStore::new(1, 4096);
        let first = store.insert(capture()).unwrap();
        let size = store.bytes();
        let second = store.insert(capture()).unwrap();
        assert!(store.get(first).is_none());
        assert!(store.get(second).is_some());
        assert_eq!(store.bytes(), size);
        store.clear();
        assert_eq!(store.bytes(), 0);
        assert!(store.insert(capture()).unwrap() > second);
        let mut limited = RevisionStore::new(2, size - 1);
        assert_eq!(limited.insert(capture()), Err(DocumentError::Budget));
        assert_eq!(limited.bytes(), 0);
        let mut byte_limited = RevisionStore::new(2, size);
        let a = byte_limited.insert(capture()).unwrap();
        let b = byte_limited.insert(capture()).unwrap();
        assert!(byte_limited.get(a).is_none());
        assert!(byte_limited.get(b).is_some());
    }

    #[test]
    fn disk_and_overlay_revisions_agree() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = loop {
            let path = std::env::temp_dir().join(format!("fastc-semantic-parity-{}-{}",
                std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("fixture: {e}"),
            }
        };
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root.clone());
        let entry = Path::new("main.fc");
        let source = "import helper\n";
        let helper = "export fn value() -> int = 1\n";
        std::fs::write(root.join(entry), source).unwrap();
        std::fs::write(root.join("helper.fc"), helper).unwrap();
        let workspace = SemanticWorkspace::new(&root, LoadLimits {
            graph: GraphLimits { nodes: 4, edges: 4, depth: 4 },
            source_bytes: 4096,
        }, b"parity-v1").unwrap();
        let disk = workspace.capture(entry, &BTreeMap::new()).unwrap();
        let mut docs = Documents::new(4, 4096);
        docs.open(entry.into(), 1, source.into()).unwrap();
        docs.open("helper.fc".into(), 1, helper.into()).unwrap();
        let captured = workspace.capture_documents(entry, &docs).unwrap();
        assert_eq!(disk.identity(), captured.revision().identity());
        assert!(disk.validate().is_ok());
        assert!(captured.revision().validate().is_ok());
        docs.replace(Path::new("helper.fc"), 2,
            "export fn value() -> int = true\n".into()).unwrap();
        let invalid = workspace.capture_documents(entry, &docs).unwrap();
        assert_ne!(captured.generation(), invalid.generation());
        assert!(invalid.revision().validate().is_err());
        assert!(captured.revision().validate().is_ok());
        assert_eq!(std::fs::read_to_string(root.join("helper.fc")).unwrap(), helper);
    }

    #[test]
    fn revisions_are_isolated_and_validate_without_main() {
        let root = std::env::temp_dir();
        let workspace = SemanticWorkspace::new(&root, LoadLimits {
            graph: GraphLimits { nodes: 4, edges: 4, depth: 4 },
            source_bytes: 4096,
        }, b"semantic-test-v1").unwrap();
        let entry = PathBuf::from(format!("fastc-semantic-{}-revision.fc", std::process::id()));
        let mut overlays = BTreeMap::from([(entry.clone(), "export fn value() -> int = 1\n".into())]);
        let first = workspace.capture(&entry, &overlays).unwrap();
        assert!(first.validate().is_ok());
        let same = workspace.capture(&entry, &overlays).unwrap();
        assert_eq!(first.identity(), same.identity());
        overlays.insert(entry.clone(), "export fn value() -> int = true\n".into());
        let second = workspace.capture(&entry, &overlays).unwrap();
        assert_ne!(first.identity(), second.identity());
        assert!(second.validate().is_err());
        assert!(first.validate().is_ok());
    }

    /// An editor opened above a project resolves a document's imports from
    /// the document's project root, the nearest folder holding fastc.toml.
    #[test]
    fn documents_resolve_from_their_project_root() {
        let root = std::env::temp_dir().join(format!("fastc-semantic-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("shop");
        std::fs::create_dir_all(project.join("cart")).unwrap();
        std::fs::write(project.join("fastc.toml"), "[package]\nname = \"shop\"\n").unwrap();
        std::fs::write(project.join("cart/price.fc"), "export fn double(x: int) -> int = x * 2\n").unwrap();
        let entry = project.join("cart/total.fc");
        let source = "import cart.price.{double}\n\nexport fn total(x: int) -> int = double(x)\n";
        std::fs::write(&entry, source).unwrap();
        let workspace = SemanticWorkspace::new(&root, LoadLimits {
            graph: GraphLimits { nodes: 4, edges: 4, depth: 4 },
            source_bytes: 4096,
        }, b"project-v1").unwrap();
        let canonical = std::fs::canonicalize(&project).unwrap();
        assert_eq!(workspace.module_root(&entry), canonical);
        let disk = workspace.capture(&entry, &BTreeMap::new()).unwrap();
        assert!(disk.validate().is_ok());
        let mut docs = Documents::new(4, 4096);
        docs.open(workspace.document_path(&entry).unwrap(), 1, source.replace("double(x)", "triple(x)")).unwrap();
        let edited = workspace.capture_documents(&entry, &docs).unwrap();
        let errors = edited.revision().validate().unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].diagnostic.message.contains("`triple`"), "{}", errors[0].diagnostic.message);
        // Without a project the workspace root is where imports start.
        std::fs::remove_file(project.join("fastc.toml")).unwrap();
        assert_eq!(workspace.module_root(&entry), std::fs::canonicalize(&root).unwrap());
        assert!(matches!(workspace.capture(&entry, &BTreeMap::new()), Err(CaptureError::Load(LoadError::Import { .. }))));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
