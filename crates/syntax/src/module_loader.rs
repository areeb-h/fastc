//! Local source graph loader for a trusted, stable project filesystem.
//! Canonicalization is not a sandbox against concurrent filesystem mutation.
use crate::{ast::Program, diag::{Diagnostic, Span}, module_decl::{ImportDecl, ImportSelection, ModuleDeclarations},
    module_path::ModulePath,
    module_graph::{dependency_order, GraphError, GraphLimits}, packages::{self, Packages, NO_PACKAGES},
    parser::parse_module, std_library::{self, StdSource, STD_SOURCES}};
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
    /// An import that couldn't be followed: the importing file, its source,
    /// the import's span and the module path as written (`geo.shapes`).
    Import { path: PathBuf, source: String, span: Span, module: String, cause: Box<LoadError> },
    /// Imports that lead back to where they started, located at the first
    /// import on the loop.
    Cycle { path: PathBuf, source: String, span: Span, message: String },
    /// An import of `std.…` that can't be served (ADR 0043).
    Std { message: String, help: String },
    /// An import that breaks a package rule (ADR 0051).
    Package { message: String, help: String },
    Graph(GraphError),
}

impl LoadError {
    /// The error as diagnostics in the file they belong to, when it has a
    /// place in one. Errors before any file is read (a missing entry file)
    /// have none; their `Display` says what went wrong.
    pub fn located(&self) -> Option<(PathBuf, String, Vec<Diagnostic>)> {
        match self {
            LoadError::Syntax { path, source, diagnostics } => Some((path.clone(), source.clone(), diagnostics.clone())),
            LoadError::Cycle { path, source, span, message } => Some((path.clone(), source.clone(), vec![
                Diagnostic::new(*span, message.clone())
                    .help("move what the modules share into one that none of them imports")])),
            LoadError::Import { cause, .. } if matches!(**cause, LoadError::Syntax { .. } | LoadError::Import { .. }) => cause.located(),
            LoadError::Import { path, source, span, cause, .. } if matches!(**cause, LoadError::Std { .. } | LoadError::Package { .. }) => {
                let (LoadError::Std { message, help } | LoadError::Package { message, help }) = &**cause else { unreachable!() };
                Some((path.clone(), source.clone(), vec![Diagnostic::new(*span, message.clone()).help(help.clone())]))
            }
            LoadError::Import { path, source, span, module, cause } => {
                let file = module.replace('.', "/") + ".fc";
                let d = match &**cause {
                    LoadError::Io { error, .. } if error.kind() == io::ErrorKind::NotFound =>
                        Diagnostic::new(*span, format!("no module `{module}`: there is no {file}"))
                            .help("module paths start from the project's folder (the nearest with fastc.toml), else the entry file's; check the spelling, or create the file"),
                    LoadError::Io { error, .. } => Diagnostic::new(*span, format!("can't read {file}: {error}")),
                    LoadError::OutsideRoot(_) => Diagnostic::new(*span, format!("`{module}` leads outside the project folder"))
                        .help("modules must be inside the project's folder (the nearest with fastc.toml), else the entry file's"),
                    LoadError::NotFile(_) => Diagnostic::new(*span, format!("{file} is not a file")),
                    LoadError::Budget | LoadError::Graph(_) => Diagnostic::new(*span, "too many modules or too much source to load")
                        .help("split the program into fewer, larger modules"),
                    _ => return cause.located(),
                };
                Some((path.clone(), source.clone(), vec![d]))
            }
            _ => None,
        }
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io { path, error } => write!(f, "can't read {}: {error}", path.display()),
            LoadError::OutsideRoot(path) => write!(f, "{} is outside the project folder", path.display()),
            LoadError::NotFile(path) => write!(f, "{} is not a file", path.display()),
            LoadError::Budget | LoadError::Graph(_) => write!(f, "too many modules or too much source to load"),
            LoadError::Syntax { path, .. } => write!(f, "syntax errors in {}", path.display()),
            LoadError::Import { cause, .. } => cause.fmt(f),
            LoadError::Cycle { message, .. } | LoadError::Std { message, .. } => f.write_str(message),
            LoadError::Package { message, help } if help.is_empty() => f.write_str(message),
            LoadError::Package { message, help } => write!(f, "{message}\nhelp: {help}"),
        }
    }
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
    /// The canonical project folder every project module is under (std
    /// and package modules have paths of their own, `<std>/…`, `<pkg>/…`).
    pub root: PathBuf,
}

impl LoadedGraph {
    /// A module's path as C names may carry it: a project module's from
    /// the project folder, after `./`, so the same project built from two
    /// folders has the same names, and none can be a `<std>` or `<pkg>`
    /// path; std and package paths as they are. Distinct modules have
    /// distinct keys. Bytes, as the path's own.
    pub fn module_key(&self, module: usize) -> Vec<u8> {
        let path = &self.modules[module].path;
        match path.strip_prefix(&self.root) {
            Ok(inside) if path.is_absolute() && !self.root.as_os_str().is_empty() => {
                let mut key = b"./".to_vec();
                key.extend_from_slice(inside.as_os_str().as_encoded_bytes());
                key
            }
            _ => path.as_os_str().as_encoded_bytes().to_vec(),
        }
    }
}

fn canonical(path: &Path) -> Result<PathBuf, LoadError> {
    // A browser has no file system: paths there are only names.
    if cfg!(target_arch = "wasm32") { return Ok(path.into()); }
    fs::canonicalize(path).map_err(|error| LoadError::Io { path: path.into(), error })
}

fn read_module(path: PathBuf, remaining: &mut usize, overlays: &BTreeMap<PathBuf, String>) -> Result<LoadedModule, LoadError> {
    let real = path.clone();
    read_module_at(&real, path, remaining, overlays)
}

/// Reads the file at `real` as the module `path`: they differ for a
/// package's module, whose graph path is `<pkg>/name/…`.
fn read_module_at(real: &Path, path: PathBuf, remaining: &mut usize, overlays: &BTreeMap<PathBuf, String>) -> Result<LoadedModule, LoadError> {
    if let Some(source) = overlays.get(real) {
        *remaining = remaining.checked_sub(source.len()).ok_or(LoadError::Budget)?;
        if source.len() >= u32::MAX as usize { return Err(LoadError::Budget); }
        return parse_source(path, source.clone());
    }
    let io_error = |error| LoadError::Io { path: path.clone(), error };
    if !fs::metadata(real).map_err(io_error)?.is_file() {
        return Err(LoadError::NotFile(path));
    }
    let file = File::open(real).map_err(io_error)?;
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
    load_inner(root, entry, limits, None, &BTreeMap::new(), STD_SOURCES, &NO_PACKAGES)
}

/// `load_parsed` for a project with packages (ADR 0051): an import whose
/// first segment names a dependency loads from that package's directory.
pub fn load_project(root: &Path, entry: &Path, limits: LoadLimits,
    parsed: Option<(String, Program, ModuleDeclarations)>, packages: &Packages,
) -> Result<LoadedGraph, LoadError> {
    load_inner(root, entry, limits, parsed, &BTreeMap::new(), STD_SOURCES, packages)
}

/// `load` with another set of std modules in place of the compiler's own.
/// Tests of std loading use it; the compiler always serves `STD_SOURCES`.
pub fn load_with_std(root: &Path, entry: &Path, limits: LoadLimits, std: &[StdSource])
    -> Result<LoadedGraph, LoadError> {
    load_inner(root, entry, limits, None, &BTreeMap::new(), std, &NO_PACKAGES)
}

/// Reuse the exact entry snapshot already read and parsed by the caller.
pub fn load_parsed(root: &Path, entry: &Path, limits: LoadLimits,
    source: String, program: Program, declarations: ModuleDeclarations,
) -> Result<LoadedGraph, LoadError> {
    load_inner(root, entry, limits, Some((source, program, declarations)), &BTreeMap::new(), STD_SOURCES, &NO_PACKAGES)
}

/// Capture a graph using an immutable set of editor source overrides.
 /// Paths are root-relative or absolute inside the canonical root.
 /// The caller must keep the project filesystem stable during capture.
pub fn load_overlays(root: &Path, entry: &Path, limits: LoadLimits,
    sources: &BTreeMap<PathBuf, String>, packages: &Packages) -> Result<LoadedGraph, LoadError> {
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
    load_inner(&root, entry, limits, None, &overlays, STD_SOURCES, packages)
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
    std: &[StdSource],
    packages: &Packages,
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
        expand_groups(&root, packages, overlays, &mut modules[index])?;
        let count = modules[index].declarations.imports.len();
        edge_budget = edge_budget.checked_sub(count).ok_or(LoadError::Budget)?;
        for i in 0..count {
            let import = &modules[index].declarations.imports[i];
            let relative = import.path.relative_file();
            let segments = import.path.segments().to_vec();
            let span = import.span;
            let module = import.path.qualified();
            let std_name = std_library::std_import(&import.path).map(|n| n.map(str::to_owned));
            let from_std = std_library::is_std(&modules[index].path);
            let target = (|| {
                if let Some(name) = std_name {
                    // Property tests' generator: the parser imports it,
                    // with an empty span, and nothing else may (ADR 0101).
                    if name.as_deref() == Some("property") && !from_std && span.start != span.end {
                        return Err(LoadError::Std { message: "`std.property` is for property tests, which import it themselves".into(),
                            help: "give a test parameters: test \"name\" (xs: [int]) { … }".into() });
                    }
                    let (path, source) = std_module(&root, overlays, std, &module, name)?;
                    if let Some(&id) = ids.get(&path) {
                        return Ok(id);
                    }
                    if modules.len() >= limits.graph.nodes {
                        return Err(LoadError::Budget);
                    }
                    remaining = remaining.checked_sub(source.len()).ok_or(LoadError::Budget)?;
                    let id = modules.len();
                    modules.push(parse_source(path.clone(), source.to_owned())?);
                    ids.insert(path, id);
                    return Ok(id);
                }
                if from_std {
                    return Err(LoadError::Std { message: format!("a std module can't import `{module}`"),
                        help: "std modules import only other std modules".into() });
                }
                let (real, path) = match package_target(&root, packages, &modules[index].path, &segments, &relative)? {
                    Some(found) => found,
                    None => {
                        let path = resolve_source(&root, &relative, !overlays.is_empty())?;
                        (path.clone(), path)
                    }
                };
                if let Some(&id) = ids.get(&path) {
                    return Ok(id);
                }
                if modules.len() >= limits.graph.nodes {
                    return Err(LoadError::Budget);
                }
                let id = modules.len();
                modules.push(read_module_at(&real, path.clone(), &mut remaining, overlays)?);
                ids.insert(path, id);
                Ok(id)
            })().map_err(|cause| LoadError::Import { path: modules[index].path.clone(),
                source: modules[index].source.clone(), span, module, cause: Box::new(cause) })?;
            modules[index].dependencies.push(target);
        }
        index += 1;
    }
    let edges: Vec<_> = modules.iter().map(|m| m.dependencies.clone()).collect();
    let order = dependency_order(&edges, limits.graph).map_err(|error| match error {
        GraphError::Cycle(cycle) => cycle_error(&root, &modules, &cycle),
        other => LoadError::Graph(other),
    })?;
    Ok(LoadedGraph { modules, order, root })
}

/// Whether `import P.{…}` in the module at `from` lists modules: `P` is
/// a namespace, a prefix that can't be a module (ADR 0111). `std` is one;
/// so is a folder with no `P.fc` beside it that names no dependency.
fn is_namespace(root: &Path, packages: &Packages, overlays: &BTreeMap<PathBuf, String>, from: &Path, prefix: &ModulePath) -> bool {
    let segments = prefix.segments();
    if segments.len() == 1 && segments[0] == "std" {
        return true;
    }
    if segments[0] == "std" || std_library::is_std(from) {
        return false;
    }
    let context = packages::package_of(from);
    if packages.visible(context).iter().any(|d| *d == segments[0]) {
        return false;
    }
    let home = match context {
        Some(name) => match packages.get(name) {
            Some(p) => p.root.clone(),
            None => return false,
        },
        None => root.to_path_buf(),
    };
    let folder = segments.iter().fold(home, |at, s| at.join(s));
    let file = folder.with_extension("fc");
    !file.exists() && !overlays.contains_key(&file) && folder.is_dir()
}

/// Writes each group of modules (ADR 0111) out as one whole-module import
/// per name, spanning the name, in the order written. Every other import
/// is left as it is.
fn expand_groups(root: &Path, packages: &Packages, overlays: &BTreeMap<PathBuf, String>, module: &mut LoadedModule) -> Result<(), LoadError> {
    if !module.declarations.imports.iter().any(|i| matches!(i.selection, ImportSelection::Names(_))) {
        return Ok(());
    }
    let mut out = Vec::with_capacity(module.declarations.imports.len());
    for import in std::mem::take(&mut module.declarations.imports) {
        match &import.selection {
            ImportSelection::Names(names) if is_namespace(root, packages, overlays, &module.path, &import.path) => {
                for n in names {
                    let Ok(path) = ModulePath::parse(&format!("{}.{}", import.path.qualified(), n.name)) else {
                        return Err(LoadError::Syntax { path: module.path.clone(), source: module.source.clone(),
                            diagnostics: vec![Diagnostic::new(n.span, "module path is too long")] });
                    };
                    // `std.{json as j}` imports std.json as `j` (ADR 0116).
                    out.push(ImportDecl { path, selection: ImportSelection::Module, span: n.span, alias: n.alias.clone() });
                }
            }
            _ => out.push(import),
        }
    }
    module.declarations.imports = out;
    Ok(())
}

/// Where an import from the module at `from` leads when packages are
/// involved: the file to read and its graph path. `None` means a plain
/// project module, resolved as before.
fn package_target(root: &Path, packages: &Packages, from: &Path, segments: &[String], relative: &Path)
    -> Result<Option<(PathBuf, PathBuf)>, LoadError> {
    let context = packages::package_of(from);
    let first = segments[0].as_str();
    let home = match context {
        Some(name) => packages.get(name).map(|p| p.root.clone()).ok_or(LoadError::OutsideRoot(from.into()))?,
        None => root.to_path_buf(),
    };
    let local = home.join(first).with_extension("fc").exists() || home.join(first).is_dir();
    let rule = |message: String, help: &str| Err(LoadError::Package { message, help: help.into() });
    if packages.visible(context).iter().any(|d| d == first) {
        if local {
            return rule(format!("`{first}` names both a dependency and a module in this folder"),
                "rename the module, or the dependency in fastc.toml");
        }
        let package = packages.get(first).ok_or(LoadError::OutsideRoot(from.into()))?;
        let inside: PathBuf = if segments.len() == 1 {
            PathBuf::from(packages::ROOT_MODULE)
        } else {
            segments[1..].iter().collect::<PathBuf>().with_extension("fc")
        };
        let real = resolve_source(&package.root, &inside, false)?;
        return Ok(Some((real, packages::package_path(first, &inside))));
    }
    if !local && packages.get(first).is_some() {
        return match context {
            Some(name) => rule(format!("package `{name}` doesn't depend on `{first}`"),
                "a package imports only its own dependencies, listed in its fastc.toml"),
            None => rule(format!("the project doesn't depend on `{first}`; one of its packages does"),
                &format!("to use it here too: fastc add {first}")),
        };
    }
    let Some(name) = context else { return Ok(None) };
    let real = resolve_source(&home, relative, false)?;
    Ok(Some((real, packages::package_path(name, relative))))
}

/// The path and source of the std module `name`, refusing a project file
/// that would sit where it does (ADR 0043).
fn std_module(root: &Path, overlays: &BTreeMap<PathBuf, String>, std: &[StdSource], module: &str,
    name: Option<String>) -> Result<(PathBuf, &'static str), LoadError> {
    let Some(name) = name else {
        let parts: Vec<&str> = module.split('.').collect();
        let help = if parts.len() == 3 && parts[0] == "std" {
            format!("std modules have one-level names; to import `{}` from `std.{}`, write `import std.{}.{{{}}}`", parts[2], parts[1], parts[1], parts[2])
        } else {
            "std modules have one-level names, like `std.net`".into()
        };
        return Err(LoadError::Std { message: format!("`{module}` can't name a std module"), help });
    };
    let local = root.join("std").join(&name).with_extension("fc");
    if local.exists() || overlays.contains_key(&local) {
        return Err(LoadError::Std {
            message: format!("`std` is reserved for the standard library, so std/{name}.fc can't be imported"),
            help: "rename the project's std folder".into() });
    }
    let source = std.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).ok_or_else(||
        LoadError::Std { message: format!("no std module `{name}`"), help: std_library::missing_help(&name, std) })?;
    Ok((std_library::std_path(&name), source))
}

/// `a.fc:1 imports b, b.fc:2 imports a`: each import on the loop, located
/// at the first.
fn cycle_error(root: &Path, modules: &[LoadedModule], cycle: &[usize]) -> LoadError {
    let mut steps = Vec::new();
    let mut first = None;
    for pair in cycle.windows(2) {
        let from = &modules[pair[0]];
        let Some(i) = from.dependencies.iter().position(|&d| d == pair[1]) else { continue };
        let import = &from.declarations.imports[i];
        let line = from.source[..import.span.start as usize].matches('\n').count() + 1;
        let file = std_library::module_key(root, &from.path).unwrap_or(&from.path).display();
        steps.push(format!("{file}:{line} imports {}", import.path.qualified()));
        first.get_or_insert((pair[0], import.span));
    }
    let (module, span) = first.unwrap_or((cycle[0], Span::default()));
    LoadError::Cycle {
        path: modules[module].path.clone(), source: modules[module].source.clone(), span,
        message: format!("these imports form a cycle: {}", steps.join(", ")),
    }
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
        let graph = load_overlays(&f.0, Path::new("main.fc"), LIMITS, &sources, &NO_PACKAGES).unwrap();
        assert_eq!(graph.modules.len(), 3);
        assert_eq!(graph.modules[1].source, sources[Path::new("helper.fc")]);
        assert_eq!(graph.modules[2].source, sources[Path::new("fresh.fc")]);
        assert_eq!(fs::read_to_string(f.0.join("main.fc")).unwrap(), "import missing\n");
        assert!(!f.0.join("fresh.fc").exists());
        let identity = encode_graph_snapshot(&graph, &canonical(&f.0).unwrap()).unwrap();
        let mut changed = sources.clone();
        changed.insert("helper.fc".into(), "export fn value() -> int = 4\n".into());
        let next = load_overlays(&f.0, Path::new("main.fc"), LIMITS, &changed, &NO_PACKAGES).unwrap();
        assert_ne!(Some(identity), encode_graph_snapshot(&next, &canonical(&f.0).unwrap()));
        assert_eq!(graph.modules[1].source, sources[Path::new("helper.fc")]);
    }

    #[test]
    fn overlays_enforce_budget_and_containment() {
        let f = Fixture::new();
        let outside = Fixture::new();
        let sources = BTreeMap::from([(outside.0.join("new.fc"), String::new())]);
        assert!(matches!(load_overlays(&f.0, Path::new("main.fc"), LIMITS, &sources, &NO_PACKAGES),
            Err(LoadError::OutsideRoot(_))));
        let sources = BTreeMap::from([(PathBuf::from("main.fc"), " ".repeat(4097))]);
        assert!(matches!(load_overlays(&f.0, Path::new("main.fc"), LIMITS, &sources, &NO_PACKAGES),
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

    const STD: &[StdSource] = &[
        ("greet", "import std.words\nexport fn hello() -> str = words.word()\n"),
        ("words", "export fn word() -> str = \"hi\"\n"),
        ("leaky", "import helper\n"),
    ];

    fn std_error(graph: Result<LoadedGraph, LoadError>) -> (String, String) {
        match graph {
            Err(LoadError::Import { cause, .. }) => match *cause {
                LoadError::Std { message, help } => (message, help),
                other => panic!("expected a std error, got {other:?}"),
            },
            other => panic!("expected an import error, got {:?}", other.map(|g| g.modules.len())),
        }
    }

    #[test]
    fn std_imports_come_from_the_embedded_table() {
        let f = Fixture::new();
        f.write("main.fc", "import std.greet\nfn main() {}\n");
        let g = load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD).unwrap();
        let paths: Vec<_> = g.modules.iter().map(|m| m.path.clone()).collect();
        assert_eq!(paths[1], std_library::std_path("greet"));
        assert_eq!(paths[2], std_library::std_path("words"));
        assert_eq!(g.modules[2].source, STD[1].1);
        let snapshot = graph_snapshot(&g, &f.0).expect("std modules have snapshot keys");
        assert!(snapshot.contains_key(std_library::std_path("words").as_path()));
    }

    #[test]
    fn std_imports_fail_with_located_reasons() {
        let f = Fixture::new();
        f.write("main.fc", "import std.gret\n");
        assert_eq!(std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD)),
            ("no std module `gret`".into(), "did you mean `std.greet`?".into()));
        assert_eq!(std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, &[])).1, "this compiler ships no std modules yet");
        f.write("main.fc", "import std.sqlit\n");
        assert_eq!(std_error(f.load(LIMITS)).1, "did you mean `std.sqlite`?");
        f.write("main.fc", "import std.greet.deep\n");
        assert_eq!(std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD)).0,
            "`std.greet.deep` can't name a std module");
        f.write("main.fc", "import std.leaky\n");
        f.write("helper.fc", "");
        let leaky = std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD));
        assert_eq!(leaky.0, "a std module can't import `helper`");
        f.write("main.fc", "import std.greet\n");
        fs::create_dir(f.0.join("std")).unwrap();
        f.write("std/greet.fc", "");
        assert_eq!(std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD)).0,
            "`std` is reserved for the standard library, so std/greet.fc can't be imported");
    }

    #[test]
    fn cycle_and_missing_import_fail() {
        let f = Fixture::new();
        f.write("main.fc", "import a\n");
        assert!(matches!(f.load(LIMITS), Err(LoadError::Import { .. })));
        f.write("a.fc", "import main\n");
        match f.load(LIMITS) {
            Err(LoadError::Cycle { message, .. }) =>
                assert_eq!(message, "these imports form a cycle: main.fc:1 imports a, a.fc:1 imports main"),
            _ => panic!("expected a cycle"),
        }
    }

    /// The module path and span of an import that couldn't be followed.
    fn failed_import(graph: Result<LoadedGraph, LoadError>) -> (String, Span) {
        match graph {
            Err(LoadError::Import { module, span, .. }) => (module, span),
            other => panic!("expected an import error, got {:?}", other.map(|g| g.modules.len())),
        }
    }

    #[test]
    fn groups_under_a_namespace_list_modules() {
        let f = Fixture::new();
        // `std` is never a module: the braces list std modules.
        f.write("main.fc", "import std.{greet, words}
fn main() {}
");
        let g = load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD).unwrap();
        let imports = &g.modules[0].declarations.imports;
        assert_eq!(imports.iter().map(|i| (i.path.qualified(), i.selection.clone())).collect::<Vec<_>>(),
            vec![("std.greet".into(), ImportSelection::Module), ("std.words".into(), ImportSelection::Module)]);
        assert_eq!((imports[0].span, imports[1].span), (Span::new(12, 17), Span::new(19, 24)));
        assert_eq!(g.modules[0].dependencies.len(), 2);
        assert_eq!(g.modules.len(), 3, "std.words, which std.greet imports too, is loaded once");
        // A folder without a file beside it is a namespace too.
        fs::create_dir(f.0.join("geo")).unwrap();
        f.write("geo/shapes.fc", "export fn area() -> int = 1
");
        f.write("geo/units.fc", "export fn metre() -> int = 1
");
        f.write("main.fc", "import geo.{\n    shapes,\n    units,\n}\nfn main() {}\n");
        let g = f.load(LIMITS).unwrap();
        let paths: Vec<_> = g.modules[0].declarations.imports.iter().map(|i| i.path.qualified()).collect();
        assert_eq!(paths, ["geo.shapes", "geo.units"]);
        // A name that is no module is reported at the name, as its module.
        f.write("main.fc", "import geo.{shapes, area}\n");
        assert_eq!(failed_import(f.load(LIMITS)), ("geo.area".into(), Span::new(20, 24)));
        f.write("main.fc", "import std.{greet, nope}\n");
        assert_eq!(std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD)).0, "no std module `nope`");
    }

    #[test]
    fn groups_after_a_module_keep_their_meaning() {
        let f = Fixture::new();
        fs::create_dir(f.0.join("geo")).unwrap();
        f.write("geo/shapes.fc", "export fn area() -> int = 1\n");
        // `geo.fc` beside the folder: the braces name its exports, even one
        // named like a module in the folder.
        f.write("geo.fc", "export fn shapes() -> int = 2\n");
        f.write("main.fc", "import geo.{shapes}\nfn main() {}\n");
        let g = f.load(LIMITS).unwrap();
        let import = &g.modules[0].declarations.imports[0];
        assert_eq!(import.path.qualified(), "geo");
        assert!(matches!(&import.selection, ImportSelection::Names(n) if n[0].name == "shapes"));
        assert_eq!(g.modules.len(), 2);
        // No file and no folder: still "no module `nowhere`", not a group.
        f.write("main.fc", "import nowhere.{a, b}\n");
        assert_eq!(failed_import(f.load(LIMITS)).0, "nowhere");
        // A two-level std path is no namespace; its old error stands.
        f.write("main.fc", "import std.greet.{hello}\n");
        let g = load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD).unwrap();
        assert_eq!(g.modules[0].declarations.imports[0].path.qualified(), "std.greet");
        f.write("main.fc", "import std.greet.deep.{x}\n");
        assert_eq!(std_error(load_with_std(&f.0, Path::new("main.fc"), LIMITS, STD)).0,
            "`std.greet.deep` can't name a std module");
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
        std_library::module_key(previous_root, &m.path).map(|p| (p, m))
    ).collect();
    current.modules.iter().map(|m| {
        std_library::module_key(current_root, &m.path)
            .and_then(|p| old.get(p))
            .is_none_or(|prior| {
                prior.source != m.source ||
                    prior.dependencies.len() != m.dependencies.len() ||
                    prior.dependencies.iter().zip(&m.dependencies).any(|(&a, &b)| {
                        let old_path = previous.modules.get(a)
                            .and_then(|d| std_library::module_key(previous_root, &d.path));
                        let new_path = current.modules.get(b)
                            .and_then(|d| std_library::module_key(current_root, &d.path));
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
            root: PathBuf::from("/root"),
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
        let path = std_library::module_key(root, &module.path)?;
        let dependencies = module.dependencies.iter().map(|&id|
            std_library::module_key(root, &graph.modules.get(id)?.path)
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
