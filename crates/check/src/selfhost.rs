//! Canonical text of the checker's state, for the self-hosted checker's
//! parity dumps (ADR 0097). Not a public API: the self-hosting examples
//! are its only callers, and its output changes with each sub-slice.

use super::*;

/// A type as the dumps print it: structural, by type number, so that a
/// port storing types differently prints the same text for the same type.
fn ty(t: &Ty) -> String {
    let list = |ts: &[Ty]| ts.iter().map(ty).collect::<Vec<_>>().join(",");
    match t {
        Ty::Int => "int".into(),
        Ty::Fixed(f) => f.name().into(),
        Ty::Float => "float".into(),
        Ty::Decimal(d) => d.name(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Unit => "unit".into(),
        Ty::Array(t) => format!("[{}]", ty(t)),
        Ty::Map(k, v) => format!("{{{}:{}}}", ty(k), ty(v)),
        Ty::Record(r) => format!("R{}{}<{}>", r.id, if r.drop { "d" } else { "" }, list(&r.args)),
        Ty::Sum(r) => format!("S{}{}<{}>", r.id, if r.drop { "d" } else { "" }, list(&r.args)),
        Ty::Opt(t) => format!("{}?", ty(t)),
        Ty::Tuple(ts) => format!("({})", list(ts)),
        Ty::Errs(ts) => format!("errs({})", list(ts)),
        Ty::Fail(ok, es) => format!("fail({};{})", ty(ok), list(es)),
        Ty::Handle(r) => format!("H{}", r.id),
        Ty::Block(t) => format!("block[{}]", ty(t)),
        Ty::Fn(ps, r) => format!("fn({})->{}", list(ps), ty(r)),
        Ty::Param(p) => param(p),
        Ty::Error => "!".into(),
    }
}

fn param(p: &TyParam) -> String {
    let ifaces = p.ifaces.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    format!("${}{}:{}:{}", p.index, p.name, p.bounds, ifaces)
}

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
    set_instances(&c);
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
        fn_lines(&mut out, &f.name, h);
    }
    if skipped.iter().all(String::is_empty) {
        let main = c.fn_index.get("main").copied().unwrap_or(0);
        copies(&mut c, fns, &mut out, main, |i| (0, prog.fns.get(i).map(|f| f.name_span).unwrap_or_default()),
            |c, t| (0, prog.types.iter().find(|d| d.name == c.types[t].name).map(|d| d.name_span).unwrap_or_default()));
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
    set_instances(&c);
    for (i, (&(m, f), h)) in g.declarations.iter().zip(&fns).enumerate() {
        if !skipped[i].is_empty() {
            out.push_str(&format!("fn {m} {} skip {}\n", f.name, skipped[i]));
            continue;
        }
        fn_lines(&mut out, &format!("{m} {}", f.name), h);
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
        copies(&mut c, fns, &mut out, 0, |i| g.declarations.get(i).map_or((0, Default::default()), |&(m, f)| (m, f.name_span)), |_, t| g.type_sites[t]);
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
/// arguments, except that std.json's conversions keep the bodies they are
/// declared with (derive.rs writes others). Prints each declared function
/// and type that named a generic type, then each copy. What is refused of
/// the copies is reported at `site(first)`, or at what it copies.
fn copies(c: &mut Checker<'_>, mut fns: Vec<HFn>, out: &mut String, first: usize, site: impl Fn(usize) -> (usize, fastc_syntax::Span),
    type_site: impl Fn(&Checker<'_>, usize) -> (usize, fastc_syntax::Span)) {
    if !c.diags.is_empty() {
        return;
    }
    let names: Vec<String> = fns.iter().map(|f| f.name.clone()).collect();
    c.name_overloads(&mut fns);
    let templates: Vec<bool> = c.sigs.iter().map(|s| !s.generics.is_empty()).collect();
    let base = templates.len();
    let compiled = |f: &HFn| {
        let mut s = String::new();
        fn_lines(&mut s, &f.name, f);
        let errs = f.errs.as_ref().map(|es| format!(" fails {}", es.iter().map(ty).collect::<Vec<_>>().join(","))).unwrap_or_default();
        s.push_str(&format!("  gives {}{errs}\n", ty(&f.ret)));
        s
    };
    let type_line = |id: usize, h: &HType| {
        let cases = h.variants.iter().map(|v| format!("{}({})", v.name, v.fields.iter().map(|(n, t)| format!("{n}:{}", ty(t))).collect::<Vec<_>>().join(","))).collect::<Vec<_>>().join(" ");
        let from = h.copy_of.map(|t| format!(" from {t}<{}>", h.args.iter().map(ty).collect::<Vec<_>>().join(","))).unwrap_or_default();
        let word = |on: bool, w: &'static str| if on { w } else { "" };
        format!("type {id} {}{}{}{}{from} {cases}\n", h.name, word(h.sum, " sum"), word(h.drop, " drop"), word(h.secret, " secret"))
    };
    let functions: Vec<String> = fns.iter().map(compiled).collect();
    let types: Vec<String> = c.types.iter().enumerate().map(|(id, h)| type_line(id, h)).collect();
    let mut instances = std::mem::take(&mut c.instances);
    let mut fns = match generic::instantiate(fns, &templates, &mut instances, &c.impls, None) {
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
    c.instances = instances;
    set_instances(c);
    out.push_str("copies\n");
    for (i, f) in fns.iter().enumerate() {
        if i < base && templates[i] || f.name.starts_with("fcgeneric_unused") {
            continue;
        }
        let now = compiled(f);
        if i >= base {
            out.push_str(&format!("copy {}\n", i - base));
        }
        if i >= base || now != functions[i] {
            out.push_str(&now);
        }
    }
    for (id, h) in c.types.iter().enumerate() {
        let now = type_line(id, h);
        if types.get(id) != Some(&now) {
            out.push_str(&now);
        }
    }
}

/// Names the copies of generic functions for `callee`: an instance prints
/// as what it copies, not by number, since functions the dump skips
/// reserve numbers too.
fn set_instances(c: &Checker<'_>) {
    let base = c.sigs.len();
    let keys = c.instances.keys.iter().map(|(target, args)| match target {
        generic::Target::Fn(d) => format!("fn{d}<{}>", args.iter().map(ty).collect::<Vec<_>>().join(",")),
        generic::Target::Method { iface, method } => format!("m{iface}.{method}<{}>", args.iter().map(ty).collect::<Vec<_>>().join(",")),
    }).collect();
    INSTANCES.with(|i| *i.borrow_mut() = (base, keys));
}

/// A checked function: its name as given, line, parameters, locals and
/// typed body.
fn fn_lines(out: &mut String, name: &str, h: &HFn) {
    out.push_str(&format!("fn {name} line {} params {}\n", h.line, h.params.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",")));
    for (id, l) in h.locals.iter().enumerate() {
        let kind = match l.kind {
            LocalKind::Param => "param",
            LocalKind::Var => "var",
            LocalKind::LoopVar => "loop",
            LocalKind::Pattern => "pattern",
            LocalKind::Caught => "caught",
        };
        let flags = format!("{}{}{}", if l.mutable { " mut" } else { "" }, if l.borrow.is_some() { " borrow" } else { "" }, if l.by_ref { " ref" } else { "" });
        out.push_str(&format!("  local {id} {} {} {kind}{flags}\n", l.name, ty(&l.ty)));
    }
    block(out, &h.body, 1);
}

thread_local! {
    /// The first instance's number and each instance's text, for `expr`.
    static INSTANCES: std::cell::RefCell<(usize, Vec<String>)> = const { std::cell::RefCell::new((0, Vec::new())) };
}

/// A called function: its number, or an instance's text.
fn callee(f: usize) -> String {
    INSTANCES.with(|i| {
        let (base, keys) = &*i.borrow();
        if f >= *base { format!("inst {}", keys[f - base]) } else { f.to_string() }
    })
}

fn block(out: &mut String, b: &HBlock, depth: usize) {
    out.push_str(&format!("{}block end {}\n", "  ".repeat(depth), b.end_line));
    for s in &b.stmts {
        stmt(out, s, depth + 1);
    }
}

fn stmt(out: &mut String, s: &HStmt, depth: usize) {
    let pad = "  ".repeat(depth);
    let head = |what: String| format!("{pad}{} {what}\n", s.line);
    match &s.kind {
        HStmtKind::Let { local, value } => out.push_str(&head(format!("let {local} {}", expr(value)))),
        HStmtKind::Assign { local, value } => out.push_str(&head(format!("assign {local} {}", expr(value)))),
        HStmtKind::Compound { local, op, value } => out.push_str(&head(format!("compound {local} {op:?} {}", expr(value)))),
        HStmtKind::PlaceSet { place, value } => out.push_str(&head(format!("set {} {}", place_text(place), expr(value)))),
        HStmtKind::PlaceCompound { place, op, value } => out.push_str(&head(format!("compound-at {} {op:?} {}", place_text(place), expr(value)))),
        HStmtKind::Expr(e) => out.push_str(&head(format!("expr {}", expr(e)))),
        HStmtKind::If { cond, then, els } => {
            out.push_str(&head(format!("if {}", expr(cond))));
            block(out, then, depth + 1);
            if let Some(e) = els {
                out.push_str(&format!("{pad}else\n"));
                block(out, e, depth + 1);
            }
        }
        HStmtKind::While { cond, body } => {
            out.push_str(&head(format!("while {}", expr(cond))));
            block(out, body, depth + 1);
        }
        HStmtKind::ForRange { var, start, end, inclusive, body } => {
            out.push_str(&head(format!("for-range {} {} {} {inclusive}", opt_local(*var), expr(start), expr(end))));
            block(out, body, depth + 1);
        }
        HStmtKind::ForArray { var, arr, body } => {
            out.push_str(&head(format!("for-array {} {}", opt_local(*var), expr(arr))));
            block(out, body, depth + 1);
        }
        HStmtKind::Return(v) => out.push_str(&head(format!("return {}", v.as_ref().map_or("-".to_string(), expr)))),
        HStmtKind::Raise(v) => out.push_str(&head(format!("raise {}", expr(v)))),
        HStmtKind::IfLet { local, value, then, els } => {
            out.push_str(&head(format!("if-let {local} {}", expr(value))));
            block(out, then, depth + 1);
            if let Some(e) = els {
                out.push_str(&format!("{pad}else\n"));
                block(out, e, depth + 1);
            }
        }
        HStmtKind::Seq(stmts) => {
            out.push_str(&head("seq".into()));
            for s in stmts {
                stmt(out, s, depth + 1);
            }
        }
        HStmtKind::Break => out.push_str(&head("break".into())),
        HStmtKind::Continue => out.push_str(&head("continue".into())),
        HStmtKind::Region { name, body, .. } => {
            out.push_str(&head(format!("region {name}")));
            block(out, body, depth + 1);
        }
    }
}

fn opt_local(l: Option<LocalId>) -> String {
    l.map_or("-".to_string(), |l| l.to_string())
}

fn place_text(p: &Place) -> String {
    let mut s = format!("{}", p.local);
    for step in &p.path {
        match step {
            Step::Field(f) => s.push_str(&format!(".{f}")),
            Step::Index { index, from_end } => s.push_str(&format!("[{}{}]", if *from_end { "-" } else { "" }, expr(index))),
            Step::Key(k) => s.push_str(&format!("{{{}}}", expr(k))),
        }
    }
    s
}

fn list(es: &[HExpr]) -> String {
    es.iter().map(expr).collect::<Vec<_>>().join(" ")
}

fn fields(fs: &[(usize, HExpr)]) -> String {
    fs.iter().map(|(i, e)| format!("{i}={}", expr(e))).collect::<Vec<_>>().join(" ")
}

/// An expression as `(kind parts… : type)`.
fn expr(e: &HExpr) -> String {
    let inner = match &e.kind {
        HExprKind::Int(v) => format!("int {v}"),
        HExprKind::Decimal(v) => format!("decimal {v}"),
        HExprKind::Float(v) => format!("float {}", v.to_bits()),
        HExprKind::Bool(b) => format!("bool {b}"),
        HExprKind::Str(s) => format!("str \"{}\"", esc_str(s)),
        HExprKind::Interp(pieces) => format!("interp {}", pieces.iter().map(piece).collect::<Vec<_>>().join(" ")),
        HExprKind::Local(id) => format!("local {id}"),
        HExprKind::Array(xs) => format!("array {}", list(xs)),
        HExprKind::Map(kvs) => format!("map {}", kvs.iter().map(|(k, v)| format!("{}={}", expr(k), expr(v))).collect::<Vec<_>>().join(" ")),
        HExprKind::Tuple(xs) => format!("tuple {}", list(xs)),
        HExprKind::IntNeg(x) => format!("int-neg {}", expr(x)),
        HExprKind::FloatNeg(x) => format!("float-neg {}", expr(x)),
        HExprKind::BitNot(x) => format!("bit-not {}", expr(x)),
        HExprKind::Not(x) => format!("not {}", expr(x)),
        HExprKind::Arith(op, a, b) => format!("{op:?} {} {}", expr(a), expr(b)),
        HExprKind::Cmp(op, a, b) => format!("{op:?} {} {}", expr(a), expr(b)),
        HExprKind::And(a, b) => format!("and {} {}", expr(a), expr(b)),
        HExprKind::Or(a, b) => format!("or {} {}", expr(a), expr(b)),
        HExprKind::Call(f, args) => format!("call {} {}", callee(*f), list(args)),
        HExprKind::Builtin(b, args) => format!("{b:?} {}", list(args)),
        HExprKind::Record { spread, fields: fs } => format!("record {}{}", spread.as_ref().map_or(String::new(), |s| format!("...{} ", expr(s))), fields(fs)),
        HExprKind::Variant { tag, fields: fs } => format!("variant {tag} {}", fields(fs)),
        HExprKind::Match { scrut, arms } => format!("match {} {}", expr(scrut), arms.iter().map(arm).collect::<Vec<_>>().join(" ")),
        HExprKind::None => "none".into(),
        HExprKind::Some(x) => format!("some {}", expr(x)),
        HExprKind::Field(x, f) => format!("field {} {f}", expr(x)),
        HExprKind::Index { arr, index, from_end } => format!("index {} {}{}", expr(arr), if *from_end { "-" } else { "" }, expr(index)),
        HExprKind::Key { map, key } => format!("key {} {}", expr(map), expr(key)),
        HExprKind::IfElse(c, a, b) => format!("if {} {} {}", expr(c), expr(a), expr(b)),
        HExprKind::Push(p, x) => format!("push {} {}", place_text(p), expr(x)),
        HExprKind::Append(p, x) => format!("append {} {}", place_text(p), expr(x)),
        HExprKind::Pop(p) => format!("pop {}", place_text(p)),
        HExprKind::Truncate(p, x) => format!("truncate {} {}", place_text(p), expr(x)),
        HExprKind::Sort(p, None) => format!("sort {}", place_text(p)),
        HExprKind::Sort(p, Some(r)) => format!("sort {} {} {}", place_text(p), expr(&r[0]), expr(&r[1])),
        HExprKind::Remove(p, x) => format!("remove {} {}", place_text(p), expr(x)),
        HExprKind::WriteBytes { place, order, at, value } => format!("write-bytes {order:?} {} {}{}", place_text(place), at.as_ref().map_or(String::new(), |a| format!("{} ", expr(a))), expr(value)),
        HExprKind::Inline { binds, body, .. } => format!("inline {} {}", binds.iter().map(|(l, v)| format!("{l}={}", expr(v))).collect::<Vec<_>>().join(" "), expr(body)),
        HExprKind::Each { op, arr, init, lambda: l } => format!("each {op:?} {}{} {}", expr(arr), init.as_ref().map_or(String::new(), |i| format!(" {}", expr(i))), lambda(l)),
        HExprKind::MakeFn(l, _) => format!("make-fn {}", lambda(l)),
        HExprKind::Lambda(l) => format!("lambda {}", lambda(l)),
        HExprKind::CallParam(f, args) => format!("call-param {f} {}", list(args)),
        HExprKind::CallFn(f, args) => format!("call-fn {} {}", expr(f), list(args)),
        HExprKind::Try(x) => format!("try {}", expr(x)),
        HExprKind::Catch { value, bind, handler } => format!("catch {} {} {}", expr(value), opt_local(*bind), match &**handler {
            HHandler::Value(e) => format!("value {}", expr(e)),
            HHandler::Jump(s) => format!("jump {{{}}}", inline_stmt(s)),
            HHandler::Block(b, None) => format!("{{{}}}", inline_block(b)),
            HHandler::Block(b, Some(v)) => format!("{{{} => {}}}", inline_block(b), expr(v)),
        }),
        HExprKind::ExternCall(idx, args) => format!("extern-call {idx} {}", list(args)),
        HExprKind::LogWrite(w) => format!("log-write {} \"{}\" \"{}\" \"{}\" [{}] [{}]", w.level, esc_str(&w.event), esc_str(&w.module), esc_str(&w.at),
            w.message.iter().map(piece).collect::<Vec<_>>().join(" "), w.fields.iter().map(|(k, v)| format!("{k}={}", expr(v))).collect::<Vec<_>>().join(" ")),
        // Later sub-slices' forms: a function using them is skipped.
        other => format!("later {}", format!("{other:?}").split(['(', ' ', '{']).next().unwrap_or("")),
    };
    format!("({inner} : {})", ty(&e.ty))
}

/// A lambda: its parameters' locals, then its body.
fn lambda(l: &HLambda) -> String {
    format!("fn({}) {}", l.params.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "), expr(&l.body))
}

fn piece(p: &HPiece) -> String {
    match p {
        HPiece::Lit(s) => format!("\"{}\"", esc_str(s)),
        HPiece::Hole(e, spec) => match spec {
            None => format!("{{{}}}", expr(e)),
            Some(s) => format!("{{{}:{}{}{}}}", expr(e), s.align.map_or(String::new(), |c| c.to_string()),
                s.width.map_or(String::new(), |w| w.to_string()), s.prec.map_or(String::new(), |p| format!(".{p}"))),
        },
    }
}

fn arm(a: &HArm) -> String {
    let guard = a.guard.as_ref().map_or(String::new(), |g| format!(" if {}", expr(g)));
    let body = match &a.body {
        HArmBody::Expr(e) => expr(e),
        HArmBody::Block(b) => format!("{{{}}}", inline_block(b)),
        HArmBody::Valued(b, e) => format!("{{{} => {}}}", inline_block(b), expr(e)),
    };
    format!("[{}{guard} -> {body}]", pat(&a.pat))
}

/// A block inside an expression, on one line.
fn inline_block(b: &HBlock) -> String {
    let mut s = String::new();
    block(&mut s, b, 0);
    s.trim_end().replace('\n', "; ")
}

/// A statement inside an expression, on one line.
fn inline_stmt(st: &HStmt) -> String {
    let mut s = String::new();
    stmt(&mut s, st, 0);
    s.trim_end().replace('\n', "; ")
}

fn pat(p: &HPat) -> String {
    match p {
        HPat::Wild => "_".into(),
        HPat::Bind(id) => format!("bind {id}"),
        HPat::Int(v) => v.to_string(),
        HPat::Range { lo, hi, inclusive } => format!("{lo}{}{hi}", if *inclusive { "..=" } else { ".." }),
        HPat::Bool(b) => b.to_string(),
        HPat::Str(s) => format!("\"{}\"", esc_str(s)),
        HPat::Variant { tag, fields } => format!("variant {tag}({})", fields.iter().map(|(i, p)| format!("{i}={}", pat(p))).collect::<Vec<_>>().join(" ")),
        HPat::Or(ps) => format!("or({})", ps.iter().map(pat).collect::<Vec<_>>().join(" ")),
        HPat::None => "none".into(),
        HPat::Some(p) => format!("some {}", pat(p)),
        HPat::Member(i, p) => format!("member {i} {}", pat(p)),
    }
}

fn esc_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('"', "\\\"").replace('\t', "\\t").replace('\r', "\\r")
}
