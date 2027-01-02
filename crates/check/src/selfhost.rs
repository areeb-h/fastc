//! Canonical text of the checker's state, for the self-hosted checker's
//! parity dumps (ADR 0097). Not a public API: the self-hosting examples
//! are its only callers, and its output changes with each sub-slice.

use super::*;
use crate::hir_text::{esc_str, fn_lines, param, ty, Calls};

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

/// SH4a: the type table, each signature, the overload groups and the
/// diagnostics of collecting one file's declarations, in the order the
/// checker reports them (sorted by start, stably).
pub fn declarations(prog: &ast::Program, file: &SourceFile) -> String {
    let files = [file];
    let c = collected(prog, &files);
    let names: Vec<String> = prog.fns.iter().map(|f| f.name.clone()).collect();
    let mut out = decl_lines(&c, &names);
    let mut diags = c.diags.clone();
    diags.sort_by_key(|d| d.span.start);
    for d in &diags {
        out.push_str(&format!("diag {} {} {} | {}\n", d.span.start, d.span.end, esc(&d.message), esc(d.help.as_deref().unwrap_or(""))));
    }
    out
}

/// The type table, the signatures (each named by `names`) and the
/// overload groups of a collected checker.
fn decl_lines(c: &Checker<'_>, names: &[String]) -> String {
    let mut out = String::new();
    for (id, t) in c.types.iter().enumerate() {
        let kind = if c.type_iface.get(id).copied().unwrap_or(false) { "interface" } else if t.sum { "sum" } else { "record" };
        let generics = c.type_generics.get(id).map(|g| g.iter().map(param).collect::<Vec<_>>().join(" ")).unwrap_or_default();
        out.push_str(&format!("type {id} {} {kind} drop={} template={} [{generics}]\n", t.name, t.drop, t.template));
        for v in &t.variants {
            out.push_str(&format!("  variant {}\n", v.name));
            for (n, f) in &v.fields {
                out.push_str(&format!("    field {n} {}\n", ty(f)));
            }
        }
    }
    for (i, s) in c.sigs.iter().enumerate() {
        let params = s.params.iter().zip(&s.muts)
            .map(|((n, t), &m)| format!("{}{n}:{}", if m { "mut " } else { "" }, ty(t))).collect::<Vec<_>>().join(", ");
        let errs = match &s.errs {
            None => "-".to_string(),
            Some(es) => format!("[{}]", es.iter().map(ty).collect::<Vec<_>>().join(",")),
        };
        let generics = s.generics.iter().map(param).collect::<Vec<_>>().join(" ");
        out.push_str(&format!("fn {i} {} ({params}) -> {} fails {errs}{} [{generics}]\n",
            names[i], ty(&s.ret), if s.infer { " inferred" } else { "" }));
    }
    let mut groups: Vec<&Vec<usize>> = c.overloads.values().collect();
    groups.sort();
    for g in groups {
        out.push_str(&format!("overload {}\n", g.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")));
    }
    // SH4f: the handles and C functions of `extern` blocks (ADR 0042).
    for (i, h) in c.handles.iter().enumerate() {
        out.push_str(&format!("handle {i} {} module={} repr={} int={} drop={}\n", h.name, h.module, esc(&h.repr), h.int, h.drop));
    }
    let boundary = |t: &CType| format!("{:?}:{}:{}", t.kind, esc(&t.c), ty(&t.ty));
    for (i, e) in c.externs.iter().enumerate() {
        let params = e.params.iter().map(boundary).collect::<Vec<_>>().join(", ");
        let ret = e.ret.as_ref().map_or("-".to_string(), boundary);
        out.push_str(&format!("extern {i} {}{} ({params}) -> {ret}\n", e.name, if e.konst { " const" } else { "" }));
    }
    if !c.links.is_empty() {
        out.push_str(&format!("links {}\n", c.links.join(",")));
    }
    // The computed constants (ADR 0116).
    for (i, k) in c.consts.iter().enumerate() {
        let shown = k.as_ref().map_or("-".to_string(), |(v, t)| format!("{} {}", ty(t), match v {
            HExprKind::Bool(b) => i64::from(*b).to_string(),
            HExprKind::Float(f) => f.to_bits().to_string(),
            HExprKind::Str(s) => esc(s),
            HExprKind::Decimal(n) => n.to_string(),
            HExprKind::Int(n) => n.to_string(),
            _ => "?".to_string(),
        }));
        out.push_str(&format!("const {i} {shown}\n"));
    }
    // SH4f: the std declarations resolved from `builtin` marks (ADR 0062).
    let mut known: Vec<_> = c.known_fns.iter().map(|(i, k)| (*i, format!("{k:?}"))).collect();
    known.sort();
    for (i, k) in known {
        out.push_str(&format!("known {i} {k}\n"));
    }
    let mut types: Vec<_> = c.known_types.iter().map(|(k, id)| (*id, format!("{k:?}"))).collect();
    types.sort();
    for (id, k) in types {
        out.push_str(&format!("known-type {id} {k}\n"));
    }
    // SH4f: type clauses (ADR 0062) and `json(…)` shapes (ADR 0060).
    for (id, a) in c.type_access.iter().enumerate() {
        let (literal, without) = (c.type_literal.contains(&id), c.type_without.get(id).copied().unwrap_or(0));
        if a.sealed.is_some() || a.opaque.is_some() || literal || without != 0 {
            out.push_str(&format!("clauses {id}{}{}{} without={without}\n", if a.sealed.is_some() { " sealed" } else { "" },
                if a.opaque.is_some() { " opaque" } else { "" }, if literal { " literal" } else { "" }));
        }
    }
    // SH4f: each layout record's bytes (ADR 0069).
    for id in 0..c.types.len() {
        if let Some(l) = c.layout_of(id) {
            let kind = if l.kind == fastc_syntax::ast::Layout::Packed { "packed" } else { "c" };
            let fields = l.fields.iter().map(|(o, s)| format!("{o}:{s}")).collect::<Vec<_>>().join(",");
            out.push_str(&format!("layout {id} {kind} size={} align={} [{fields}]\n", l.size, l.align));
        }
    }
    let mut shapes: Vec<_> = c.json_shapes.iter().collect();
    shapes.sort_by_key(|(id, _)| **id);
    let rules = |rs: &Vec<Vec<Option<crate::json_options::Rule>>>| rs.iter().map(|v| v.iter().map(|r| match r {
        None => "-".to_string(),
        Some(r) => format!("{}:{}:{}:{}", r.func, r.name, r.with_value, ty(&r.viewer)),
    }).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";");
    for (id, sh) in shapes {
        let keys = sh.keys.iter().map(|v| v.iter().map(|k| k.as_ref().map_or("-".to_string(), |k| format!("\"{}\"", esc_str(k)))).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";");
        let check = sh.check.map_or("-".to_string(), |f| f.to_string());
        out.push_str(&format!("json {id} keys={keys} omit_none={} deny_unknown={} check={check} visible={} writable={}\n", sh.omit_none, sh.deny_unknown, rules(&sh.visible), rules(&sh.writable)));
    }
    // SH4f: interfaces' functions and what each type satisfies them with
    // (ADR 0058).
    let mut ifaces: Vec<_> = c.ifaces.iter().collect();
    ifaces.sort_by_key(|(id, _)| **id);
    for (id, i) in ifaces {
        let fns = i.fns.iter().map(|f| format!("{}({})->{} fails {}", f.name, f.params.iter().map(ty).collect::<Vec<_>>().join(","), ty(&f.ret),
            f.errs.as_ref().map_or("-".to_string(), |es| format!("[{}]", es.iter().map(ty).collect::<Vec<_>>().join(","))))).collect::<Vec<_>>().join("; ");
        out.push_str(&format!("iface {id} {} module={} {fns}\n", i.name, i.module));
    }
    let mut impls: Vec<_> = c.impls.iter().map(|((i, m, t), f)| format!("impl {i}.{m} {} -> {f}\n", ty(t))).collect();
    impls.sort();
    out.extend(impls);
    out
}

/// A graph's diagnostics, each naming its module, sorted by module, then
/// start, as `module_diagnostics` sorts them.
fn graph_diag_lines(mut diags: Vec<crate::module_check::ModuleDiagnostic>) -> String {
    diags.sort_by_key(|d| (d.module, d.diagnostic.span.start));
    diags.iter().map(|d| format!("diag {} {} {} {} | {}\n", d.module, d.diagnostic.span.start, d.diagnostic.span.end,
        esc(&d.diagnostic.message), esc(d.diagnostic.help.as_deref().unwrap_or("")))).collect()
}

/// SH4e: `declarations` for a module graph (ADR 0097 section 19): its
/// modules, then the graph's types and signatures, a signature naming
/// its module (`fn I M NAME`), and the diagnostics of collecting, each
/// naming its module.
pub fn graph_declarations(graph: &fastc_syntax::module_loader::LoadedGraph) -> String {
    let mut out = String::from("graph\n");
    for (i, m) in graph.modules.iter().enumerate() {
        out.push_str(&format!("module {i} {}\n", esc(&m.path.display().to_string())));
    }
    let sources = crate::module_check::graph_files(graph);
    let files: Vec<_> = sources.iter().collect();
    match crate::module_check::collected_graph(graph, &files) {
        Err(diags) => out.push_str(&graph_diag_lines(diags)),
        Ok((c, g)) => {
            let names: Vec<String> = g.declarations.iter().map(|(m, f)| format!("{m} {}", f.name)).collect();
            out.push_str(&decl_lines(&c, &names));
            let diags = c.diagnostic_files.iter().zip(&c.diags)
                .map(|(&module, d)| crate::module_check::ModuleDiagnostic { module, diagnostic: d.clone() }).collect();
            out.push_str(&graph_diag_lines(diags));
        }
    }
    out
}

/// The program `check` hands to the C generator, or its diagnostics, for
/// the generator's parity dump (ADR 0097): with `main` required, as
/// `fastc build` checks it, or not, for a library file.
pub fn program(prog: &ast::Program, file: &SourceFile, require_main: bool) -> Result<HProgram, Vec<Diagnostic>> {
    check_source(prog, file, require_main)
}

/// SH4b: each function's locals and typed body, then the diagnostics of
/// collecting and checking the bodies (the last round's), in the order the
/// checker reports them. A function with a reason in `skipped` (a
/// construct a later sub-slice ports) prints that reason instead, and the
/// body diagnostics inside it are left out.
pub fn bodies(prog: &ast::Program, file: &SourceFile, skipped: &[String]) -> String {
    let files = [file];
    let mut c = collected(prog, &files);
    let baseline = c.diags.len();
    let fns = c.bodies(prog);
    let calls = instances(&c);
    let mut out = String::new();
    for (i, (f, h)) in prog.fns.iter().zip(&fns).enumerate() {
        if !skipped[i].is_empty() {
            out.push_str(&format!("fn {} skip {}\n", f.name, skipped[i]));
            continue;
        }
        if !(c.fn_index.get(&f.name) == Some(&i) || c.overload_ok(i)) {
            out.push_str(&format!("fn {} duplicate\n", f.name));
            continue;
        }
        fn_lines(&mut out, &f.name, h, &calls);
    }
    if skipped.iter().all(String::is_empty) {
        let main = c.fn_index.get("main").copied().unwrap_or(0);
        copies(&mut c, fns, &mut out, main, |i| (0, prog.fns.get(i).map(|f| f.name_span).unwrap_or_default()),
            |c, t| (0, prog.types.iter().find(|d| d.name == c.types[t].name).map(|d| d.name_span).unwrap_or_default()), |i| prog.fns[i].synchronous);
    }
    let in_skipped = |at: u32| prog.fns.iter().enumerate().any(|(i, f)| !skipped[i].is_empty() && f.span.start <= at && at < f.span.end);
    let mut diags: Vec<&Diagnostic> = c.diags.iter().enumerate().filter(|(n, d)| *n < baseline || !in_skipped(d.span.start)).map(|(_, d)| d).collect();
    diags.sort_by_key(|d| d.span.start);
    for d in diags {
        out.push_str(&format!("diag {} {} {} | {}\n", d.span.start, d.span.end, esc(&d.message), esc(d.help.as_deref().unwrap_or(""))));
    }
    out
}

/// SH4e: `bodies` for a module graph (ADR 0097 section 21): its modules,
/// each function as `bodies` prints it with its module first
/// (`fn M NAME …`), skipped as `skipped` says (one entry a declaration, in
/// graph order), and the diagnostics, each naming its module. A graph
/// whose collection stops prints its diagnostics alone.
pub fn graph_bodies(graph: &fastc_syntax::module_loader::LoadedGraph, skipped: &[String]) -> String {
    let mut out = String::from("graph\n");
    for (i, m) in graph.modules.iter().enumerate() {
        out.push_str(&format!("module {i} {}\n", esc(&m.path.display().to_string())));
    }
    let sources = crate::module_check::graph_files(graph);
    let files: Vec<_> = sources.iter().collect();
    let (mut c, g) = match crate::module_check::collected_graph(graph, &files) {
        Err(diags) => {
            out.push_str(&graph_diag_lines(diags));
            return out;
        }
        Ok(found) => found,
    };
    let baseline = c.diags.len();
    let mut fns = crate::module_check::graph_bodies(&mut c, &g);
    let calls = instances(&c);
    for (i, (&(m, f), h)) in g.declarations.iter().zip(&fns).enumerate() {
        if !skipped[i].is_empty() {
            out.push_str(&format!("fn {m} {} skip {}\n", f.name, skipped[i]));
            continue;
        }
        fn_lines(&mut out, &format!("{m} {}", f.name), h, &calls);
    }
    // The checks over whole route tables. The port has no bodies for the
    // functions it skips, so a table isn't followed into one here either.
    for (h, _) in fns.iter_mut().zip(skipped).filter(|(_, why)| !why.is_empty()) {
        h.body.stmts.clear();
    }
    c.check_route_tables(&fns);
    // The port doesn't write the document, only refuses one.
    let _ = c.write_api(&mut fns.clone());
    if skipped.iter().all(String::is_empty) {
        copies(&mut c, fns, &mut out, 0, |i| g.declarations.get(i).map_or((0, Default::default()), |&(m, f)| (m, f.name_span)), |_, t| g.type_sites[t], |i| g.declarations[i].1.synchronous);
    }
    let in_skipped = |module: usize, at: u32| g.declarations.iter().enumerate()
        .any(|(i, &(m, f))| m == module && !skipped[i].is_empty() && f.span.start <= at && at < f.span.end);
    let diags = c.diagnostic_files.iter().zip(&c.diags).enumerate()
        .filter(|(n, (&m, d))| *n < baseline || !in_skipped(m, d.span.start))
        .map(|(_, (&module, d))| crate::module_check::ModuleDiagnostic { module, diagnostic: d.clone() }).collect();
    out.push_str(&graph_diag_lines(diags));
    out
}

/// The program built from bodies with nothing refused, as the checker
/// goes on to: a copy of each generic function and type for its type
/// arguments, with the bodies derive.rs writes, then a copy of each function
/// that takes functions for those it is given (`specialize`). Prints what
/// each pass changed (`Shown`). What is refused of the copies is reported
/// at `site(first)`, or at what it copies.
fn copies(c: &mut Checker<'_>, mut fns: Vec<HFn>, out: &mut String, first: usize, site: impl Fn(usize) -> (usize, fastc_syntax::Span),
    type_site: impl Fn(&Checker<'_>, usize) -> (usize, fastc_syntax::Span), sync: impl Fn(usize) -> bool) {
    if !c.diags.is_empty() {
        return;
    }
    let names: Vec<String> = fns.iter().map(|f| f.name.clone()).collect();
    c.name_overloads(&mut fns);
    let templates: Vec<bool> = c.sigs.iter().map(|s| !s.generics.is_empty()).collect();
    let base = templates.len();
    let mut shown = Shown::default();
    shown.stage(&mut String::new(), "", &fns, &c.types, |_| false);
    let derive = c.derive();
    let mut instances = std::mem::take(&mut c.instances);
    let mut fns = match generic::instantiate(fns, &templates, &mut instances, &c.impls, derive.as_ref()) {
        Ok(fns) => fns,
        Err(refused) => {
            let (i, endless) = match refused {
                generic::Refused::Endless(i) => (i, true),
                generic::Refused::TooLarge(i) => (i, false),
            };
            let (module, span) = site(i);
            let name = names[i].clone();
            c.current_module = module;
            if endless {
                c.err(span, format!("copying `{name}` never ends: each copy needs a new type"), "call it with the same type parameters it was given");
            } else {
                c.err(span, crate::types::copies_too_large(&name), crate::types::COPIES_TOO_LARGE_HELP);
            }
            return;
        }
    };
    let (module, span) = site(first);
    c.current_module = module;
    if crate::types::take_too_large() {
        c.err(span, format!("a copy of a generic function here has a value whose type is too large: more than {} parts", crate::types::TYPE_PARTS_LIMIT),
            "name the parts with a record type, `type Pair(a: …, b: …)`, or hold repeated parts in an array");
        return;
    }
    if c.refuse_large_copies(&fns[base..], span) {
        return;
    }
    c.refuse_kept_unit(&fns, base);
    if !c.diags.is_empty() {
        return;
    }
    if let Err(t) = generic::concrete_types(&mut fns, &mut c.types) {
        let (module, span) = type_site(c, t);
        let name = c.types[t].name.clone();
        c.current_module = module;
        c.err(span, crate::types::type_copies_too_many(&name), crate::types::TYPE_COPIES_HELP);
        return;
    }
    let stub = |i: usize| i < base && templates[i];
    shown.stage(out, "copies", &fns, &c.types, stub);
    let fns = match crate::specialize::run(fns) {
        Ok(fns) => fns,
        Err(refused) => {
            let i = refused.function();
            let i = if i < names.len() { i } else { first };
            let (module, span) = site(i);
            c.current_module = module;
            let (says, help) = refused.says(&names[i]);
            c.err(span, says, help);
            return;
        }
    };
    shown.stage(out, "specialized", &fns, &c.types, stub);
    let mut program = HProgram { fns, types: std::mem::take(&mut c.types), main: first, externs: c.externs.clone(), handles: Vec::new(), links: Vec::new(),
        shims: Vec::new(), served: Vec::new(), log_events: Vec::new(), databases: Vec::new(), predicates: Vec::new(), tables: Vec::new(),
        statements: Vec::new(), unshown_errors: HashMap::new(), constants: Vec::new(), generics: Vec::new(), declared: base };
    let passes: [(&str, Lowering); 2] = [
        ("par", |p| crate::par_lift::run(p).map_err(|rs| rs.into_iter().map(|r| (r.site, r.message, r.help)).collect())),
        ("values", |p| crate::defunc::run(p).map_err(|rs| rs.into_iter().map(|r| (r.site, r.message, r.help)).collect())),
    ];
    for (title, pass) in passes {
        let refused = pass(&mut program).err().unwrap_or_default();
        // Only a copy of a function that takes functions is compiled.
        shown.stage(out, title, &program.fns, &program.types, |i| stub(i) || program.fns[i].is_generic());
        for (site, message, help) in &refused {
            c.current_module = site.module;
            c.err(site.span, message.clone(), help);
        }
        if !refused.is_empty() {
            c.types = program.types;
            return;
        }
    }
    let live: Vec<usize> = (0..program.fns.len()).filter(|&i| !stub(i) && !program.fns[i].is_generic() && !program.fns[i].name.starts_with("fcgeneric_unused")).collect();
    facts(&program, &live, out);
    for (module, span, message, help) in refusals(&program, &names, first, &site, &sync) {
        c.current_module = module;
        c.err(span, message, &help);
    }
    c.types = program.types;
}

/// What the finished program is refused for, as the checker reports it.
fn refusals(prog: &HProgram, names: &[String], first: usize, site: &dyn Fn(usize) -> (usize, fastc_syntax::Span), sync: &dyn Fn(usize) -> bool) -> Vec<(usize, fastc_syntax::Span, String, String)> {
    let handlers = crate::effects::ui_handler_violations(prog);
    if !handlers.is_empty() {
        return handlers.into_iter().map(|(name, why)| {
            let (module, span) = site(names.iter().position(|n| *n == name).unwrap_or(first));
            let d = crate::ui_handler_diagnostic(&name, span, why);
            (module, span, d.message, d.help.unwrap_or_default())
        }).collect();
    }
    // As the checker reports them, but for what transactions are refused.
    let mut refused = crate::ownership::borrow_refusals(prog);
    refused.extend(crate::region::refusals(prog));
    refused.extend(crate::linear::refusals(prog));
    if !refused.is_empty() {
        return refused.into_iter().map(|r| (r.site.module, r.site.span, r.message, r.help)).collect();
    }
    let synchronous: Vec<bool> = (0..prog.fns.len()).map(|i| i < names.len() && sync(i)).collect();
    let broken = crate::effects::suspension_contract_violations(prog, &crate::suspension::seeds(prog), &synchronous).unwrap_or_default();
    broken.into_iter().map(|i| {
        let (module, span) = site(i);
        (module, span, "sync function may suspend".to_string(), crate::suspension::contract_help(prog, i))
    }).collect()
}

/// What the passes over the finished program find out about each function
/// compiled: its effects, its own and with those of what it calls, whether
/// it may suspend, and what becomes of each block it owns.
fn facts(prog: &HProgram, live: &[usize], out: &mut String) {
    let flags = |on: &[bool]| on.iter().zip("afoucsb".chars()).filter(|(on, _)| **on).map(|(_, c)| c).collect::<String>();
    let list = |ids: &std::collections::BTreeSet<usize>| ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
    let all = crate::effects::function_effects(prog);
    let reasons = crate::suspension::lowering(prog, false);
    let waits = crate::effects::execution_effects(prog, &crate::suspension::seeds(prog)).unwrap_or_default();
    let blocks = crate::linear::facts(prog);
    let held = crate::ownership::analyze(prog);
    out.push_str("facts\n");
    for &i in live {
        let mut own = crate::effects::Effects::default();
        for s in &prog.fns[i].body.stmts {
            let e = crate::effects::summarize(s);
            own.reads.extend(&e.reads);
            own.writes.extend(&e.writes);
            own.defines.extend(&e.defines);
            own.may_allocate |= e.may_allocate;
            own.may_fail |= e.may_fail;
            own.may_output |= e.may_output;
            own.unknown_call |= e.unknown_call;
            own.control |= e.control;
        }
        let (f, w) = (all[i], waits[i]);
        let why = match reasons[i] {
            Some(crate::suspension::Reason::Sleeps) => " sleeps".to_string(),
            Some(crate::suspension::Reason::Calls(g)) => format!(" calls {g}"),
            _ => String::new(),
        };
        out.push_str(&format!("does {i} {} {} r{} w{} d{}{why}\n",
            flags(&[own.may_allocate, own.may_fail, own.may_output, own.unknown_call, own.control]),
            flags(&[f.may_allocate, f.may_fail, f.may_output, f.unknown_call, f.may_not_return, w.may_suspend, w.may_block]),
            list(&own.reads), list(&own.writes), list(&own.defines)));
        owned(prog, &held, i, out);
        let Some(b) = &blocks[i] else { continue };
        for (line, local, how) in &b.events {
            out.push_str(&format!("  block {local} {how} at {line}\n"));
        }
        for x in &b.exits {
            out.push_str(&format!("  {} at {}{}\n", x.way, x.line, x.held.iter().map(|(l, how)| format!(" {l}: {how};")).collect::<String>()));
        }
        for (_, owned) in &b.owned_at_calls {
            out.push_str(&format!("  call {owned:?}\n"));
        }
    }
}

/// What a pass refuses: where, the message and its help.
type Refusal = (FnSite, String, String);

/// A pass that changes the program or refuses it.
type Lowering = fn(&mut HProgram) -> Result<(), Vec<Refusal>>;

/// Each function and type as last printed: a pass prints those it changed
/// and those it added.
#[derive(Default)]
struct Shown {
    fns: Vec<String>,
    types: Vec<String>,
}

impl Shown {
    /// The program after pass `title`. A `stub` is never compiled.
    fn stage(&mut self, out: &mut String, title: &str, fns: &[HFn], types: &[HType], stub: impl Fn(usize) -> bool) {
        out.push_str(&format!("{title}\n"));
        for (i, f) in fns.iter().enumerate() {
            let now = if stub(i) || f.name.starts_with("fcgeneric_unused") { String::new() } else { compiled(f) };
            if self.fns.get(i) != Some(&now) && !now.is_empty() {
                out.push_str(&format!("at {i}\n{now}"));
            }
            if i < self.fns.len() { self.fns[i] = now } else { self.fns.push(now) }
        }
        for (id, h) in types.iter().enumerate() {
            let now = type_line(id, h);
            if self.types.get(id) != Some(&now) {
                out.push_str(&now);
            }
            if id < self.types.len() { self.types[id] = now } else { self.types.push(now) }
        }
    }
}

/// A function to compile, calls by number.
fn compiled(f: &HFn) -> String {
    let mut s = String::new();
    fn_lines(&mut s, &f.name, f, &Calls::default());
    let errs = f.errs.as_ref().map(|es| format!(" fails {}", es.iter().map(ty).collect::<Vec<_>>().join(","))).unwrap_or_default();
    s.push_str(&format!("  gives {}{errs} instance {}\n", ty(&f.ret), f.instance));
    s
}

fn type_line(id: usize, h: &HType) -> String {
    let cases = h.variants.iter().map(|v| format!("{}({})", v.name, v.fields.iter().map(|(n, t)| format!("{n}:{}", ty(t))).collect::<Vec<_>>().join(","))).collect::<Vec<_>>().join(" ");
    let from = h.copy_of.map(|t| format!(" from {t}<{}>", h.args.iter().map(ty).collect::<Vec<_>>().join(","))).unwrap_or_default();
    let word = |on: bool, w: &'static str| if on { w } else { "" };
    let entries = h.entries.as_ref().map(|e| format!(" entries {}:{}", e.dispatch, e.fns.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))).unwrap_or_default();
    format!("type {id} {}{}{}{}{}{entries}{from} {cases}\n", h.name, word(h.sum, " sum"), word(h.drop, " drop"), word(h.secret, " secret"), word(h.function, " function"))
}

/// How a body not yet built names the functions it calls: a copy of a
/// generic function prints as what it copies, not by number, since
/// functions the dump skips reserve numbers too.
fn instances(c: &Checker<'_>) -> Calls {
    let base = c.sigs.len();
    let keys = c.instances.keys.iter().map(|(target, args)| match target {
        generic::Target::Fn(d) => format!("fn{d}<{}>", args.iter().map(ty).collect::<Vec<_>>().join(",")),
        generic::Target::Method { iface, method } => format!("m{iface}.{method}<{}>", args.iter().map(ty).collect::<Vec<_>>().join(",")),
    }).collect();
    Calls { base, keys }
}

/// Who holds the values of function `i`: what `explain resources --facts`
/// shows, then each parameter's first change and invalidating call, and
/// each use by its statement, its place there and its innermost loop.
fn owned(prog: &HProgram, facts: &crate::ownership::Facts, i: usize, out: &mut String) {
    let Some(known) = &facts.fns[i] else { return };
    out.push_str(&crate::ownership::dump::facts(prog, facts, &|g| g == i));
    let at = |line: Option<usize>| line.map_or("-".to_string(), |l| l.to_string());
    let params: Vec<String> = known.evidence.iter().map(|e| format!("{}/{}", at(e.changed), at(e.invalidated))).collect();
    let uses: Vec<String> = known.uses.iter().map(|u| format!("{}:{}.{}:{}{}{}", u.local, u.stmt, u.occurrence, at(u.loop_id),
        if u.last { "!" } else { "" }, if u.address == 0 { "@" } else { "" })).collect();
    out.push_str(&format!("  params {} uses {}\n", params.join(" "), uses.join(" ")));
}
