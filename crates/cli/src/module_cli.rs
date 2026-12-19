//! Explicit experimental entry point; existing check JSON contracts are unchanged.
use std::path::Path;
use fastc_syntax::{SourceFile, module_graph::GraphLimits,
    module_loader::{load, load_project, LoadedGraph, LoadLimits, LoadError}};

const LIMITS: LoadLimits = LoadLimits {
    graph: GraphLimits { nodes: 256, edges: 4096, depth: 64 },
    source_bytes: 8 * 1024 * 1024,
};

pub(super) fn check(args: &[String]) -> i32 {
    let [root, entry] = args else {
        eprintln!("usage: fastc check-modules <root> <entry>");
        return 2;
    };
    frontend(root, entry).map_or_else(|code| code, |_| 0)
}

pub(super) fn explain(args: &[String]) -> i32 {
    let [root, entry] = args else {
        eprintln!("usage: fastc explain-modules <root> <entry>");
        return 2;
    };
    match frontend(root, entry) {
        Ok(prog) => { print!("{}", emit(&prog)); 0 }
        Err(code) => code,
    }
}

pub(super) fn build(args: &[String]) -> i32 {
    let partitioned = cfg!(feature = "research-controls")
        && args.last().is_some_and(|a| a == "--partitioned");
    let args = if partitioned { &args[..args.len()-1] } else { args };
    let (root, entry, out, mode) = match args {
        [root, entry, flag, out] if flag == "-o" =>
            (root, entry, out, super::Mode::Release),
        [root, entry, flag, out, debug] if flag == "-o" && debug == "--debug" =>
            (root, entry, out, super::Mode::Debug),
        _ => {
            eprintln!("usage: fastc build-modules <root> <entry> -o <out> [--debug]");
            return 2;
        }
    };
    if partitioned {
        return build_cached_partitions(root, entry, mode, Path::new(out))
            .map_or_else(|code| code, |_| 0);
    }
    let prog = match frontend(root, entry) {
        Ok(prog) => prog,
        Err(code) => return code,
    };
    super::build_c(&emit(&prog), mode, Path::new(out)).map_or_else(|code| code, |_| 0)
}

pub(super) fn run(args: &[String]) -> i32 {
    let [root, entry, rest @ ..] = args else {
        eprintln!("usage: fastc run-modules <root> <entry> [--debug] [-- args…]");
        return 2;
    };
    let (mode, rest) = if rest.first().is_some_and(|a| a == "--debug") {
        (super::Mode::Debug, &rest[1..])
    } else {
        (super::Mode::Release, rest)
    };
    let prog_args = match rest {
        [] => rest,
        [separator, tail @ ..] if separator == "--" => tail,
        _ => {
            eprintln!("error: program arguments must follow --");
            return 2;
        }
    };
    let c = match cached_emit(load(Path::new(root), Path::new(entry), LIMITS)) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match super::executable_cache::get_or_build(&c, mode) {
        Ok(bin) => super::exec(&bin, Path::new(entry), prog_args),
        Err(code) => code,
    }
}

/// Automatic local module mode uses the entry's containing directory as root.
pub(super) fn automatic(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<String, i32>> {
    automatic_frontend(path, source, parsed).map(|result| result.map(|prog| emit(&prog)))
}

/// Research-only C output for the generated-frame scheduler harness.
pub(super) fn automatic_frame_bounds(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<String, i32>> {
    automatic_frontend(path, source, parsed).map(|result| result.map(|prog|
        fastc_emit_c::emit_with_reservation_metadata(&prog.hir, "<module graph>",
            super::emit_options(), &prog.paths)))
}

pub(super) fn automatic_frontend(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<ModuleProgram, i32>> {
    Some(check_graph(automatic_graph(path, source, parsed)?))
}

/// A checked program, its C, and which of its functions the entry file
/// defines.
pub(super) type Explained = (fastc_check::hir::HProgram, String, Vec<bool>);

/// A module program as `fastc explain resources` reads it.
pub(super) fn automatic_explained(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<Explained, i32>> {
    Some(automatic_frontend(path, source, parsed)?.map(|prog| {
        let c = emit(&prog);
        let entry = std::fs::canonicalize(path).ok();
        let own = prog.hir.fns.iter().map(|f| prog.paths.get(&f.name)
            .is_some_and(|p| std::fs::canonicalize(p).ok() == entry)).collect();
        (prog.hir, c, own)
    }))
}

/// The files of the project's own modules that the file at `path` imports,
/// directly or not: no std module, no package's. Empty when it imports
/// nothing or its imports don't load; building it reports why.
pub(super) fn project_imports(path: &str, source: &str, parsed: ParsedEntry) -> Vec<std::path::PathBuf> {
    match automatic_graph(path, source, parsed) {
        Some(Ok(graph)) => graph.modules.into_iter().skip(1)
            .map(|m| m.path)
            .filter(|p| !fastc_syntax::std_library::is_std(p) && !fastc_syntax::packages::is_package(p))
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) type ParsedEntry = (fastc_syntax::ast::Program, fastc_syntax::module_decl::ModuleDeclarations, Vec<fastc_syntax::Diagnostic>);

pub(super) fn automatic_graph(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<LoadedGraph, LoadError>> {
    let (program, declarations, diagnostics) = parsed;
    if declarations.imports.is_empty() && declarations.exports.is_empty() {
        return None;
    }
    let entry = Path::new(path);
    if !diagnostics.is_empty() {
        return Some(Err(LoadError::Syntax {
            path: entry.to_path_buf(), source: source.to_owned(), diagnostics,
        }));
    }
    let folder = entry.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = Path::new(entry.file_name()?);
    // A file in a project's folder, checked alone, resolves its imports
    // from the project's root as the project's build does.
    let (root, name) = match fastc_syntax::packages::project_root(folder, None) {
        Some(project) => {
            let inside = std::fs::canonicalize(folder).ok()?.join(name);
            let relative = inside.strip_prefix(&project).ok()?.to_path_buf();
            (project, relative)
        }
        None => (folder.to_path_buf(), name.to_path_buf()),
    };
    let packages = match super::package_cli::project_packages(&root) {
        Ok(found) => found.unwrap_or_default(),
        Err((message, help)) => return Some(Err(LoadError::Package { message, help })),
    };
    let started = std::time::Instant::now();
    let graph = load_project(&root, &name, LIMITS, Some((source.to_owned(), program, declarations)), &packages);
    super::timing("module_load", started);
    Some(graph)
}

pub(super) struct ModuleProgram {
    hir: fastc_check::hir::HProgram,
    paths: std::collections::HashMap<String, String>,
}

/// The C of a test binary (ADR 0052).
pub(super) fn emit_tests(prog: &ModuleProgram) -> String {
    let options = fastc_emit_c::EmitOptions { tests: true, ..super::emit_options() };
    fastc_emit_c::emit_with_function_paths(&prog.hir, "<module graph>", options, &prog.paths)
}

fn emit(prog: &ModuleProgram) -> String {
    let started = std::time::Instant::now();
    let c = fastc_emit_c::emit_with_function_paths(&prog.hir, "<module graph>", super::emit_options(), &prog.paths);
    super::timing("emit", started);
    c
}

// Stable development policy: amortize native startup for tiny modules,
 // but bound recompilation for medium and heavy modules. No edit-history
 // dependency: body-only edits that preserve function counts keep the layout.
fn planned_group(modules: usize, functions: usize) -> usize {
    if modules <= 16 { return 1; }
    let average = functions.div_ceil(modules);
    if average <= 2 { 8 } else if average <= 8 { 4 } else { 2 }
}

fn partitions(prog: &ModuleProgram, requested_group: Option<usize>) -> Option<Vec<String>> {
    let paths: std::collections::BTreeSet<_> = prog.paths.values().collect();
    if paths.len() < 2 { return None; }
    let group_size = requested_group.unwrap_or_else(|| planned_group(paths.len(), prog.paths.len()));
    let groups: std::collections::BTreeMap<_, _> = paths.into_iter().enumerate()
        .map(|(i, path)| (path, i / group_size)).collect();
    let owners: Vec<_> = prog.hir.fns.iter().map(|f| {
        prog.paths.get(&f.name).and_then(|path| groups.get(path)).copied()
    }).collect::<Option<_>>()?;
    let count = groups.len().div_ceil(group_size);
    fastc_emit_c::emit_partitions(&prog.hir, "<module graph>", super::emit_options(),
        &prog.paths, &owners, count)
}

fn build_cached_partitions(root: &str, entry: &str, mode: super::Mode, out: &Path) -> Result<(), i32> {
    let started = std::time::Instant::now();
    let graph = load(Path::new(root), Path::new(entry), LIMITS)
        .map_err(|error| { report_load(&error); 1 })?;
    super::timing("partition_graph_load", started);
    let requested_group = if cfg!(feature = "research-controls") {
        match std::env::var("FASTC_PARTITION_GROUP") {
            Ok(value) => Some(value.parse::<usize>().ok().filter(|n| (1..=64).contains(n)).ok_or_else(|| { eprintln!("error: FASTC_PARTITION_GROUP must be 1..=64"); 2 })?),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => { eprintln!("error: invalid FASTC_PARTITION_GROUP"); return Err(2); }
        }
    } else { None };
    let mut identity = graph_identity(&graph);
    identity.field(b"partition-group", &(requested_group.unwrap_or(0) as u64).to_le_bytes());
    let binary = super::executable_cache::partition_binary(identity.as_bytes(), mode, |artifact| {
        let started = std::time::Instant::now();
        let prog = check_loaded_graph(&graph)?;
        super::timing("partition_check", started);
        if std::env::var_os("FASTC_TIMING_FILE").is_some() {
            let snapshot_started = std::time::Instant::now();
            if let Some(snapshot) = fastc_check::SemanticSnapshot::capture(&graph, &prog.hir,
                &vec![fastc_check::effects::ExecutionEffects::default(); prog.hir.fns.len()], LIMITS.graph) {
                if let Some(bytes) = snapshot.encode(32 * 1024 * 1024) {
                    if let Some(entry) = graph.modules.first() {
                        if let Ok(Some(prior)) = super::executable_cache::exchange_semantic_snapshot(
                            &entry.path, &bytes, 32 * 1024 * 1024) {
                            if let Some(previous) = fastc_check::SemanticSnapshot::decode(&prior, 32 * 1024 * 1024, LIMITS.graph) {
                                if let Some(changes) = previous.compare(&snapshot, LIMITS.graph) {
                                    if std::env::var_os("FASTC_TIMING_FILE").is_some() {
                                        eprintln!("semantic advisory: {} affected / {} modules",
                                            changes.iter().filter(|c| c.affected).count(), changes.len());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            super::timing("partition_snapshot", snapshot_started);
        }
        let started = std::time::Instant::now();
        let units = partitions(&prog, requested_group);
        super::timing("partition_emit", started);
        if let Some(units) = units {
            link_partitions(&units, mode, artifact)
        } else {
            super::build_c(&emit(&prog), mode, artifact)
        }
    })?;
    let report = |e: std::io::Error| { eprintln!("error: partition output: {e}"); 1 };
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(report)?;
    let stage = super::NativeStage::new(parent).map_err(report)?;
    let artifact = stage.path.join("artifact");
    std::fs::copy(binary, &artifact).map_err(report)?;
    std::fs::rename(artifact, out).map_err(report)
}

fn link_partitions(units: &[String], mode: super::Mode, out: &Path) -> Result<(), i32> {
    let report = |e: std::io::Error| { eprintln!("error: partition build: {e}"); 1 };
    use super::executable_cache::{ObjectProbe, probe_partition_object, compile_partition_object};
    let runtime_started = std::time::Instant::now();
    let mut objects = super::runtime_objects(mode).map_err(|e| { eprintln!("{e}"); 1 })?;
    super::timing("partition_runtime_objects", runtime_started);
    let identity = super::executable_cache::runtime_identity(mode)?;
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    let started = std::time::Instant::now();
    let probe_started = std::time::Instant::now();
    let mut slots = vec![None; units.len()];
    let mut misses = Vec::new();
    for (index, unit) in units.iter().enumerate() {
        match probe_partition_object(unit, &identity)? {
            ObjectProbe::Hit(path) => slots[index] = Some(path),
            ObjectProbe::Miss(job) => misses.push((index, unit, job)),
        }
    }
    super::timing("partition_object_probe", probe_started);
    // Workers consume only misses. Preserve original link order regardless
    // of completion order, and retain the locked cache recheck.
    let queue = std::sync::Mutex::new(misses.into_iter());
    let count = queue.lock().map_err(|_| 1)?.len().min(workers);
    let compiled = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..count).map(|_| {
            let queue = &queue;
            scope.spawn(move || {
                let mut done = Vec::new();
                loop {
                    let next = queue.lock().map_err(|_| 1)?.next();
                    let Some((index, unit, job)) = next else { break };
                    let (path, _) = compile_partition_object(unit, mode, job)?;
                    done.push((index, path));
                }
                Ok::<_, i32>(done)
            })
        }).collect();
        handles.into_iter().map(|h| h.join().map_err(|_| 1).and_then(|r| r))
            .collect::<Result<Vec<_>, i32>>()
    })?;
    for (index, path) in compiled.into_iter().flatten() { slots[index] = Some(path); }
    for slot in slots { objects.push(slot.ok_or(1)?); }
    super::timing("partition_objects", started);
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(report)?;
    let stage = super::NativeStage::new(parent).map_err(report)?;
    let artifact = stage.path.join("artifact");
    let mut cmd = std::process::Command::new(super::cc());
    cmd.args(super::cflags(mode));
    if matches!(mode, super::Mode::Release) && cfg!(target_os = "linux") {
        cmd.arg("-Wl,--gc-sections");
    }
    if cfg!(target_os = "linux") {
        cmd.args(["-pie", "-Wl,-z,relro,-z,now,-z,noexecstack"]);
    }
    let started = std::time::Instant::now();
    // Every unit starts with the same extern prelude, so any one lists the libraries.
    let first = units.first().map_or("", String::as_str);
    let links = super::extern_build::c_links(first).into_iter().map(|lib| format!("-l{lib}"));
    let output = cmd.args(objects).args(super::extern_build::library_dirs(first).1).args(links).arg("-lm").arg("-o").arg(&artifact).output().map_err(report)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        match super::extern_build::explain(first, &stderr) {
            Some(errors) => eprintln!("{}", errors.join("\n\n")),
            None => eprintln!("{stderr}"),
        }
        return Err(1);
    }
    super::timing("partition_link", started);
    std::fs::rename(artifact, out).map_err(report)
}

fn frontend(root: &str, entry: &str) -> Result<ModuleProgram, i32> {
    check_graph(load(Path::new(root), Path::new(entry), LIMITS))
}

/// The API of each table the program passes to `serve`, from checking
/// it: nothing is built or run. None when it imports nothing.
pub(super) fn served(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<Vec<Result<fastc_check::api::Api, String>>, i32>> {
    Some(check_graph(automatic_graph(path, source, parsed)?).map(|p| p.hir.served))
}

/// Every std.log call `path`'s program makes, std's included, from
/// checking it; `None` when it imports nothing.
pub(super) fn logged(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<Vec<fastc_check::hir::LogEvent>, i32>> {
    Some(check_graph(automatic_graph(path, source, parsed)?).map(|p| p.hir.log_events))
}

fn check_graph(result: Result<LoadedGraph, LoadError>) -> Result<ModuleProgram, i32> {
    let graph = match result {
        Ok(graph) => graph,
        Err(error) => {
            report_load(&error);
            return Err(1);
        }
    };
    check_loaded_graph(&graph)
}

fn check_loaded_graph(graph: &LoadedGraph) -> Result<ModuleProgram, i32> {
    let started = std::time::Instant::now();
    let checked = fastc_check::check_modules(graph);
    super::timing("frontend", started);
    match checked {
        Ok(prog) => {
            let paths = graph.modules.iter().flat_map(|m| {
                m.program.fns.iter().map(move |_| m.path.to_string_lossy().into_owned())
            }).enumerate().map(|(i, path)| (prog.fns[i].name.clone(), path)).collect();
            Ok(ModuleProgram { hir: prog, paths })
        },
        Err(diagnostics) => {
            report_module_diagnostics(graph, &diagnostics);
            Err(1)
        }
    }
}

fn report_module_diagnostics(graph: &LoadedGraph, diagnostics: &[fastc_check::ModuleDiagnostic]) {
    for d in diagnostics.iter().take(30) {
        if let Some(m) = graph.modules.get(d.module) {
            let sf = SourceFile::new(m.path.to_string_lossy().into_owned(), m.source.clone());
            eprintln!("{}", sf.render(&d.diagnostic));
        } else {
            eprintln!("error: {}", d.diagnostic.message);
        }
    }
    if diagnostics.len() > 30 {
        eprintln!("… and {} more errors", diagnostics.len() - 30);
    }
}

/// Whether `fastc check` holds a file to a program's rule that it has
/// `fn main()`. A file that exports declarations and has no `main` is a
/// library, checked as the project's build checks its modules, unless
/// it is its project's entry (`main.fc` beside `fastc.toml`). A file
/// that exports nothing is a program: nothing could import it. A file
/// with `test` blocks has a `main` once `testing::include` has run.
/// `check-buffer` never asks for `main`: it checks a file as it is
/// being written.
pub(super) fn needs_main(path: &str, parsed: &ParsedEntry) -> bool {
    parsed.0.fns.iter().any(|f| f.name == "main") || parsed.1.exports.is_empty() || project_entry(Path::new(path))
}

/// `main.fc` in the folder of the nearest `fastc.toml`.
fn project_entry(path: &Path) -> bool {
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    path.file_name() == Some("main.fc".as_ref())
        && fastc_syntax::packages::project_root(folder, None)
            .is_some_and(|root| std::fs::canonicalize(folder).is_ok_and(|f| f == root))
}

/// Check a whole module graph from an entry file that may be a library:
/// `main` is required only when the entry declares one.
pub(super) fn automatic_validate(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<(), i32>> {
    let has_main = parsed.0.fns.iter().any(|f| f.name == "main");
    automatic_check(path, source, parsed, has_main)
}

/// Check a whole module graph from an entry file, holding it to having
/// `main` when `require_main` says so.
pub(super) fn automatic_check(path: &str, source: &str, parsed: ParsedEntry, require_main: bool) -> Option<Result<(), i32>> {
    let graph = match automatic_graph(path, source, parsed)? {
        Ok(graph) => graph,
        Err(error) => {
            report_load(&error);
            return Some(Err(1));
        }
    };
    let result = if require_main { fastc_check::check_modules(&graph).map(|_| ()) } else { fastc_check::validate_modules(&graph) };
    Some(result.map_err(|diagnostics| {
        report_module_diagnostics(&graph, &diagnostics);
        1
    }))
}

fn report_load(error: &LoadError) {
    match error.located() {
        Some((path, source, diagnostics)) => super::report(&SourceFile::new(path.to_string_lossy(), &source), &diagnostics),
        None => eprintln!("error: {error}"),
    }
}

pub(super) fn diagnostic_json(path: &str, source: &str, versioned: bool, parsed: ParsedEntry, require_main: bool) -> Option<i32> {
    let (status, diagnostics) = match automatic_graph(path, source, parsed)? {
        Ok(graph) => match if require_main { fastc_check::check_modules(&graph).map(|_| ()) } else { fastc_check::validate_modules(&graph) } {
            Ok(_) => (0, String::from("[]")),
            Err(errors) => {
                let files: Vec<_> = graph.modules.iter().map(|m|
                    SourceFile::new(m.path.to_string_lossy(), &m.source)).collect();
                let items: Vec<_> = errors.iter().map(|e|
                    files[e.module].diagnostic_json(&e.diagnostic)).collect();
                (1, format!("[{}]", items.join(",")))
            }
        },
        Err(error) => {
            report_load(&error);
            match error.located() {
                Some((path, source, diagnostics)) => (1, SourceFile::new(path.to_string_lossy(), &source).to_json(&diagnostics)),
                None => {
                    let diagnostic = fastc_syntax::Diagnostic::new(Default::default(), error.to_string());
                    (1, SourceFile::new(path, source).to_json(&[diagnostic]))
                }
            }
        }
    };
    if versioned {
        println!("{{\"schema_version\":1,\"status\":\"{}\",\"diagnostics\":{diagnostics}}}",
            if status == 0 { "ok" } else { "source_error" });
    } else {
        println!("{diagnostics}");
    }
    Some(status)
}


pub(super) fn automatic_cached(path: &str, source: &str, parsed: ParsedEntry) -> Option<Result<String, i32>> {
    Some(cached_emit(automatic_graph(path, source, parsed)?))
}

fn cached_emit(result: Result<LoadedGraph, LoadError>) -> Result<String, i32> {
    let graph = result.map_err(|error| { report_load(&error); 1 })?;
    let identity = graph_identity(&graph);
    super::executable_cache::generated_c(identity.as_bytes(), || check_graph(Ok(graph)).map(|prog| emit(&prog)))
}

fn graph_identity(graph: &LoadedGraph) -> super::artifact_identity::Manifest {
    // Absolute paths and discovery order are intentional: emitted diagnostics
    // and dense symbol IDs currently depend on both.
    let mut identity = super::artifact_identity::Manifest::new(b"ordered-module-c-v1");
    for module in &graph.modules {
        identity.field(b"path", module.path.as_os_str().as_encoded_bytes());
        identity.field(b"source", module.source.as_bytes());
        identity.field(b"dependency-count", &(module.dependencies.len() as u64).to_le_bytes());
        for dep in &module.dependencies {
            identity.field(b"dependency", &(*dep as u64).to_le_bytes());
        }
    }
    for index in &graph.order {
        identity.field(b"order", &(*index as u64).to_le_bytes());
    }
    identity.field(b"databases", fastc_data::project::identity().as_bytes());
    identity
}


// Test-only native proof: compile each partition independently, then link.
#[cfg(test)]
mod partition_native_tests {
    use super::*;
    #[test]
    fn planner_prefers_fine_grained_medium_modules() {
        assert_eq!(planned_group(11, 176), 1);
        assert_eq!(planned_group(201, 201), 8);
        assert_eq!(planned_group(201, 804), 4);
        assert_eq!(planned_group(51, 801), 2);
        assert_eq!(planned_group(201, 3201), 2);
    }
    #[test]
    #[ignore = "requires native compiler; run explicitly with GCC and Clang"]
    fn independent_units_link_and_execute() {
        let stage = super::super::NativeStage::new(&std::env::temp_dir()).unwrap();
        let root = &stage.path;
        std::fs::write(root.join("main.fc"), "import math\nfn main() { print(math.value()) }\n").unwrap();
        std::fs::write(root.join("math.fc"), "export fn value() -> int = 42\n").unwrap();
        let emit_units = || {
            let graph = load(root, Path::new("main.fc"), LIMITS).unwrap();
            let owners: Vec<_> = graph.modules.iter().enumerate()
                .flat_map(|(i, m)| std::iter::repeat_n(i, m.program.fns.len())).collect();
            let prog = check_graph(Ok(graph)).unwrap();
            fastc_emit_c::emit_partitions(&prog.hir, "<module graph>",
                fastc_emit_c::EmitOptions::default(), &prog.paths, &owners, 2).unwrap()
        };
        let mode = super::super::Mode::Release;
        super::super::prepare_cache().unwrap();
        let mut objects = super::super::runtime_objects(mode).unwrap();
        let first = emit_units();
        let cache = |unit: &str| super::super::executable_cache::partition_object(unit, mode).unwrap();
        let initial: Vec<_> = first.iter().map(|u| cache(u).0).collect();
        for (i, unit) in first.iter().enumerate() {
            assert_eq!(cache(unit), (initial[i].clone(), true));
        }
        std::fs::write(root.join("math.fc"), "export fn value() -> int = 43\n").unwrap();
        let edited = emit_units();
        assert_eq!(first[0], edited[0], "caller C must remain unchanged");
        assert_ne!(first[1], edited[1]);
        let caller = cache(&edited[0]);
        assert_eq!(caller, (initial[0].clone(), true));
        let dependency = cache(&edited[1]);
        assert_ne!(dependency.0, initial[1]);
        objects.extend([caller.0, dependency.0]);
        let binary = root.join("app");
        let output = std::process::Command::new(super::super::cc())
            .args(super::super::cflags(mode)).args(&objects)
            .arg("-lm").arg("-o").arg(&binary).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let output = std::process::Command::new(binary).output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"43\n");
    }
}
