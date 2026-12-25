//! Read-only semantic projection from checked HIR, not source heuristics.
use fastc_check::hir::{HExprKind, HProgram, Ty};
use std::collections::BTreeSet;

#[path = "symbols_project.rs"]
mod symbols_project;

pub(crate) fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                use std::fmt::Write;
                write!(out, "\\u{:04x}", c as u32).unwrap();
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fields<'a>(items: impl Iterator<Item = (&'a str, &'a Ty)>) -> String {
    items.map(|(name, ty)| format!("{{\"name\":{},\"type\":{}}}", quote(name), quote(&ty.name())))
        .collect::<Vec<_>>().join(",")
}

// Follow checked type identities, not names parsed from display strings.
fn collect_type_ids(ty: &Ty, p: &HProgram, ids: &mut BTreeSet<usize>) {
    let mut pending = vec![ty];
    while let Some(ty) = pending.pop() {
        match ty {
            Ty::Record(r) | Ty::Sum(r) => {
                // A copy of a generic type is listed as the generic type.
                let shown = p.types.get(r.id).and_then(|t| t.copy_of).unwrap_or(r.id);
                if ids.insert(shown) {
                    if let Some(t) = p.types.get(r.id) {
                        for v in &t.variants {
                            pending.extend(v.fields.iter().map(|(_, field)| field));
                        }
                    }
                }
                pending.extend(r.args.iter());
            }
            Ty::Array(t) | Ty::Opt(t) => pending.push(t),
            Ty::Map(k, v) => { pending.push(k); pending.push(v); }
            Ty::Tuple(ts) | Ty::Errs(ts) => pending.extend(ts.iter()),
            Ty::Fn(ts, ret) | Ty::Fail(ret, ts) => {
                pending.extend(ts.iter());
                pending.push(ret);
            }
            _ => {}
        }
    }
}

fn related_types(p: &HProgram, name: &str, locals: bool) -> BTreeSet<usize> {
    let mut ids = BTreeSet::new();
    for f in p.fns.iter().filter(|f| f.name == name && f.instance == 0) {
        for &i in &f.params { collect_type_ids(&f.locals[i].ty, p, &mut ids); }
        collect_type_ids(&f.ret, p, &mut ids);
        if let Some(errors) = &f.errs {
            for ty in errors { collect_type_ids(ty, p, &mut ids); }
        }
        if locals {
            for local in &f.locals { collect_type_ids(&local.ty, p, &mut ids); }
        }
    }
    for g in p.generics.iter().filter(|g| g.name == name && g.module == 0) {
        for (_, ty, _, _) in &g.params { collect_type_ids(ty, p, &mut ids); }
        collect_type_ids(&g.ret, p, &mut ids);
        for ty in g.errs.iter().flatten() { collect_type_ids(ty, p, &mut ids); }
    }
    for d in p.predicates.iter().filter(|d| d.name == name) {
        for (_, ty) in &d.params { collect_type_ids(ty, p, &mut ids); }
    }
    for (i, t) in p.types.iter().enumerate().filter(|(_, t)| t.name == name) {
        ids.insert(i);
        for v in &t.variants {
            for (_, field) in &v.fields { collect_type_ids(field, p, &mut ids); }
        }
    }
    ids
}

/// A generic function as declared, with its type parameters and the
/// interfaces each requires. Its body is checked once per set of type
/// arguments, so it has no locals of its own to show.
fn generic_entry(p: &HProgram, g: &fastc_check::hir::HGeneric) -> String {
    let params = g.params.iter().map(|(name, ty, borrow, by_ref)| format!("{{\"name\":{},\"type\":{},\"borrow\":{borrow},\"mut\":{by_ref}}}",
        quote(name), quote(&ty.name()))).collect::<Vec<_>>().join(",");
    let errors = g.errs.as_ref().map_or_else(|| "null".into(), |es| format!("[{}]", es.iter().map(|e| quote(&e.name())).collect::<Vec<_>>().join(",")));
    let type_params = g.generics.iter().map(|t| {
        let bounds = fastc_check::hir::bound::names(t.bounds).into_iter().map(quote)
            .chain(t.ifaces.iter().filter_map(|&i| fastc_check::operator::Op::of_id(i).map(|o| o.constraint().to_string()).or_else(|| p.types.get(i).map(|ty| ty.name.clone()))).map(|n| quote(&n))).collect::<Vec<_>>().join(",");
        format!("{{\"name\":{},\"bounds\":[{bounds}]}}", quote(&t.name))
    }).collect::<Vec<_>>().join(",");
    format!("{{\"name\":{},\"line\":{},\"type_parameters\":[{type_params}],\"parameters\":[{params}],\"return\":{},\"errors\":{errors}}}",
        quote(&g.name), g.line, quote(&g.ret.name()))
}

/// One module of a checked module graph: the declared functions and the
/// types that are its own, by index, with each function's name as
/// declared (the graph's HIR names are mangled).
pub(crate) struct Scope {
    pub fn_names: Vec<Option<String>>,
    pub types: Vec<bool>,
}

fn projection_context(p: &HProgram, include_locals: bool, tests: &str, selected: Option<&str>, related: bool, extra: BTreeSet<usize>) -> String {
    projection_scoped(p, include_locals, tests, selected, related, extra, None)
}

pub(crate) fn projection_scoped(p: &HProgram, include_locals: bool, tests: &str, selected: Option<&str>, related: bool, extra: BTreeSet<usize>, scope: Option<&Scope>) -> String {
    let mut ids = if related { selected.map(|name| related_types(p, name, include_locals)).unwrap_or_default() } else { BTreeSet::new() };
    ids.extend(extra);
    // Declared functions only: copies of generic functions (ADR 0058) and
    // functions the compiler makes come after them, and a generic
    // function's own entry is empty, so it is shown as declared.
    let name_of = |index: usize, f: &'_ fastc_check::hir::HFn| -> Option<String> {
        match scope {
            Some(scope) => scope.fn_names.get(index).cloned().flatten(),
            None => Some(f.name.clone()),
        }
    };
    let functions = p.fns.iter().enumerate().take(p.declared).filter_map(|(index, f)| Some((index, f, name_of(index, f)?)))
        .filter(|(_, _, name)| selected.is_none_or(|s| name == s)).filter(|(_, f, name)| f.instance == 0 && !fastc_syntax::testing::is_test_function(name) && !fastc_syntax::defaults::is_default_function(name)).map(|(index, f, name)| {
        if let Some(g) = p.generics.iter().find(|g| g.index == index) {
            return generic_entry(p, g);
        }
        let params = f.params.iter().map(|&i| format!("{{\"name\":{},\"type\":{},\"borrow\":{},\"mut\":{}}}",
            quote(&f.locals[i].name), quote(&f.locals[i].ty.name()), f.locals[i].borrow.is_some(), f.locals[i].by_ref)).collect::<Vec<_>>().join(",");
        let errors = f.errs.as_ref().map_or_else(|| "null".into(), |es| format!("[{}]", es.iter().map(|e| quote(&e.name())).collect::<Vec<_>>().join(",")));
        let locals = if include_locals {
            let regions = region_of_locals(f);
            let entries = f.locals.iter().enumerate().map(|(id, l)| {
                let kind = match l.kind {
                    fastc_check::hir::LocalKind::Param => "parameter",
                    fastc_check::hir::LocalKind::Var => "variable",
                    fastc_check::hir::LocalKind::LoopVar => "loop",
                    fastc_check::hir::LocalKind::Pattern => "pattern",
                    fastc_check::hir::LocalKind::Caught => "caught",
                };
                let region = regions.get(&id).map_or_else(|| "null".to_string(), |r| quote(r));
                format!("{{\"id\":{id},\"name\":{},\"type\":{},\"kind\":{},\"mutable\":{},\"region\":{region}}}", quote(&l.name), quote(&l.ty.name()), quote(kind), l.mutable)
            }).collect::<Vec<_>>().join(",");
            format!(",\"locals\":[{entries}]")
        } else { String::new() };
        format!("{{\"name\":{},\"line\":{},\"parameters\":[{}],\"return\":{},\"errors\":{}{locals}}}", quote(&name), f.line, params, quote(&f.ret.name()), errors)
    }).collect::<Vec<_>>().join(",");
    // A generic type is shown once, as declared, not once per copy.
    let types = p.types.iter().enumerate().filter(|(_, t)| t.copy_of.is_none())
        .filter(|(i, _)| scope.is_none_or(|s| s.types.get(*i).copied().unwrap_or(false)))
        .filter(|(i, t)| ids.contains(i) || selected.is_none_or(|name| t.name == name)).map(|(i, t)| {
        let variants = t.variants.iter().map(|v| format!("{{\"name\":{},\"fields\":[{}]}}", quote(&v.name), fields(v.fields.iter().map(|(n,t)| (n.as_str(),t))))).collect::<Vec<_>>().join(",");
        // A `table` record (ADR 0083 section 10) names its table.
        let table = p.tables.iter().find(|r| r.ty == i).map_or_else(String::new, |r|
            format!(",\"table\":{{\"database\":{},\"name\":{},\"key\":{}}}", quote(&r.database), quote(&r.table), quote(&r.key)));
        format!("{{\"name\":{},\"sum\":{},\"variants\":[{}]{table}}}", quote(&t.name), t.sum, variants)
    }).collect::<Vec<_>>().join(",");
    let predicates = p.predicates.iter().filter(|d| d.module == 0 && selected.is_none_or(|name| d.name == name)).map(|d| {
        let params = fields(d.params.iter().map(|(n, t)| (n.as_str(), t)));
        let database = d.database.as_deref().map_or_else(|| "null".to_string(), quote);
        format!("{{\"name\":{},\"line\":{},\"parameters\":[{params}],\"database\":{database}}}", quote(&d.name), d.line)
    }).collect::<Vec<_>>().join(",");
    // Constants (ADR 0116), with their computed values.
    let constants = p.constants.iter().filter(|k| k.module == 0 && selected.is_none_or(|name| k.name == name)).map(|k| {
        let value = match &k.value {
            // A `u64` past `int`'s range is held as the negative `i64`
            // of the same bits: shown as written.
            HExprKind::Int(n) if k.ty == fastc_check::hir::Ty::Fixed(fastc_check::hir::Fixed::U64) => (*n as u64).to_string(),
            HExprKind::Int(n) => n.to_string(),
            HExprKind::Float(f) => format!("{f:?}"),
            HExprKind::Decimal(n) => match k.ty {
                fastc_check::hir::Ty::Decimal(d) => quote(&decimal_text(*n, d.scale)),
                _ => n.to_string(),
            },
            HExprKind::Bool(b) => b.to_string(),
            HExprKind::Str(s) => quote(s),
            _ => "null".into(),
        };
        format!("{{\"name\":{},\"line\":{},\"type\":{},\"value\":{value}}}", quote(&k.name), k.line, quote(&k.ty.name()))
    }).collect::<Vec<_>>().join(",");
    format!("{{\"schema\":\"fastc.symbols.v1\",\"functions\":[{functions}],\"types\":[{types}],\"constants\":[{constants}],\"predicates\":[{predicates}],\"tests\":[{tests}]}}")
}

#[cfg(test)]
fn projection_selected(p: &HProgram, include_locals: bool, tests: &str, selected: Option<&str>, related: bool) -> String {
    projection_context(p, include_locals, tests, selected, related, BTreeSet::new())
}

#[cfg(test)]
fn projection(p: &HProgram, include_locals: bool, tests: &str) -> String {
    projection_selected(p, include_locals, tests, None, false)
}


#[derive(Default)]
struct Calls {
    direct: BTreeSet<usize>,
    foreign: BTreeSet<usize>,
    indirect: bool,
}
impl Calls {
    fn block(&mut self, b: &fastc_check::hir::HBlock) {
        for s in &b.stmts { self.stmt(s); }
    }
    fn place(&mut self, p: &fastc_check::hir::Place) {
        use fastc_check::hir::Step;
        for step in &p.path {
            match step {
                Step::Field(_) => {},
                Step::Index { index, .. } | Step::Key(index) => self.expr(index),
            }
        }
    }
    fn stmt(&mut self, s: &fastc_check::hir::HStmt) {
        use fastc_check::hir::HStmtKind::*;
        match &s.kind {
            Let { value, .. } | Assign { value, .. } | Compound { value, .. }
            | Expr(value) | Raise(value) => self.expr(value),
            PlaceSet { place, value } | PlaceCompound { place, value, .. } => {
                self.place(place); self.expr(value);
            }
            If { cond, then, els } | IfLet { value: cond, then, els, .. } => {
                self.expr(cond); self.block(then);
                if let Some(b) = els { self.block(b); }
            }
            While { cond, body } | ForArray { arr: cond, body, .. } => {
                self.expr(cond); self.block(body);
            }
            ForRange { start, end, body, .. } => {
                self.expr(start); self.expr(end); self.block(body);
            }
            Return(value) => { if let Some(v) = value { self.expr(v); } }
            Seq(stmts) => { for s in stmts { self.stmt(s); } }
            Region { body, .. } => self.block(body),
            Break | Continue => {},
        }
    }
    fn pieces(&mut self, pieces: &[fastc_check::hir::HPiece]) {
        for piece in pieces {
            if let fastc_check::hir::HPiece::Hole(e, _) = piece { self.expr(e); }
        }
    }
    fn expr(&mut self, e: &fastc_check::hir::HExpr) {
        use fastc_check::hir::{HArmBody, HHandler};
        use fastc_check::hir::HExprKind::*;
        match &e.kind {
            Int(_) | Decimal(_) | Float(_) | Bool(_) | Str(_) | ApiDoc(_) | Local(_) | None => {},
            Interp(p) => self.pieces(p),
            LogWrite(log) => {
                self.pieces(&log.message);
                for (_, v) in &log.fields { self.expr(v); }
            }
            Array(xs) | Tuple(xs) | Builtin(_, xs) => {
                for x in xs { self.expr(x); }
            }
            Map(xs) => { for (k,v) in xs { self.expr(k); self.expr(v); } }
            IntNeg(x) | FloatNeg(x) | BitNot(x) | Not(x) | Some(x)
            | Try(x) | Field(x, _) => self.expr(x),
            Arith(_, a,b) | Cmp(_,a,b) | And(a,b) | Or(a,b)
            | Index { arr:a, index:b, .. } | Key { map:a, key:b } => {
                self.expr(a); self.expr(b);
            }
            Call(id, args) => {
                self.direct.insert(*id);
                for a in args { self.expr(a); }
            }
            ExternCall(id, args) => {
                self.foreign.insert(*id);
                for a in args { self.expr(a); }
            }
            CallParam(_, args) => {
                self.indirect = true;
                for a in args { self.expr(a); }
            }
            CallFn(f, args) => {
                self.indirect = true; self.expr(f);
                for a in args { self.expr(a); }
            }
            Lambda(l) | MakeFn(l, _) => self.expr(&l.body),
            Fallible { body, value, .. } => {
                self.block(body);
                if let std::option::Option::Some(v) = value { self.expr(v); }
            }
            Inline { binds, body, .. } => {
                for (_, v) in binds { self.expr(v); }
                self.expr(body);
            }
            Each { arr, init, lambda, .. } => {
                self.expr(arr);
                if let std::option::Option::Some(v) = init { self.expr(v); }
                self.expr(&lambda.body);
            }
            Push(p,v) | Append(p,v) | Remove(p,v) => { self.place(p); self.expr(v); }
            Pop(p) => self.place(p),
            Truncate(p, n) => { self.place(p); self.expr(n); }
            Sort(p, range) => { self.place(p); for n in range.iter().flat_map(|r| r.iter()) { self.expr(n); } }
            WriteBytes { place, at, value, .. } => {
                self.place(place);
                if let std::option::Option::Some(a) = at { self.expr(a); }
                self.expr(value);
            }
            Record { spread, fields } => {
                if let std::option::Option::Some(v) = spread { self.expr(v); }
                for (_,v) in fields { self.expr(v); }
            }
            Variant { fields, .. } => { for (_,v) in fields { self.expr(v); } }
            Match { scrut, arms } => {
                self.expr(scrut);
                for arm in arms {
                    if let std::option::Option::Some(g) = &arm.guard { self.expr(g); }
                    match &arm.body {
                        HArmBody::Expr(v) => self.expr(v),
                        HArmBody::Block(b) => self.block(b),
                        HArmBody::Valued(b, v) => { self.block(b); self.expr(v); }
                    }
                }
            }
            Catch { value, handler, .. } => {
                self.expr(value);
                match handler.as_ref() {
                    HHandler::Value(v) => self.expr(v),
                    HHandler::Jump(s) => self.stmt(s),
                    HHandler::Block(b, v) => {
                        self.block(b);
                        if let std::option::Option::Some(v) = v { self.expr(v); }
                    }
                }
            }
            IfElse(a,b,c) => { self.expr(a); self.expr(b); self.expr(c); }
        }
    }
}
fn call_context(p: &HProgram, name: &str) -> (String, BTreeSet<usize>) {
    let mut pending: Vec<usize> = p.fns.iter().enumerate()
        .filter(|(_, f)| f.name == name && f.instance == 0).map(|(i,_)| i).collect();
    let mut visited = BTreeSet::new();
    let mut rows = Vec::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) { continue; }
        let f = &p.fns[id];
        let mut calls = Calls::default();
        calls.block(&f.body);
        pending.extend(calls.direct.iter().copied().filter(|i| !visited.contains(i)));
        let direct = calls.direct.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let foreign = calls.foreign.iter().map(|i| quote(&p.externs[*i].name)).collect::<Vec<_>>().join(",");
        let params = fields(f.params.iter().map(|&i| (f.locals[i].name.as_str(), &f.locals[i].ty)));
        let errors = f.errs.as_ref().map_or_else(|| "null".into(), |es| format!("[{}]", es.iter().map(|e| quote(&e.name())).collect::<Vec<_>>().join(",")));
        rows.push((id, format!("{{\"id\":{id},\"name\":{},\"instance\":{},\"parameters\":[{params}],\"return\":{},\"errors\":{errors},\"direct\":[{direct}],\"foreign\":[{foreign}],\"indirect\":{}}}", quote(&f.name), f.instance, quote(&f.ret.name()), calls.indirect)));
    }
    rows.sort_by_key(|(id,_)| *id);
    (format!("[{}]", rows.into_iter().map(|(_,row)| row).collect::<Vec<_>>().join(",")), visited)
}

#[cfg(test)]
fn call_projection(p: &HProgram, name: &str) -> String {
    call_context(p, name).0
}

fn call_type_ids(p: &HProgram, functions: &BTreeSet<usize>, locals: bool) -> BTreeSet<usize> {
    let mut ids = BTreeSet::new();
    for &id in functions {
        let f = &p.fns[id];
        for &i in &f.params { collect_type_ids(&f.locals[i].ty, p, &mut ids); }
        collect_type_ids(&f.ret, p, &mut ids);
        if let Some(errors) = &f.errs {
            for ty in errors { collect_type_ids(ty, p, &mut ids); }
        }
        if locals {
            for local in &f.locals { collect_type_ids(&local.ty, p, &mut ids); }
        }
    }
    ids
}

// A portable change detector, not a cryptographic identity or authorization token.
pub(crate) fn revision(src: &str) -> String {
    let hash = src.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{hash:016x}:{}", src.len())
}

pub(crate) fn failure(status: &str, code: &str) {
    println!("{{\"schema\":\"fastc.symbols.v1\",\"status\":{},\"error_code\":{}}}", quote(status), quote(code));
}

// Budget includes the newline and the complete encoded response.
pub(crate) fn fits_budget(response: &str, budget: Option<usize>) -> bool {
    budget.is_none_or(|n| response.len() < n)
}

/// A file's tests as `fastc.symbols.v1` lists them, from its parsed source.
pub(crate) fn tests_json(src: &str, program: &fastc_syntax::ast::Program) -> String {
    let params = |t: &fastc_syntax::ast::TestDecl| if t.params.is_empty() { "null".to_string() } else {
        let each: Vec<String> = t.params.iter().map(|p| {
            let ty = p.ty.span();
            format!("{{\"name\":{},\"type\":{}}}", quote(&p.name), quote(&src[ty.start as usize..ty.end as usize]))
        }).collect();
        format!("[{}]", each.join(","))
    };
    program.tests.iter().map(|t| format!("{{\"name\":{},\"line\":{},\"panics\":{},\"cases\":{},\"params\":{}}}",
        quote(&t.name), 1 + src[..t.name_span.start as usize].matches('\n').count(),
        t.panics.as_deref().map_or_else(|| "null".into(), quote),
        t.cases.as_ref().map_or_else(|| "null".into(), |c| c.items.len().to_string()), params(t))).collect::<Vec<_>>().join(",")
}

/// Properties call std.property, which the parser imports for them
/// (ADR 0101): `tests_json` lists them, and the rest of the file is
/// projected without them, a standalone file as one file.
pub(crate) fn leave_properties(parsed: &mut super::module_cli::ParsedEntry) {
    let Some(at) = parsed.0.tests.iter().find(|t| !t.params.is_empty()).map(|t| t.name_span) else { return };
    parsed.1.imports.retain(|i| !(i.span.start == i.span.end && i.path.qualified() == "std.property"));
    if !super::has_modules(parsed) {
        fastc_syntax::testing::add_main(&mut parsed.0, at);
    }
    parsed.0.tests.retain(|t| t.params.is_empty());
}

pub fn run(args: &[String]) -> i32 {
    let (args, budget) = if args.len() >= 2 && args[args.len()-2] == "--budget" {
        match args[args.len()-1].parse::<usize>() {
            Ok(n) if (128..=262144).contains(&n) => (&args[..args.len()-2], Some(n)),
            _ => { failure("invocation_error", "FC_INVALID_SYMBOLS_ARGUMENTS"); return 2; }
        }
    } else { (args, None) };
    let (args, calls) = if args.last().is_some_and(|a| a == "--calls") {
        (&args[..args.len()-1], true)
    } else { (args, false) };
    let (file, flag, include_locals, selected, related) = match args {
        [file, flag] => (file, flag, false, None, false),
        [file, flag, locals] if locals == "--locals" => (file, flag, true, None, false),
        [file, flag, select, name] if select == "--name" && !name.is_empty() => (file, flag, false, Some(name.as_str()), false),
        [file, flag, locals, select, name] if locals == "--locals" && select == "--name" && !name.is_empty() => (file, flag, true, Some(name.as_str()), false),
        [file, flag, select, name, rel] if select == "--name" && !name.is_empty() && rel == "--related-types" => (file, flag, false, Some(name.as_str()), true),
        [file, flag, locals, select, name, rel] if locals == "--locals" && select == "--name" && !name.is_empty() && rel == "--related-types" => (file, flag, true, Some(name.as_str()), true),
        _ => { failure("invocation_error", "FC_INVALID_SYMBOLS_ARGUMENTS"); return 2; }
    };
    if flag != "--json" || file.starts_with('-') || (calls && selected.is_none()) {
        failure("invocation_error", "FC_INVALID_SYMBOLS_ARGUMENTS"); return 2;
    }
    // A directory or a `fastc.toml`: every module of the project (6.9).
    let target = std::path::Path::new(file);
    if target.is_dir() || target.file_name().is_some_and(|n| n == "fastc.toml") {
        if calls || related {
            failure("invocation_error", "FC_SYMBOLS_MODULES_UNSUPPORTED"); return 2;
        }
        return symbols_project::run_project(target, include_locals, selected, budget);
    }
    let (path, src) = match super::read_source(file) {
        Ok(x) => x,
        Err(_) => { failure("io_error", "FC_SOURCE_READ_FAILED"); return 3; }
    };
    let rev = revision(&src);
    let mut parsed = fastc_syntax::parser::parse_module(&src);
    let tests = tests_json(&src, &parsed.0);
    leave_properties(&mut parsed);
    if super::has_modules(&parsed) {
        // A module file (6.9): its own declarations, checked with what it
        // imports. Call graphs and related types stay single-file.
        if calls || related {
            failure("invocation_error", "FC_SYMBOLS_MODULES_UNSUPPORTED"); return 2;
        }
        let (code, members) = match symbols_project::module_members(&path, &src, parsed, &tests, include_locals, selected) {
            Ok(members) => (0, format!("{{\"status\":\"ok\",\"revision\":{},\"schema\":\"fastc.symbols.v1\",{members}}}", quote(&rev))),
            Err(diagnostics) => (1, format!("{{\"schema\":\"fastc.symbols.v1\",\"status\":\"source_error\",\"revision\":{},\"diagnostics\":[{}]}}", quote(&rev), diagnostics.join(","))),
        };
        if !fits_budget(&members, budget) {
            eprintln!("error: semantic context exceeds byte budget");
            return 2;
        }
        println!("{members}");
        return code;
    }
    fastc_syntax::testing::include(&mut parsed.0);
    let sf = fastc_syntax::SourceFile::new(path, src);
    match super::check_parsed(&sf, parsed) {
        Ok(p) => {
            let graph = if calls { Some(call_context(&p, selected.unwrap())) } else { None };
            let extra = if related { graph.as_ref().map(|(_, ids)| call_type_ids(&p, ids, include_locals)).unwrap_or_default() } else { BTreeSet::new() };
            let body = projection_context(&p, include_locals, if selected.is_some() { "" } else { &tests }, selected, related, extra);
            let response = if let Some((graph, _)) = graph {
                format!("{{\"status\":\"ok\",\"revision\":{},{},\"calls\":{graph}}}", quote(&rev), &body[1..body.len()-1])
            } else {
                format!("{{\"status\":\"ok\",\"revision\":{},{}", quote(&rev), &body[1..])
            };
            if !fits_budget(&response, budget) {
                eprintln!("error: semantic context exceeds byte budget");
                return 2;
            }
            println!("{response}");
            0
        }
        Err(d) => {
            let response = format!("{{\"schema\":\"fastc.symbols.v1\",\"status\":\"source_error\",\"revision\":{},\"diagnostics\":{}}}", quote(&rev), sf.to_json(&d));
            if !fits_budget(&response, budget) {
                eprintln!("error: diagnostics exceed byte budget");
                return 2;
            }
            println!("{response}");
            1
        }
    }
}

#[test]
fn revision_detects_source_changes() {
    assert_eq!(revision(""), "fnv1a64:cbf29ce484222325:0");
    assert_eq!(revision("a"), "fnv1a64:af63dc4c8601ec8c:1");
    assert_ne!(revision("a"), revision("b"));
    assert_ne!(revision("a"), revision("a\n"));
}

#[test]
fn symbols_project_checked_types() {
    let src = "type Expense(amount: int)\nfn twice(x: int) -> int = x * 2\nfn main() { print(twice(2)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, false, "");
    assert!(out.contains("\"name\":\"twice\""));
    assert!(out.contains("\"parameters\":[{\"name\":\"x\",\"type\":\"int\",\"borrow\":false,\"mut\":false}]"));
    assert!(out.contains("\"name\":\"Expense\""));
    assert!(out.contains("\"name\":\"amount\",\"type\":\"int\""));
}

/// The innermost region each local is declared in (ADR 0067 O5). The walk
/// reaches inner regions first.
fn region_of_locals(f: &fastc_check::hir::HFn) -> std::collections::HashMap<usize, String> {
    use fastc_check::hir::{HStmt, HStmtKind};
    use fastc_check::visit::by_ref::{walk_block, Node};
    let mut out = std::collections::HashMap::new();
    walk_block(&f.body, &mut |n| {
        let Node::Stmt(HStmt { kind: HStmtKind::Region { name, body, .. }, .. }) = n else { return };
        walk_block(body, &mut |n| match n {
            Node::Stmt(HStmt { kind: HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. }, .. })
            | Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(local), .. } | HStmtKind::ForArray { var: Some(local), .. }, .. }) => {
                out.entry(*local).or_insert_with(|| name.clone());
            }
            _ => {}
        });
    });
    out
}

#[test]
fn symbols_mark_locals_declared_in_a_region() {
    let src = "fn main() {\n    mut n = 0\n    region outer {\n        a = [1]\n        region inner {\n            b = [2]\n            n = a.count() + b.count()\n        }\n    }\n    print(n)\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, true, "");
    assert!(out.contains("\"name\":\"n\",\"type\":\"int\",\"kind\":\"variable\",\"mutable\":true,\"region\":null"), "{out}");
    assert!(out.contains("\"name\":\"a\",\"type\":\"[int]\",\"kind\":\"variable\",\"mutable\":false,\"region\":\"outer\""), "{out}");
    assert!(out.contains("\"name\":\"b\",\"type\":\"[int]\",\"kind\":\"variable\",\"mutable\":false,\"region\":\"inner\""), "{out}");
}

#[test]
fn symbols_include_inferred_locals_only_when_requested() {
    let src = "fn main() {\n values = [1, 2]\n mut total = 0\n for x in values { total = total + x }\n print(total)\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    assert!(!projection(&p, false, "").contains("\"locals\""));
    let out = projection(&p, true, "");
    assert!(out.contains("\"name\":\"values\",\"type\":\"[int]\",\"kind\":\"variable\",\"mutable\":false"));
    assert!(out.contains("\"name\":\"total\",\"type\":\"int\",\"kind\":\"variable\",\"mutable\":true"));
    assert!(out.contains("\"name\":\"x\",\"type\":\"int\",\"kind\":\"loop\""));
}

#[test]
fn selected_projection_uses_checked_names() {
    let src = "type Expense(amount: int)\nfn twice(x: int) -> int = x * 2\nfn main() { print(twice(2)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection_selected(&p, true, "", Some("twice"), false);
    assert!(out.contains("\"name\":\"twice\""));
    assert!(!out.contains("\"name\":\"main\""));
    assert!(!out.contains("\"name\":\"Expense\""));
    let missing = projection_selected(&p, false, "", Some("missing"), false);
    assert!(missing.contains("\"functions\":[],\"types\":[]"));
}

#[test]
fn related_projection_follows_nested_checked_types() {
    let src = "type Item(amount: int)\ntype Order(items: [Item])\ntype Unrelated(value: int)\nfn total(order: Order) -> int = order.items.count()\nfn main() { print(total(Order(items: [Item(amount: 1)]))) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection_selected(&p, false, "", Some("total"), true);
    assert!(out.contains("\"name\":\"Order\""));
    assert!(out.contains("\"name\":\"Item\""));
    assert!(!out.contains("\"name\":\"Unrelated\""));
    assert!(!out.contains("\"name\":\"main\""));
}

#[test]
fn call_projection_follows_transitive_calls() {
    let src = "fn leaf(x: int) -> int = x + 1\nfn middle(x: int) -> int = leaf(x)\nfn main() { print(middle(2)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = call_projection(&p, "middle");
    assert!(out.contains("\"name\":\"middle\""));
    assert!(out.contains("\"name\":\"leaf\""));
    assert!(out.contains("\"parameters\":[{\"name\":\"x\",\"type\":\"int\"}]"));
    assert!(out.contains("\"return\":\"int\""));
    assert!(out.contains("\"errors\":null"));
    assert!(!out.contains("\"name\":\"main\""));
    assert_eq!(call_projection(&p, "missing"), "[]");
}

#[test]
fn semantic_budget_counts_utf8_and_newline() {
    assert!(fits_budget("é", Some(3)));
    assert!(!fits_budget("é", Some(2)));
    assert!(fits_budget("é", None));
}

#[test]
fn downstream_signature_types_join_context() {
    let src = "type Item(amount: int)\nfn leaf(x: Item) -> int = x.amount\nfn middle(x: int) -> int = leaf(Item(amount: x))\nfn main() { print(middle(2)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let (_, functions) = call_context(&p, "middle");
    let ids = call_type_ids(&p, &functions, false);
    let out = projection_context(&p, false, "", Some("middle"), true, ids);
    assert!(out.contains("\"name\":\"Item\""));
    assert!(!projection_selected(&p, false, "", Some("middle"), true).contains("\"name\":\"Item\""));
}

#[test]
fn call_graph_terminates_on_recursive_functions() {
    let src = "fn down(n: int) -> int {\n if n <= 0 then return 0\n down(n - 1)\n}\nfn main() { print(down(3)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let (out, ids) = call_context(&p, "down");
    assert_eq!(ids.len(), 1);
    let id = ids.iter().next().unwrap();
    assert!(out.contains(&format!("\"direct\":[{id}]")));
}

#[test]
fn symbols_list_predicates_with_their_parameters() {
    let src = "type Search(text: str, genre: str)\npredicate matching(s: Search, pattern: str) { ($s.text = '' OR title LIKE $pattern) }\nfn main() {\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, false, "");
    assert!(out.contains("\"predicates\":[{\"name\":\"matching\",\"line\":2,\"parameters\":[{\"name\":\"s\",\"type\":\"Search\"},{\"name\":\"pattern\",\"type\":\"str\"}],\"database\":\"main\"}]"), "{out}");
    let out = projection_selected(&p, false, "", Some("matching"), true);
    assert!(out.contains("\"name\":\"Search\""), "{out}");
    assert!(out.contains("\"functions\":[]"), "{out}");
}

#[test]
fn symbols_show_generic_functions_and_types_as_declared() {
    let src = "type Pair[A, B](a: A, b: B)\nfn first[T](xs: [T]) -> T? = xs.first()\nfn biggest[T: Ordered](a: T, b: T) -> T = if a > b then a else b\n\
        fn swap[A, B](p: Pair[A, B]) -> Pair[B, A] = Pair(a: p.b, b: p.a)\nfn main() {\n    print(first([1, 2]), biggest(3, 4), swap(Pair(a: 1, b: \"x\")).a)\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, false, "");
    assert!(out.contains("{\"name\":\"first\",\"line\":2,\"type_parameters\":[{\"name\":\"T\",\"bounds\":[]}],\"parameters\":[{\"name\":\"xs\",\"type\":\"[T]\",\"borrow\":false,\"mut\":false}],\"return\":\"T?\",\"errors\":null}"), "{out}");
    assert!(out.contains("\"name\":\"biggest\",\"line\":3,\"type_parameters\":[{\"name\":\"T\",\"bounds\":[\"Eq\",\"Ordered\"]}]"), "{out}");
    assert!(out.contains("\"return\":\"Pair[B, A]\""), "{out}");
    // No copies, and each generic type once.
    assert!(!out.contains("__t") && !out.contains("fcgeneric_unused"), "{out}");
    assert_eq!(out.matches("{\"name\":\"Pair\",\"sum\"").count(), 1, "{out}");
    let out = projection_selected(&p, false, "", Some("swap"), true);
    assert!(out.contains("\"types\":[{\"name\":\"Pair\""), "{out}");
}

#[test]
fn symbols_name_operator_constraints() {
    // ADR 0120: the compiler's own interfaces are named like declared ones.
    let src = "fn sum[T: Add + Neg + Show](xs: [T], zero: T) -> T = -xs.reduce(zero, (a, b) => a + b)\nfn main() {\n    print(sum([1, 2], 0))\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, false, "");
    assert!(out.contains("\"type_parameters\":[{\"name\":\"T\",\"bounds\":[\"Show\",\"Add\",\"Neg\"]}]"), "{out}");
}

/// `units` of 10^-`scale`, as a program prints it.
fn decimal_text(units: i128, scale: u32) -> String {
    let scale = scale as usize;
    let digits = format!("{:0>width$}", units.unsigned_abs(), width = scale + 1);
    let (whole, part) = digits.split_at(digits.len() - scale);
    format!("{}{whole}{}{part}", if units < 0 { "-" } else { "" }, if scale > 0 { "." } else { "" })
}
