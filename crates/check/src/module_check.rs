//! Module-aware checking with selective imports and nominal type identities.
use super::*;
use fastc_syntax::{module_decl::DefinitionKind,
    module_loader::LoadedGraph, module_symbols};
use crate::module_indices::{ModuleIndices, visible_indices};

#[derive(Debug)]
pub struct ModuleDiagnostic {
    pub module: usize,
    pub diagnostic: Diagnostic,
}

fn error(module: usize, span: Span, message: impl Into<String>) -> Vec<ModuleDiagnostic> {
    vec![ModuleDiagnostic { module, diagnostic: Diagnostic::new(span, message) }]
}

/// Where type `id` entered `module`: its definition, or the name in the
/// `import` that brought it in.
fn type_span(graph: &LoadedGraph, types: &[(usize, &ast::TypeDecl)], module: usize, id: usize, name: &str) -> Span {
    let (home, t) = types[id];
    entry_span(graph, module, home, t.name_span, name)
}

/// Where a definition of module `home` at `span`, called `name`, entered
/// `module`: there, or the name in the `import` that brought it in.
fn entry_span(graph: &LoadedGraph, module: usize, home: usize, span: Span, name: &str) -> Span {
    if home == module { return span; }
    let m = &graph.modules[module];
    let named = m.declarations.imports.iter().find_map(|import| match &import.selection {
        fastc_syntax::module_decl::ImportSelection::Names(names) =>
            names.iter().find(|n| n.bound() == name).map(|n| n.bound_span()),
        fastc_syntax::module_decl::ImportSelection::Module => None,
    });
    // Otherwise the import of the definition's module: imports and
    // dependencies are in the same order. A definition reaches a module
    // only through one, so the start of the file is never used.
    named.or_else(|| m.dependencies.iter().position(|&d| d == home).map(|i| m.declarations.imports[i].span))
        .unwrap_or_default()
}

fn id_module(types: &[(usize, &ast::TypeDecl)], id: usize) -> usize { types[id].0 }

/// How `module` imports `home`: `std.sqlite`, `lib.shapes`. A module it
/// doesn't import is named by its file.
fn module_label(graph: &LoadedGraph, module: usize, home: usize) -> String {
    let m = &graph.modules[module];
    if let Some(i) = m.dependencies.iter().position(|&d| d == home) {
        return m.declarations.imports[i].path.qualified();
    }
    let path = &graph.modules[home].path;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("module");
    if fastc_syntax::std_library::is_std(path) { format!("std.{stem}") } else { stem.to_string() }
}

fn upper_first(name: &str) -> String {
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The name a module import binds: the last segment of its path.
fn short(label: &str) -> &str { label.rsplit('.').next().unwrap_or(label) }

/// Restricted initial checker API. Unsupported module features fail closed.
pub fn check_modules(graph: &LoadedGraph) -> Result<HProgram, Vec<ModuleDiagnostic>> {
    check_graph(graph, true)
}

/// Check a module graph whose entry may be a library, for tools reading
/// its declarations (`fastc symbols`): `main` isn't required, and
/// function names in the HIR are mangled except none; read them from
/// the graph's declarations with [`declared_modules`].
pub fn check_modules_for_symbols(graph: &LoadedGraph) -> Result<HProgram, Vec<ModuleDiagnostic>> {
    check_graph(graph, false)
}

/// The module of each declared function (in `HProgram::fns` order) and of
/// each declared type (in `HProgram::types` order, `None` for the types
/// every program has) of a graph checked by [`check_modules_for_symbols`].
pub fn declared_modules(graph: &LoadedGraph) -> (Vec<usize>, Vec<Option<usize>>) {
    let (prelude, _) = fastc_syntax::parse(PRELUDE);
    let fns = graph.modules.iter().enumerate().flat_map(|(m, source)| source.program.fns.iter().map(move |_| m)).collect();
    let types = prelude.types.iter().map(|_| None)
        .chain(graph.modules.iter().enumerate().flat_map(|(m, source)| source.program.types.iter().map(move |_| Some(m)))).collect();
    (fns, types)
}

/// Validate a reusable module graph without producing an executable HIR.
pub fn validate_modules(graph: &LoadedGraph) -> Result<(), Vec<ModuleDiagnostic>> {
    check_graph(graph, false).map(|_| ())
}

/// A graph's scopes, as `collected_graph` leaves them for checking bodies.
pub(crate) struct GraphScopes<'a> {
    pub(crate) declarations: Vec<(usize, &'a ast::FnDecl)>,
    pub(crate) tables: Vec<module_symbols::ModuleSymbols>,
    indices: ModuleIndices,
    pub(crate) scopes: Vec<HashMap<String, usize>>,
    pub(crate) const_scopes: Vec<HashMap<String, usize>>,
    pub(crate) sites: Vec<crate::constant::ConstSite<'a>>,
    pub(crate) extern_scopes: Vec<HashMap<String, usize>>,
    pub(crate) qualified: Vec<HashMap<String, ModuleScope>>,
    pub(crate) type_scopes: Vec<HashMap<String, usize>>,
    pub(crate) ctor_scopes: Vec<HashMap<String, (usize, usize)>>,
    /// Each declared type's module and name, for diagnostics about it.
    pub(crate) type_sites: Vec<(usize, Span)>,
}

impl GraphScopes<'_> {
    /// Switches `module`'s names in, as each function's body needs them.
    pub(crate) fn enter(&self, c: &mut Checker<'_>, module: usize) {
        c.current_module = module;
        c.fn_index.clone_from(&self.scopes[module]);
        c.const_index.clone_from(&self.const_scopes[module]);
        c.extern_index.clone_from(&self.extern_scopes[module]);
        c.modules.clone_from(&self.qualified[module]);
        c.type_ids.clone_from(&self.type_scopes[module]);
        c.ctors.clone_from(&self.ctor_scopes[module]);
    }
}

/// Every function's body, checked in rounds until no inferred error set
/// grows, each module's scopes switched in before its functions, as
/// `bodies` does for one file.
pub(crate) fn graph_bodies<'a>(c: &mut Checker<'a>, g: &GraphScopes<'a>) -> Vec<HFn> {
    let baseline = c.diags.len();
    loop {
        let _round = crate::profile::phase("check.bodies");
        crate::types::sizes_reset();
        c.grew = false;
        c.diags.truncate(baseline);
        c.diagnostic_files.truncate(baseline);
        let mut fns = Vec::new();
        for (i, &(module, f)) in g.declarations.iter().enumerate() {
            if c.current_module != module || i == 0 {
                g.enter(c, module);
            }
            fns.push(c.function(f, i));
        }
        if !c.grew {
            c.refuse_stopped();
            break fns;
        }
    }
}

/// The source files of a graph's modules, which a checker reports in.
pub(crate) fn graph_files(graph: &LoadedGraph) -> Vec<SourceFile> {
    graph.modules.iter().map(|m| SourceFile::new(m.path.to_string_lossy().into_owned(), m.source.clone())).collect()
}

/// A checker for a graph with every declaration collected, before any
/// body is checked: `check_graph` and the self-hosting dump
/// (`selfhost.rs`) both start here, as `collected` is for one file.
pub(crate) fn collected_graph<'a>(graph: &'a LoadedGraph, files: &'a [&'a SourceFile])
    -> Result<(Checker<'a>, GraphScopes<'a>), Vec<ModuleDiagnostic>> {
    if graph.modules.is_empty() {
        return Err(error(0, Span::default(), "empty module graph"));
    }
    let tables = module_symbols::resolve(graph).map_err(|e| {
        let diagnostic = Diagnostic::new(e.span, e.message);
        vec![ModuleDiagnostic { module: e.module, diagnostic: match e.help { Some(h) => diagnostic.help(h), None => diagnostic } }]
    })?;
    let indices = ModuleIndices::new(graph, 1)
        .ok_or_else(|| error(0, Span::default(), "module index overflow"))?;
    let mut scopes = Vec::new();
    for (i, table) in tables.iter().enumerate() {
        scopes.push(visible_indices(&indices, table, DefinitionKind::Function)
            .ok_or_else(|| error(i, Span::default(), "invalid function scope"))?);
    }
    let (prelude, _) = fastc_syntax::parse(PRELUDE);
    let types: Vec<_> = prelude.types.iter().map(|t| (0, t))
        .chain(graph.modules.iter().enumerate().flat_map(|(m, source)|
            source.program.types.iter().map(move |t| (m, t)))).collect();
    let qualified = module_scopes(graph, &tables, &indices, &types)?;
    let declarations: Vec<_> = graph.modules.iter().enumerate()
        .flat_map(|(m, source)| source.program.fns.iter().map(move |f| (m, f))).collect();
    let mut c = Checker {
        files, diagnostic_files: Vec::new(), current_module: 0, slots: Default::default(), rows_for: false, through_tables: Vec::new(), sql: Default::default(),
        sigs: Vec::new(), fn_names: declarations.iter().map(|(_, f)| f.name.clone()).collect(),
        grew: false, fn_index: HashMap::new(), modules: HashMap::new(), consts: Vec::new(), const_index: HashMap::new(),
        externs: Vec::new(), extern_index: HashMap::new(), handles: Vec::new(), links: Vec::new(), type_ids: HashMap::new(),
        ctors: HashMap::new(), type_names: Vec::new(), type_c: Vec::new(), type_drop: Vec::new(), type_secret: Vec::new(),
        type_sum: Vec::new(), type_access: Vec::new(), type_without: Vec::new(), type_literal: Default::default(), known_fns: HashMap::new(), known_idx: HashMap::new(), known_in: HashMap::new(), known_std: HashMap::new(), known_types: HashMap::new(), operations: HashMap::new(), api_docs: Vec::new(), log_events: HashMap::new(), log_sites: Vec::new(), types: Vec::new(), map_keys: Vec::new(), diags: Vec::new(), unit_calls: Vec::new(),
        param_defaults: HashMap::new(), field_defaults: HashMap::new(), type_methods: HashMap::new(), handle_methods: HashMap::new(),
        type_params: Vec::new(), instances: Default::default(), type_generics: Vec::new(), overloads: HashMap::new(), type_iface: Vec::new(), type_modules: Vec::new(), json_shapes: HashMap::new(), ifaces: HashMap::new(),
        std_modules: graph.modules.iter().map(|m| fastc_syntax::std_library::is_std(&m.path)).collect(),
        impls: HashMap::new(), module_fns: Vec::new(), pending_conformance: Some(Vec::new()),
        type_error_params: Vec::new(), pending_error_args: Vec::new(),
    };
    let mut type_scopes = Vec::new();
    let mut ctor_scopes = Vec::new();
    for (module, table) in tables.iter().enumerate() {
        let mut names = visible_indices(&indices, table, DefinitionKind::Type)
            .ok_or_else(|| error(module, Span::default(), "invalid type scope"))?;
        if let Some(user) = names.insert("InvalidUtf8".into(), 0) {
            let span = type_span(graph, &types, module, user, "InvalidUtf8");
            return Err(vec![ModuleDiagnostic { module, diagnostic: Diagnostic::new(span, "`InvalidUtf8` is already a type every program has").help("rename this type") }]);
        }
        let mut ctors = HashMap::new();
        // A constant named like a case would hide it in expressions.
        let consts = visible_indices(&indices, table, DefinitionKind::Constant).unwrap_or_default();
        let mut ordered: Vec<_> = names.iter().collect();
        ordered.sort_by_key(|(_, id)| **id);
        for (name, &id) in ordered {
            let (_, t) = types[id];
            if !name.starts_with(|ch: char| ch.is_ascii_uppercase()) {
                return Err(vec![ModuleDiagnostic { module, diagnostic: Diagnostic::new(type_span(graph, &types, module, id, name), "type names start with an uppercase letter").help(format!("write `type {}(…)`", upper_first(name))) }]);
            }
            // Each case and where to report it: at the case in a type
            // defined here, else where the type was imported.
            let variants: Vec<(String, Span)> = match &t.body {
                ast::TypeBody::Record(_) => vec![(name.clone(), type_span(graph, &types, module, id, name))],
                ast::TypeBody::Sum(vs) => vs.iter().map(|v| (v.name.clone(),
                    if id_module(&types, id) == module { v.span } else { type_span(graph, &types, module, id, name) })).collect(),
                ast::TypeBody::Interface(_) => Vec::new(),
            };
            let record = matches!(&t.body, ast::TypeBody::Record(_));
            for (tag, (variant, span)) in variants.into_iter().enumerate() {
                let taken = ctors.get(&variant).map(|&(other, _): &(usize, usize)| other);
                let both_here = taken.is_some_and(|o| id_module(&types, id) == module && id_module(&types, o) == module);
                let type_named = names.contains_key(&variant) && !(record && variant == *name);
                let problem = if let Some(p) = crate::types::lowercase_variant(&variant) {
                    Some((p, span))
                } else if type_named {
                    crate::types::case_clash(&variant, name, true, None).map(|p| (p, span))
                } else if let Some(&f) = scopes[module].get(&variant) {
                    let (home, decl) = declarations[f];
                    let message = if record {
                        (format!("`{variant}` is both a type and a function"), "rename the type or the function".to_string())
                    } else {
                        (format!("`{variant}` is both a case of `{name}` and a function"), "rename the case or the function".to_string())
                    };
                    Some((message, entry_span(graph, module, home, decl.name_span, &variant)))
                } else if consts.contains_key(&variant) {
                    Some(((format!("`{variant}` is both a case of `{name}` and a constant"),
                        "rename the case or the constant".to_string()), span))
                } else if both_here {
                    // Two types defined here: as in a single file.
                    crate::types::case_clash(&variant, name, false, taken.map(|o| types[o].1.name.as_str())).map(|p| (p, span))
                } else if let Some(other) = taken {
                    let first: &str = &types[other].1.name;
                    // Suggest qualifying a type that was imported, not one defined here.
                    let (home, ty) = if id_module(&types, id) != module { (id_module(&types, id), name.as_str()) } else { (id_module(&types, other), first) };
                    let qualify = module_label(graph, module, home);
                    Some(((format!("`{variant}` is a case of both `{first}` and `{name}`, so they can't both be imported by name here"),
                        format!("import one of them as a module instead: `import {qualify}`, then write `{}.{ty}` and `{}.{variant}(…)`",
                            short(&qualify), short(&qualify))), span))
                } else {
                    None
                };
                if let Some(((message, help), span)) = problem {
                    let mut diags = error(module, span, message);
                    diags[0].diagnostic = diags[0].diagnostic.clone().help(help);
                    return Err(diags);
                }
                ctors.insert(variant.clone(), (id, tag));
            }
        }
        type_scopes.push(names);
        ctor_scopes.push(ctors);
    }
    let module_keys = module_keys(graph);
    for (module, m) in graph.modules.iter().enumerate() {
        c.collect_handles(&m.program, module);
        if m.path.starts_with("<pkg>") {
            c.sql.packages.insert(module);
        }
        c.database_default(module, &m.program.database);
    }
    // std.memory's `Block[T]` is a type of its own (ADR 0067 O6), known
    // before the signatures that name it are read.
    for (id, &(module, t)) in types.iter().enumerate() {
        let path = &graph.modules[module].path;
        if t.builtin.is_some() && fastc_syntax::std_library::is_std(path) {
            let stem = path.file_stem().and_then(|s| s.to_str());
            if t.name == "Block" && stem == Some("memory") {
                c.known_types.insert(crate::builtins::KnownType::Block, id);
            } else if t.name == "Secret" && stem == Some("secret") {
                c.known_types.insert(crate::builtins::KnownType::Secret, id);
            }
        }
    }
    c.collect_module_types(&types, &type_scopes, &qualified, &module_keys);
    if !c.diags.is_empty() { return Err(module_diagnostics(c)); }
    for &(module, f) in &declarations {
        c.current_module = module;
        c.type_ids.clone_from(&type_scopes[module]);
        c.ctors.clone_from(&ctor_scopes[module]);
        c.modules.clone_from(&qualified[module]);
        c.collect_signature(f);
        let mut seen = std::collections::BTreeSet::new();
        for p in &f.params {
            if !seen.insert(&p.name) {
                c.err(p.span, format!("parameter `{}` appears twice", p.name), "");
            }
        }
    }
    for (module, m) in graph.modules.iter().enumerate() {
        if m.program.predicates.is_empty() {
            continue;
        }
        c.current_module = module;
        c.type_ids.clone_from(&type_scopes[module]);
        c.ctors.clone_from(&ctor_scopes[module]);
        c.modules.clone_from(&qualified[module]);
        c.collect_predicates(module, &m.program.predicates);
    }
    for table in &tables {
        for members in table.overloads.values() {
            let members: Vec<usize> = members.iter().filter_map(|d| indices.index(*d)).collect();
            c.overloads.insert(members[0], members);
        }
    }
    let groups: Vec<Vec<usize>> = c.overloads.values().cloned().collect();
    for group in groups {
        let spans: Vec<(usize, Span)> = group.iter().map(|&i| (declarations[i].0, declarations[i].1.name_span)).collect();
        c.check_overloads(&group, &declarations[group[0]].1.name, &spans);
    }
    let exported = |module: usize| -> HashMap<String, usize> {
        tables[module].exports.iter().filter(|(_, d)| d.kind == DefinitionKind::Function)
            .filter_map(|(name, d)| indices.index(*d).map(|i| (name.clone(), i))).collect()
    };
    let prelude_types = prelude.types.len();
    for (id, &(module, _)) in types.iter().enumerate().skip(prelude_types) {
        c.type_methods.insert(id, exported(module));
    }
    let handle_modules: Vec<usize> = c.handles.iter().map(|h| h.module).collect();
    for (id, module) in handle_modules.into_iter().enumerate() {
        c.handle_methods.insert(id, exported(module));
    }
    c.module_fns = tables.iter().map(|t| t.local.iter().filter(|(_, d)| d.kind == DefinitionKind::Function)
        .filter_map(|(name, d)| indices.index(*d).map(|i| (name.clone(), i))).collect()).collect();
    c.check_pending_conformance();
    let marked: Vec<crate::builtins::Declared> = graph.modules.iter().enumerate().map(|(module, m)| crate::builtins::Declared {
        module,
        std: fastc_syntax::std_library::is_std(&m.path).then(|| m.path.file_stem().and_then(|s| s.to_str())).flatten(),
        fns: declarations.iter().enumerate().filter(|(_, d)| d.0 == module).map(|(i, d)| (i, d.1)).collect(),
        types: types.iter().enumerate().filter(|(_, t)| t.0 == module).map(|(id, t)| (id, t.1)).collect(),
    }).collect();
    c.resolve_builtins(&marked);
    c.link_defaults(declarations.iter().enumerate().map(|(i, &(module, f))| (i, f, module)),
        types.iter().enumerate().map(|(id, &(module, t))| (id, t, module)),
        |module, name| scopes[module].get(name).copied());
    // Each module's C functions are its own: never exported (ADR 0042).
    let mut extern_scopes = Vec::new();
    for (module, m) in graph.modules.iter().enumerate() {
        c.current_module = module;
        c.fn_index.clone_from(&scopes[module]);
        c.extern_index.clear();
        c.collect_externs(&m.program, module);
        extern_scopes.push(std::mem::take(&mut c.extern_index));
    }
    // Constants (ADR 0116), computed before any body reads one.
    let mut const_scopes = Vec::new();
    for (module, table) in tables.iter().enumerate() {
        const_scopes.push(visible_indices(&indices, table, DefinitionKind::Constant)
            .ok_or_else(|| error(module, Span::default(), "invalid constant scope"))?);
    }
    let sites: Vec<_> = graph.modules.iter().enumerate().flat_map(|(m, source)| source.program.consts.iter().map(move |k| (m, k))).collect();
    c.fold_constants(&sites, &crate::constant::ConstScopes { scopes: &const_scopes, qualified: &qualified });
    let type_sites = types.iter().map(|&(module, t)| (module, t.name_span)).collect();
    Ok((c, GraphScopes { declarations, tables, indices, scopes, const_scopes, sites, extern_scopes, qualified, type_scopes, ctor_scopes, type_sites }))
}

/// Each module's key (`LoadedGraph::module_key`), in hexadecimal.
fn module_keys(graph: &LoadedGraph) -> Vec<String> {
    (0..graph.modules.len()).map(|m| graph.module_key(m).iter().map(|b| format!("{b:02x}")).collect()).collect()
}

fn check_graph(graph: &LoadedGraph, require_main: bool) -> Result<HProgram, Vec<ModuleDiagnostic>> {
    let collecting = crate::profile::phase("check.collect");
    let sources = graph_files(graph);
    let files: Vec<_> = sources.iter().collect();
    let (mut c, g) = collected_graph(graph, &files)?;
    let declarations = g.declarations.clone();
    let sites = g.sites.clone();
    let (tables, indices) = (&g.tables, &g.indices);
    drop(collecting);
    let mut fns = graph_bodies(&mut c, &g);
    for (i, &(module, f)) in declarations.iter().enumerate() {
        c.current_module = module;
        let sig = &c.sigs[i];
        if sig.infer && sig.errs.as_ref().is_some_and(|e| e.is_empty())
            && !fastc_syntax::testing::is_test_function(&f.name) {
            c.err(f.fails.as_ref().map(|x| x.span).unwrap_or(f.name_span),
                format!("`{}` never fails", f.name), "remove the `!`");
        }
    }
    c.current_module = 0;
    let main = match tables[0].local.get("main")
        .filter(|id| id.kind == DefinitionKind::Function)
        .and_then(|id| indices.index(*id)) {
        Some(i) => {
            c.current_module = declarations[i].0;
            c.check_main_signature(i, declarations[i].1.name_span);
            i
        }
        None => {
            if require_main { c.current_module = 0; c.no_main(); }
            0
        }
    };
    c.check_route_tables(&fns);
    let served = c.write_api(&mut fns);
    c.name_overloads(&mut fns);
    if c.diags.is_empty() {
        // Unique internal names for native emission; call indices remain unchanged.
        let module_keys = module_keys(graph);
        for (i, f) in fns.iter_mut().enumerate() {
            if !require_main || i != main {
                let (module, _) = declarations[i];
                // Injective encoding of the module's path in the project
                // (`LoadedGraph::module_key`). Unlike a dense graph index,
                // this survives unrelated declaration edits; unlike the
                // absolute path, it doesn't depend on where the project is.
                f.name = format!("fcmod_{}_{}", module_keys[module], f.name);
            }
        }
        // Constructor symbols are globally unique; HIR references use type/tag IDs.
        for t in c.types.iter_mut().skip(1) {
            for (tag, v) in t.variants.iter_mut().enumerate() {
                v.c = format!("FCModuleVariant{}_{tag}_{}", t.c, v.name);
            }
        }
        let roots = declarations.iter().enumerate()
            .filter(|&(i, (_, f))| require_main && i == main || fastc_syntax::testing::is_test_function(&f.name));
        let unshown_errors = c.unshown_errors(&fns, roots.map(|(i, &(module, _))| (i, module)).collect::<Vec<_>>());
        let generics = crate::profile::phase("check.generic");
        let templates: Vec<bool> = c.sigs.iter().map(|s| !s.generics.is_empty()).collect();
        let derive = c.derive();
        let base = templates.len();
        let fns = match generic::instantiate(fns, &templates, &mut std::mem::take(&mut c.instances), &c.impls, derive.as_ref()) {
            Ok(_) if crate::types::take_too_large() => {
                let (module, span) = declarations.first().map_or((0, Default::default()), |&(m, f)| (m, f.name_span));
                c.current_module = module;
                c.err(span, format!("a copy of a generic function here has a value whose type is too large: more than {} parts", crate::types::TYPE_PARTS_LIMIT),
                    "name the parts with a record type, `type Pair(a: …, b: …)`, or hold repeated parts in an array");
                return Err(module_diagnostics(c));
            }
            Ok(fns) if {
                let (module, span) = declarations.first().map_or((0, Default::default()), |&(m, f)| (m, f.name_span));
                let before = std::mem::replace(&mut c.current_module, module);
                let refused = c.refuse_large_copies(&fns[base.min(fns.len())..], span);
                if !refused {
                    c.current_module = before;
                }
                refused
            } => return Err(module_diagnostics(c)),
            Ok(mut fns) => {
                c.refuse_kept_unit(&fns, base);
                if !c.diags.is_empty() {
                    return Err(module_diagnostics(c));
                }
                if let Err(t) = generic::concrete_types(&mut fns, &mut c.types) {
                    let name = c.types[t].name.clone();
                    let (module, span) = if let Some(&site) = g.type_sites.get(t) {
                        site
                    } else {
                        declarations.first().map_or((0, Default::default()), |&(m, f)| (m, f.name_span))
                    };
                    c.current_module = module;
                    c.err(span, crate::types::type_copies_too_many(&name), crate::types::TYPE_COPIES_HELP);
                    return Err(module_diagnostics(c));
                }
                fns
            }
            Err(generic::Refused::Endless(i)) => {
                let (module, f) = declarations[i];
                c.current_module = module;
                c.err(f.name_span, format!("copying `{}` never ends: each copy needs a new type", f.name), "call it with the same type parameters it was given");
                return Err(module_diagnostics(c));
            }
            Err(generic::Refused::TooLarge(i)) => {
                let (module, f) = declarations[i];
                c.current_module = module;
                c.err(f.name_span, crate::types::copies_too_large(&f.name), crate::types::COPIES_TOO_LARGE_HELP);
                return Err(module_diagnostics(c));
            }
        };
        drop(generics);
        let specializing = crate::profile::phase("check.specialize");
        match specialize::run(fns) {
            Ok(result) => {
                drop(specializing);
                c.record_layouts();
                let constants = c.hir_constants(&sites);
                let generics = c.hir_generics(&declarations);
                let declared = base;
                let mut program = HProgram { fns: result, types: c.types, main, externs: c.externs, handles: c.handles, links: c.links,
                    shims: fastc_syntax::std_library::std_shims(graph.modules.iter().map(|m| m.path.as_path())), served, log_events: c.log_sites, databases: crate::sql_block::database_facts(&c.sql.statements), predicates: crate::predicate::predicate_facts(&c.sql.predicates), tables: crate::table::table_facts(&c.sql.tables), statements: c.sql.statements, unshown_errors, constants, generics, declared };
                if let Err(refused) = crate::par_lift::run(&mut program) {
                    return Err(refused.into_iter().map(|r| ModuleDiagnostic {
                        module: r.site.module,
                        diagnostic: Diagnostic::new(r.site.span, r.message).help(r.help),
                    }).collect());
                }
                let defunctionalizing = crate::profile::phase("check.defunc");
                if let Err(refused) = defunc::run(&mut program) {
                    return Err(refused.into_iter().map(|r| ModuleDiagnostic {
                        module: r.site.module,
                        diagnostic: Diagnostic::new(r.site.span, r.message).help(r.help),
                    }).collect());
                }
                drop(defunctionalizing);
                let _refusals = crate::profile::phase("check.refusals");
                let handlers = effects::ui_handler_violations(&program);
                if !handlers.is_empty() {
                    return Err(handlers.into_iter().map(|(name, why)| {
                        let (module, f) = declarations.iter().find(|(_, f)| f.name == name).copied().unwrap_or(declarations[main]);
                        ModuleDiagnostic { module, diagnostic: crate::ui_handler_diagnostic(&name, f.name_span, why) }
                    }).collect());
                }
                                let mut refused = ownership::borrow_refusals(&program);
                refused.extend(region::refusals(&program));
                refused.extend(transaction::suspension_refusals(&program));
                refused.extend(linear::refusals(&program));
                if !refused.is_empty() {
                    return Err(refused.into_iter().map(|r| ModuleDiagnostic {
                        module: r.site.module,
                        diagnostic: Diagnostic::new(r.site.span, r.message).help(r.help),
                    }).collect());
                }
                let mut sync = vec![false; program.fns.len()];
                for (i, (_, f)) in declarations.iter().enumerate() { sync[i] = f.synchronous; }
                if !sync.iter().any(|&contract| contract) { return Ok(program); }
                let seeds = crate::suspension::seeds(&program);
                let violations = effects::suspension_contract_violations(&program, &seeds, &sync).unwrap();
                if violations.is_empty() { return Ok(program); }
                return Err(violations.into_iter().map(|i| ModuleDiagnostic {
                    module: declarations[i].0,
                    diagnostic: Diagnostic::new(declarations[i].1.name_span, "sync function may suspend")
                        .help(crate::suspension::contract_help(&program, i)),
                }).collect());
            }
            Err(refused) => {
                let (module, f) = declarations.get(refused.function()).copied().unwrap_or(declarations[main]);
                c.current_module = module;
                let (says, help) = refused.says(&f.name);
                c.err(f.name_span, says, help);
            }
        }
    }
    Err(module_diagnostics(c))
}

/// For each module, what each module it imports whole exports: what
/// `alias.x` can name there.
fn module_scopes(graph: &LoadedGraph, tables: &[module_symbols::ModuleSymbols], indices: &ModuleIndices,
    types: &[(usize, &ast::TypeDecl)]) -> Result<Vec<HashMap<String, ModuleScope>>, Vec<ModuleDiagnostic>> {
    let mut paths = vec![String::new(); graph.modules.len()];
    for m in &graph.modules {
        for (import, &target) in m.declarations.imports.iter().zip(&m.dependencies) {
            paths[target] = import.path.qualified();
        }
    }
    let mut out = Vec::new();
    for (module, table) in tables.iter().enumerate() {
        let mut aliases = HashMap::new();
        for (alias, binding) in &table.imports {
            let module_symbols::Binding::Module(target) = binding else { continue };
            let target_table = &tables[*target];
            let file = fastc_syntax::packages::source_name(&paths[*target], &graph.modules[*target].path);
            let mut scope = ModuleScope { path: paths[*target].clone(), file, ..ModuleScope::default() };
            for (name, id) in &target_table.exports {
                let idx = indices.index(*id).ok_or_else(||
                    error(module, Span::default(), "invalid exported definition identity"))?;
                match id.kind {
                    DefinitionKind::Function => { scope.fns.insert(name.clone(), idx); }
                    DefinitionKind::Constant => { scope.consts.insert(name.clone(), idx); }
                    DefinitionKind::Type => {
                        scope.types.insert(name.clone(), idx);
                        match &types[idx].1.body {
                            ast::TypeBody::Record(_) => { scope.ctors.insert(name.clone(), (idx, 0)); }
                            ast::TypeBody::Sum(vs) => for (tag, v) in vs.iter().enumerate() {
                                scope.ctors.insert(v.name.clone(), (idx, tag));
                            },
                            ast::TypeBody::Interface(_) => {}
                        }
                    }
                }
            }
            scope.private = target_table.local.keys().filter(|n| !target_table.exports.contains_key(*n)).cloned().collect();
            aliases.insert(alias.clone(), scope);
        }
        out.push(aliases);
    }
    Ok(out)
}

fn module_diagnostics(c: Checker<'_>) -> Vec<ModuleDiagnostic> {
    let mut diagnostics: Vec<_> = c.diagnostic_files.into_iter().zip(c.diags)
        .map(|(module, diagnostic)| ModuleDiagnostic { module, diagnostic }).collect();
    diagnostics.sort_by_key(|d| (d.module, d.diagnostic.span.start));
    diagnostics
}


/// Initial separate-compilation ABI subset. Only scalar, infallible exported
/// functions qualify; all other interfaces must use whole-program lowering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalarExport {
    pub name: String,
    pub params: Vec<Ty>,
    pub ret: Ty,
}

pub fn scalar_exports(graph: &LoadedGraph, program: &HProgram, module: usize)
    -> Option<Vec<ScalarExport>> {
    fn scalar(ty: &Ty) -> bool {
        matches!(ty, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Unit)
    }
    let tables = module_symbols::resolve(graph).ok()?;
    let indices = ModuleIndices::new(graph, 1)?;
    let mut exports = Vec::new();
    for (name, id) in &tables.get(module)?.exports {
        if id.kind != DefinitionKind::Function { return None; }
        let f = program.fns.get(indices.index(*id)?)?;
        if f.errs.is_some() || f.is_generic() || !scalar(&f.ret) { return None; }
        let params = f.params.iter().map(|&p| f.locals.get(p).map(|l| l.ty.clone()))
            .collect::<Option<Vec<_>>>()?;
        if !params.iter().all(scalar) { return None; }
        exports.push(ScalarExport { name: name.clone(), params, ret: f.ret.clone() });
    }
    exports.sort_by(|a, b| a.name.cmp(&b.name));
    Some(exports)
}


/// Checked function interface, graph-local until nominal identities are encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionExport {
    pub name: String,
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub errors: Option<Vec<Ty>>,
    pub execution: crate::effects::ExecutionEffects,
}

/// Function exports only; reject type exports and unspecialized callable parameters.
pub fn function_exports(graph: &LoadedGraph, program: &HProgram, module: usize,
    seeds: &[crate::effects::ExecutionEffects]) -> Option<Vec<FunctionExport>> {
    let tables = module_symbols::resolve(graph).ok()?;
    let indices = ModuleIndices::new(graph, 1)?;
    let facts = crate::effects::execution_effects(program, seeds)?;
    exports_from_facts(program, &tables.get(module)?.exports, &indices, &facts)
}

pub(crate) fn all_function_exports(graph: &LoadedGraph, program: &HProgram,
    seeds: &[crate::effects::ExecutionEffects]) -> Option<Vec<Option<Vec<FunctionExport>>>> {
    let tables = module_symbols::resolve(graph).ok()?;
    let indices = ModuleIndices::new(graph, 1)?;
    let facts = crate::effects::execution_effects(program, seeds)?;
    Some(tables.iter().map(|table| exports_from_facts(program, &table.exports, &indices, &facts)).collect())
}

fn exports_from_facts(program: &HProgram,
    symbols: &std::collections::BTreeMap<String, module_symbols::DefinitionId>,
    indices: &ModuleIndices, facts: &[crate::effects::ExecutionEffects]) -> Option<Vec<FunctionExport>> {
    let mut exports = Vec::new();
    for (name, id) in symbols {
        if id.kind != DefinitionKind::Function { return None; }
        let index = indices.index(*id)?;
        let f = program.fns.get(index)?;
        if f.is_generic() { return None; }
        let params = f.params.iter().map(|&p| f.locals.get(p).map(|l| l.ty.clone()))
            .collect::<Option<Vec<_>>>()?;
        exports.push(FunctionExport {
            name: name.clone(), params, ret: f.ret.clone(), errors: f.errs.clone(),
            execution: *facts.get(index)?,
        });
    }
    exports.sort_by(|a, b| a.name.cmp(&b.name));
    Some(exports)
}

/// Experimental scalar interface with execution contracts. These are inferred
/// body facts, not yet stable public ABI promises or cache keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionExport {
    pub signature: ScalarExport,
    pub execution: crate::effects::ExecutionEffects,
}

pub fn execution_exports(graph: &LoadedGraph, program: &HProgram, module: usize,
    seeds: &[crate::effects::ExecutionEffects]) -> Option<Vec<ExecutionExport>> {
    let signatures = scalar_exports(graph, program, module)?;
    let tables = module_symbols::resolve(graph).ok()?;
    let indices = ModuleIndices::new(graph, 1)?;
    let facts = crate::effects::execution_effects(program, seeds)?;
    signatures.into_iter().map(|signature| {
        let id = tables.get(module)?.exports.get(&signature.name)?;
        let execution = *facts.get(indices.index(*id)?)?;
        Some(ExecutionExport { signature, execution })
    }).collect()
}

#[cfg(test)]
mod scalar_interface_tests {
    use super::*;
    use fastc_syntax::module_loader::LoadedModule;
    use std::path::PathBuf;

    fn graph(source: &str) -> LoadedGraph {
        let (program, declarations, diagnostics) = fastc_syntax::parser::parse_module(source);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        LoadedGraph {
            modules: vec![LoadedModule {
                path: PathBuf::from("main.fc"), source: source.into(),
                program, declarations, dependencies: vec![],
            }],
            order: vec![0],
            root: PathBuf::new(),
        }
    }

    #[test]
    fn scalar_interface_ignores_body_and_declaration_order() {
        let a = graph("export fn value() -> int = 42\nfn main() {}\n");
        let b = graph("fn main() {}\nexport fn value() -> int = 43\n");
        let pa = check_modules(&a).unwrap();
        let pb = check_modules(&b).unwrap();
        let interface = scalar_exports(&a, &pa, 0).unwrap();
        assert_eq!(interface, scalar_exports(&b, &pb, 0).unwrap());
        assert_eq!(interface[0].ret, Ty::Int);
    }

    #[test]
    fn scalar_interface_rejects_reference_counted_exports() {
        let g = graph("export fn value() -> str = \"hello\"\nfn main() {}\n");
        let p = check_modules(&g).unwrap();
        assert!(scalar_exports(&g, &p, 0).is_none());
    }

    #[test]
    fn interface_key_tracks_layout_and_execution_not_dense_indices() {
        let key = |src: &str| {
            let g = graph(src);
            let p = check_modules(&g).unwrap();
            crate::function_interface_key(&g, &p, 0, &vec![Default::default(); p.fns.len()]).unwrap()
        };
        let a = key("type Person(name: str)\nexport fn echo(p: Person) -> Person = p\nfn main() {}\n");
        let b = key("type Other(value: int)\ntype Person(name: str)\nfn main() {}\nexport fn echo(p: Person) -> Person = p\n");
        let c = key("type Person(name: str, age: int)\nexport fn echo(p: Person) -> Person = p\nfn main() {}\n");
        let d = key("type Person(name: str)\nexport fn echo(p: Person) -> Person {\n print(p)\n p\n}\nfn main() {}\n");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
    }

    #[test]
    fn nominal_identity_survives_unrelated_type_insertion() {
        let a = graph("type Person(name: str)\nexport fn make() -> Person = Person(name: \"Ada\")\nfn main() {}\n");
        let b = graph("type Other(value: int)\ntype Person(name: str)\nexport fn make() -> Person = Person(name: \"Ada\")\nfn main() {}\n");
        let identity = |g: &LoadedGraph| {
            let p = check_modules(g).unwrap();
            let exports = function_exports(g, &p, 0, &vec![Default::default(); p.fns.len()]).unwrap();
            let Ty::Record(t) = &exports[0].ret else { panic!("expected record") };
            (t.id, crate::nominal_identities(g)[t.id].clone())
        };
        let (a_id, a_key) = identity(&a);
        let (b_id, b_key) = identity(&b);
        assert_ne!(a_id, b_id);
        assert_eq!(a_key, b_key);
    }

    #[test]
    fn function_interface_includes_owned_values_and_errors() {
        let g = graph("type Bad(text: str)\nexport fn parse(s: str) -> int ! Bad {\n n = s.to_int() catch return Bad(text: s)\n n\n}\nexport fn echo(xs: [str]) -> [str] = xs\nfn main() {}\n");
        let p = check_modules(&g).unwrap();
        let exports = function_exports(&g, &p, 0, &vec![Default::default(); p.fns.len()]).unwrap();
        assert_eq!(exports.len(), 2);
        assert_eq!(exports[0].name, "echo");
        assert_eq!(exports[0].ret, Ty::Array(Box::new(Ty::Str)));
        assert_eq!(exports[1].params, vec![Ty::Str]);
        assert_eq!(exports[1].ret, Ty::Int);
        assert!(matches!(exports[1].errors.as_deref(), Some([Ty::Record(_)])));
    }

    #[test]
    fn execution_interface_detects_transitive_blocking_changes() {
        let a = graph("export fn value() -> int = 42\nfn main() {}\n");
        let b = graph("fn main() {}\nfn helper() { print(1) }\nexport fn value() -> int {\n helper()\n return 42\n}\n");
        let pa = check_modules(&a).unwrap();
        let pb = check_modules(&b).unwrap();
        let ea = execution_exports(&a, &pa, 0, &vec![Default::default(); pa.fns.len()]).unwrap();
        let eb = execution_exports(&b, &pb, 0, &vec![Default::default(); pb.fns.len()]).unwrap();
        assert_eq!(ea[0].signature, eb[0].signature);
        assert!(!ea[0].execution.may_block);
        assert!(eb[0].execution.may_block);
        assert!(!eb[0].execution.may_suspend);
    }

    #[test]
    fn scalar_interface_detects_signature_changes() {
        let a = graph("export fn value() -> int = 42\nfn main() {}\n");
        let b = graph("export fn value() -> bool = true\nfn main() {}\n");
        assert_ne!(scalar_exports(&a, &check_modules(&a).unwrap(), 0).unwrap(),
            scalar_exports(&b, &check_modules(&b).unwrap(), 0).unwrap());
    }
}
