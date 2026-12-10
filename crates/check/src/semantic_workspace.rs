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

#[cfg(test)]
mod tests {
    use super::*;
    use fastc_syntax::module_graph::GraphLimits;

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
