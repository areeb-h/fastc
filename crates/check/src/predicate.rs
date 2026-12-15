//! `predicate` declarations and `@{…}` splices (ADR 0083 section 9).
//!
//! A predicate is checked once where it is declared: its parameters'
//! types, that each `$name` names one of them, that each `@{…}` in it
//! names a predicate of its module with the right number of arguments,
//! that no predicate uses itself, and that its text can't escape the
//! parentheses it is spliced in. Where it is spliced, its arguments are
//! evaluated once, left to right, into locals named after its
//! parameters; its body's values are then checked with only those
//! locals in scope, so a predicate sees nothing of the function using
//! it. A path such as `$s.genre` used twice binds one numbered parameter.
use crate::hir::*;
use crate::*;
use fastc_data::scan::{self, Piece};
use fastc_syntax::ast::{Expr, ExprKind, PredicateDecl, SqlPart};

/// A declared predicate, as a splice needs it.
#[derive(Clone)]
pub(crate) struct Predicate {
    pub params: Vec<(String, Ty, Span)>,
    pub body: Vec<SqlPart>,
    pub line: usize,
    /// The database its module's blocks use, when it can be told.
    pub database: Option<String>,
    /// False once anything in its declaration was refused: splicing it
    /// then reports nothing more.
    pub ok: bool,
}

/// What building a block's text gathers, spliced predicates included.
#[derive(Default)]
pub(crate) struct Built {
    pub text: String,
    pub binds: Vec<(LocalId, HExpr)>,
    pub params: Vec<HExpr>,
    pub refusals: Vec<HExpr>,
    pub values: Vec<(fastc_data::DataType, Span, String)>,
    pub failed: bool,
    /// The block's database, which every spliced predicate must share.
    pub database: Option<String>,
    /// Each predicate spliced, and the line it is declared on.
    pub spliced: Vec<(String, usize)>,
}

impl Checker<'_> {
    /// Checks a module's predicates and records them for its blocks.
    pub(crate) fn collect_predicates(&mut self, module: usize, decls: &[PredicateDecl]) {
        let database = self.predicate_database(module, decls.first().map(|d| d.name_span));
        for d in decls {
            let mark = self.diags.len();
            let mut params: Vec<(String, Ty, Span)> = Vec::new();
            for p in &d.params {
                if params.iter().any(|(n, _, _)| *n == p.name) {
                    self.err(p.span, format!("parameter `{}` appears twice", p.name), "");
                }
                let ty = self.resolve_type(&p.ty);
                params.push((p.name.clone(), ty, p.span));
            }
            let engine = fastc_data::project::get().engine_of(database.as_deref());
            let pieces: Vec<Piece> = d.body.iter().map(|p| match p {
                SqlPart::Text(t, s) => Piece::Text(t, s.start as usize),
                _ => Piece::Value,
            }).collect();
            for problem in scan::predicate(engine, &pieces) {
                self.err(Span::new(problem.start, problem.end.max(problem.start + 1)), problem.message, problem.help);
            }
            for part in &d.body {
                if let SqlPart::Value(e) = part {
                    if let Some(root) = path_root(e) {
                        if !params.iter().any(|(n, _, _)| n == root) {
                            self.err(e.span, format!("`${root}` names no parameter of predicate `{}`", d.name),
                                format!("a predicate sees only its parameters: add `{root}: T` to them and pass it at the `@{{…}}`"));
                        }
                    }
                }
            }
            let line = self.line(d.name_span);
            let ok = self.diags.len() == mark;
            self.sql.predicates.insert((module, d.name.clone()), Predicate { params, body: d.body.clone(), line, database: database.clone(), ok });
        }
        // Splices inside predicates, once every name of the module is known.
        for d in decls {
            let mut good = true;
            for part in &d.body {
                let SqlPart::Splice { name, name_span, args, .. } = part else { continue };
                match self.sql.predicates.get(&(module, name.clone())).map(|p| p.params.len()) {
                    None => {
                        self.err(*name_span, format!("there is no predicate `{name}` in this module"), self.no_predicate_help(name));
                        good = false;
                    }
                    Some(n) if n != args.len() => {
                        self.err(*name_span, format!("predicate `{name}` takes {n} argument{}, but {} {} given",
                            if n == 1 { "" } else { "s" }, args.len(), if args.len() == 1 { "is" } else { "are" }), "pass one argument for each of its parameters, in order");
                        good = false;
                    }
                    _ => {}
                }
            }
            if !good {
                self.sql.predicates.get_mut(&(module, d.name.clone())).expect("collected").ok = false;
            }
        }
        // A predicate using itself, directly or through others, would
        // splice for ever.
        let mut acyclic = std::collections::HashSet::new();
        for d in decls {
            let mut path = vec![d.name.clone()];
            if let Some((cycle, at)) = predicate_cycle(decls, &mut path, &mut acyclic) {
                if cycle[0] == d.name {
                    self.err(at, format!("predicate `{}` uses itself: {}", d.name, cycle.join(" → ")),
                        "a predicate may use other predicates, but not itself");
                }
                self.sql.predicates.get_mut(&(module, d.name.clone())).expect("collected").ok = false;
            }
        }
    }

    /// The database a module's predicates belong to: its `database NAME`,
    /// or the project's only database. With several and none named, the
    /// first predicate is refused, as a block would be.
    fn predicate_database(&mut self, module: usize, first: Option<Span>) -> Option<String> {
        let databases = fastc_data::project::get();
        if let Some(name) = self.sql.defaults.get(&module) {
            return Some(name.clone());
        }
        let span = first?;
        if self.sql.packages.contains(&module) {
            self.err(span, "a package's predicate needs its module's database named",
                "write `database NAME` in the module: a package never takes the application's database");
            return None;
        }
        match databases.list.as_slice() {
            [only] => Some(only.name.clone()),
            _ => {
                self.err(span, "this module's predicates have no database, and the project has several",
                    format!("write `database NAME` at the top of the module, one of {}", crate::sql_block::quoted(&databases.names())));
                None
            }
        }
    }

    fn no_predicate_help(&self, name: &str) -> String {
        if self.fn_index.contains_key(name) {
            format!("`{name}` is a function; `@{{…}}` splices a predicate, declared with `predicate {name}(…) {{ … }}`")
        } else {
            "declare it in this module: `predicate name(x: int) { column = $x }`".into()
        }
    }

    /// `@{name(args)}` in a block or a predicate: the arguments evaluated
    /// once, in order, and the predicate's text added in parentheses.
    pub(crate) fn splice(&mut self, cx: &mut FnCx, part: &SqlPart, b: &mut Built, value_ty: &Ty) {
        let SqlPart::Splice { name, name_span, args, span } = part else { unreachable!("splice() takes `@{{…}}`") };
        let (name_span, span) = (*name_span, *span);
        let Some(pred) = self.sql.predicates.get(&(self.current_module, name.to_string())).cloned() else {
            for a in args {
                self.expr(cx, a, None);
            }
            let help = self.no_predicate_help(name);
            self.err(name_span, format!("there is no predicate `{name}` in this module"), help);
            b.failed = true;
            return;
        };
        if !pred.ok {
            b.failed = true;
            return;
        }
        if let (Some(block), Some(own)) = (&b.database, &pred.database) {
            if block != own {
                self.err(span, format!("predicate `{name}` belongs to database `{own}`, but this block runs on `{block}`"),
                    format!("splice it into a block on `{own}`, or declare a predicate in a module whose database is `{block}`"));
                b.failed = true;
                return;
            }
        }
        if args.len() != pred.params.len() {
            for a in args {
                self.expr(cx, a, None);
            }
            let n = pred.params.len();
            self.err(name_span, format!("predicate `{name}` takes {n} argument{}, but {} {} given",
                if n == 1 { "" } else { "s" }, args.len(), if args.len() == 1 { "is" } else { "are" }), "pass one argument for each of its parameters, in order");
            b.failed = true;
            return;
        }
        let mut locals = Vec::new();
        for (a, (pname, pty, _)) in args.iter().zip(&pred.params) {
            let mark = self.diags.len();
            let v = self.expr(cx, a, Some(pty));
            self.expect_ty(&v.ty, pty, a.span, || format!("argument `{pname}` of predicate `{name}`"));
            if v.ty.has_error() || self.diags.len() > mark {
                b.failed = true;
                continue;
            }
            let local = self.declare(cx, pname, a.span, pty.clone(), LocalKind::Var, false);
            cx.locals[local].used = true;
            cx.scopes.last_mut().expect("a scope").retain(|&id| id != local);
            b.binds.push((local, v));
            locals.push(local);
        }
        if b.failed {
            return;
        }
        // The body sees its parameters and nothing else of this function.
        let saved = std::mem::replace(&mut cx.scopes, vec![locals]);
        let mark = self.diags.len();
        b.text.push('(');
        let mut seen = HashMap::new();
        self.sql.splicing.push(name.to_string());
        self.sql_parts(cx, &pred.body, b, value_ty, Some(&mut seen));
        self.sql.splicing.pop();
        // On its own line: a `--` comment ending the body stays in it.
        b.text.push_str("\n)");
        cx.scopes = saved;
        self.drop_repeated_diagnostics(mark);
        b.spliced.push((name.to_string(), pred.line));
    }

    /// The text and values of a block's or a predicate's parts, in order.
    /// Inside a predicate, `seen` gives each path its one parameter.
    pub(crate) fn sql_parts(&mut self, cx: &mut FnCx, parts: &[SqlPart], b: &mut Built, value_ty: &Ty, mut seen: Option<&mut HashMap<String, usize>>) {
        let engine = fastc_data::project::get().engine_of(b.database.as_deref());
        for p in parts {
            match p {
                SqlPart::Text(t, _) => b.text.push_str(t),
                part @ SqlPart::Splice { .. } => self.splice(cx, part, b, value_ty),
                SqlPart::Value(e) => {
                    let key = path_root(e).map(|_| crate::sql_block::shown(e));
                    if let (Some(seen), Some(key)) = (seen.as_deref(), &key) {
                        if let Some(&n) = seen.get(key) {
                            b.text.push_str(&engine.parameter(n as u32));
                            continue;
                        }
                    }
                    if let Some(n) = self.sql_value(cx, e, b, value_ty) {
                        b.text.push_str(&engine.parameter(n as u32));
                        if let (Some(seen), Some(key)) = (seen.as_deref_mut(), key) {
                            seen.insert(key, n);
                        }
                    }
                }
            }
        }
    }

    /// Drops diagnostics added since `mark` that repeat one already made:
    /// a predicate's body is checked at every splice, and reported once.
    fn drop_repeated_diagnostics(&mut self, mark: usize) {
        let mut i = mark;
        while i < self.diags.len() {
            let d = &self.diags[i];
            if self.diags[..mark].iter().any(|e| e.span == d.span && e.message == d.message) {
                self.diags.remove(i);
                self.diagnostic_files.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

/// The name a `$a.b.c` value starts from, when it is such a path.
fn path_root(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Field { base, .. } => path_root(base),
        _ => None,
    }
}

/// The first cycle reachable from the last predicate of `path`, and the
/// span of the splice that closes it. `acyclic` remembers predicates
/// from which no cycle is reachable, so each is explored once.
fn predicate_cycle(decls: &[PredicateDecl], path: &mut Vec<String>, acyclic: &mut std::collections::HashSet<String>) -> Option<(Vec<String>, Span)> {
    let current = path.last().expect("a predicate").clone();
    if acyclic.contains(&current) {
        return None;
    }
    let d = decls.iter().find(|d| d.name == current)?;
    for part in &d.body {
        let SqlPart::Splice { name, name_span, .. } = part else { continue };
        if let Some(i) = path.iter().position(|n| n == name) {
            let mut cycle = path[i..].to_vec();
            cycle.push(name.clone());
            return Some((cycle, *name_span));
        }
        path.push(name.clone());
        let found = predicate_cycle(decls, path, acyclic);
        path.pop();
        if found.is_some() {
            return found;
        }
    }
    acyclic.insert(current);
    None
}

/// The predicates `fastc symbols` lists, by module and line.
pub(crate) fn predicate_facts(predicates: &std::collections::HashMap<(usize, String), Predicate>) -> Vec<HPredicate> {
    let mut facts: Vec<HPredicate> = predicates.iter().map(|((module, name), p)| HPredicate {
        name: name.clone(),
        module: *module,
        line: p.line,
        params: p.params.iter().map(|(n, ty, _)| (n.clone(), ty.clone())).collect(),
        database: p.database.clone(),
    }).collect();
    facts.sort_by(|a, b| (a.module, a.line, &a.name).cmp(&(b.module, b.line, &b.name)));
    facts
}
