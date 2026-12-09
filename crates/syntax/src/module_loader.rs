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
    Syntax { path: PathBuf, diagnostics: Vec<Diagnostic> },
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

fn read_module(path: PathBuf, remaining: &mut usize) -> Result<LoadedModule, LoadError> {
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
    let (program, declarations, diagnostics) = parse_module(&source);
    if !diagnostics.is_empty() {
        return Err(LoadError::Syntax { path, diagnostics });
    }
    Ok(LoadedModule { path, source, program, declarations, dependencies: Vec::new() })
}

/// Entry is relative to root (or an absolute path inside it). Index zero is entry.
/// No package lookup, external fetch, or user code execution.
pub fn load(root: &Path, entry: &Path, limits: LoadLimits) -> Result<LoadedGraph, LoadError> {
    let root = canonical(root)?;
    let entry = canonical(&root.join(entry))?;
    if !entry.starts_with(&root) {
        return Err(LoadError::OutsideRoot(entry));
    }
    if limits.graph.nodes == 0 {
        return Err(LoadError::Budget);
    }
    let mut remaining = limits.source_bytes;
    let mut edge_budget = limits.graph.edges;
    let mut ids = BTreeMap::new();
    ids.insert(entry.clone(), 0usize);
    let mut modules = vec![read_module(entry, &mut remaining)?];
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
                let path = canonical(&root.join(relative))?;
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
                modules.push(read_module(path.clone(), &mut remaining)?);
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
