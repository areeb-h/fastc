//! Shared semantic capture for future editor and agent adapters.
//! Capture assumes a trusted, stable filesystem; snapshots never reread disk.
use std::{collections::BTreeMap, path::{Path, PathBuf}};
use fastc_syntax::module_loader::{self, LoadedGraph, LoadError, LoadLimits};
use crate::{validate_modules, ModuleDiagnostic};

pub struct SemanticWorkspace {
    root: PathBuf,
    limits: LoadLimits,
    environment: Vec<u8>,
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
        Ok(Self { root, limits, environment: environment.to_vec() })
    }

    pub fn capture(&self, entry: &Path, overlays: &BTreeMap<PathBuf, String>)
        -> Result<SemanticRevision, CaptureError> {
        let graph = module_loader::load_overlays(&self.root, entry, self.limits, overlays)
            .map_err(CaptureError::Load)?;
        let entry = &graph.modules.first().ok_or(CaptureError::Identity)?.path;
        let identity = module_loader::encode_compilation_identity(
            &graph, &self.root, entry, &self.environment).ok_or(CaptureError::Identity)?;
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

/// Session-local full-text document store. Paths are logical keys; the
/// workspace loader performs canonical containment and alias checks at capture.
pub struct Documents {
    sources: BTreeMap<PathBuf, String>,
    versions: BTreeMap<PathBuf, i64>,
    bytes: usize,
    max_bytes: usize,
    max_documents: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DocumentError {
    AlreadyOpen,
    NotOpen,
    StaleVersion,
    Budget,
}

impl Documents {
    pub fn new(max_documents: usize, max_bytes: usize) -> Self {
        Self { sources: BTreeMap::new(), versions: BTreeMap::new(),
            bytes: 0, max_bytes, max_documents }
    }

    pub fn open(&mut self, path: PathBuf, version: i64, source: String)
        -> Result<(), DocumentError> {
        if self.sources.contains_key(&path) { return Err(DocumentError::AlreadyOpen); }
        if self.sources.len() >= self.max_documents { return Err(DocumentError::Budget); }
        let bytes = self.bytes.checked_add(source.len()).filter(|n| *n <= self.max_bytes)
            .ok_or(DocumentError::Budget)?;
        self.versions.insert(path.clone(), version);
        self.sources.insert(path, source);
        self.bytes = bytes;
        Ok(())
    }

    pub fn replace(&mut self, path: &Path, version: i64, source: String)
        -> Result<(), DocumentError> {
        let previous = self.versions.get_mut(path).ok_or(DocumentError::NotOpen)?;
        if version <= *previous { return Err(DocumentError::StaleVersion); }
        let old = self.sources.get_mut(path).ok_or(DocumentError::NotOpen)?;
        let bytes = (self.bytes - old.len()).checked_add(source.len())
            .filter(|n| *n <= self.max_bytes).ok_or(DocumentError::Budget)?;
        *old = source;
        *previous = version;
        self.bytes = bytes;
        Ok(())
    }

    pub fn close(&mut self, path: &Path) -> Result<(), DocumentError> {
        let source = self.sources.remove(path).ok_or(DocumentError::NotOpen)?;
        self.versions.remove(path);
        self.bytes -= source.len();
        Ok(())
    }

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
}
