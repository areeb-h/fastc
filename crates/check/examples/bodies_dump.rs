//! Self-hosting reference dump for the checker's function bodies (ADR
//! 0097, SH4b), in the form `compiler/bodies_dump.fc` prints for the port
//! written in Fastc. `scripts/self-host-bodies.sh` compares the two. Not
//! a public command.
//!
//! For each file named: `== PATH`, then `skip REASON` for a file outside
//! SH4 so far (the rule `decls_dump.rs` follows), or each function's
//! locals and typed body and the diagnostics. A function using a
//! construct a later sub-slice ports prints `fn NAME skip REASONS`
//! instead: the reasons of its outermost such constructs, sorted, decided
//! from the tree alone by the rule `bodies_dump.fc` also follows.

#[path = "shared/file_skip.rs"]
mod file_skip;

use std::collections::{BTreeSet, HashSet};

use fastc_syntax::ast::{self, ArmBody, Else, Expr, ExprKind, FnBody, Handler, PatKind, Program, Stmt, StmtKind, StrPart, TypeBody, TypeExpr};
use fastc_syntax::parser::parse_module;
use fastc_syntax::SourceFile;

/// The names a body's constructs are judged by.
struct Names {
    fns: HashSet<String>,
    ctors: HashSet<String>,
    /// Sum types' own names, which build nothing.
    sums: HashSet<String>,
    /// Constructors of types with type parameters (SH4c).
    generic: HashSet<String>,
    /// Functions whose calls SH4c's first step checks: declared once,
    /// without type parameters, an inferred `fails` or function types.
    plain: HashSet<String>,
    /// Fields that may hold a function, which `r.name(…)` calls (SH4c's
    /// later steps): a field of function type, or of a type parameter.
    fn_fields: HashSet<String>,
}

/// Methods SH4c leaves to later steps: `copy` (regions), `to_str`
/// (which fails), `through` (guards) and std.bytes' reads and writes.
const LATER_METHODS: [&str; 9] = ["copy", "to_str", "through", "read_be", "read_le", "push_be", "push_le", "write_be", "write_le"];

/// The array methods taking a function (lambda.rs's `EACH_METHODS`),
/// whose arguments may be lambdas, `it` or a function's name (SH4c's
/// third step).
const EACH_METHODS: [&str; 7] = ["all", "any", "filter", "find", "map", "reduce", "sort_by"];

impl Names {
    /// Whether a call of method `name` is checked so far: any receiver's
    /// method of that name, and a function of the program called by it
    /// (UFCS), are ported.
    fn method_ok(&self, name: &str) -> bool {
        !LATER_METHODS.contains(&name) && !self.fn_fields.contains(name) && (!self.fns.contains(name) || self.plain.contains(name))
    }
}

/// Why function `f` is outside SH4b so far, as sorted reasons; empty
/// when it is checked.
fn reasons(f: &ast::FnDecl, names: &Names) -> String {
    let mut why = BTreeSet::new();
    if !f.generics.is_empty() {
        why.insert("generic");
    }
    if inferred(f) {
        why.insert("fails");
    }
    if f.params.iter().map(|p| &p.ty).chain(f.ret.as_ref()).any(mentions_fn) {
        why.insert("fn-type");
    }
    let mut bound: HashSet<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
    match &f.body {
        FnBody::Block(b) => {
            for s in &b.stmts {
                binders(s, &mut bound);
            }
            let w = Walk { names, bound: &bound };
            for s in &b.stmts {
                w.stmt(s, &mut why);
            }
        }
        FnBody::Expr(e) => Walk { names, bound: &bound }.expr(e, &mut why),
        FnBody::Builtin(_) => {
            why.insert("builtin");
        }
    }
    why.into_iter().collect::<Vec<_>>().join(",")
}

/// `-> T fails`: its errors are inferred in rounds over every body,
/// skipped ones included (SH4d's later steps). A declared list is fixed.
fn inferred(f: &ast::FnDecl) -> bool {
    f.fails.as_ref().is_some_and(|x| x.errs.is_empty())
}

fn mentions_fn(t: &TypeExpr) -> bool {
    match t {
        TypeExpr::Fn(..) => true,
        TypeExpr::Name(..) => false,
        TypeExpr::Applied(_, ts, _) | TypeExpr::Tuple(ts, _) | TypeExpr::Union(ts, _) => ts.iter().any(mentions_fn),
        TypeExpr::Array(t, _) | TypeExpr::Opt(t, _) => mentions_fn(t),
        TypeExpr::Map(k, v, _) => mentions_fn(k) || mentions_fn(v),
    }
}

/// Every name a statement binds, at any depth: a call to one of them
/// may call a local, which SH4b leaves to SH4c.
fn binders<'a>(s: &'a Stmt, out: &mut HashSet<&'a str>) {
    let block = |b: &'a ast::Block, out: &mut HashSet<&'a str>| b.stmts.iter().for_each(|s| binders(s, out));
    match &s.kind {
        StmtKind::Set { name, .. } | StmtKind::Let { name, .. } => {
            out.insert(name);
        }
        StmtKind::If { then, els, .. } => {
            block(then, out);
            match els.as_deref() {
                Some(Else::Block(b)) => block(b, out),
                Some(Else::If(s)) => binders(s, out),
                None => {}
            }
        }
        StmtKind::While { body, .. } => block(body, out),
        StmtKind::IfLet { name, then, els, .. } => {
            out.insert(name);
            block(then, out);
            if let Some(b) = els {
                block(b, out);
            }
        }
        StmtKind::For { pat, body, .. } => {
            pattern_binders(pat, out);
            block(body, out);
        }
        StmtKind::Destructure { pat, .. } => pattern_binders(pat, out),
        StmtKind::TupleAssign { target, .. } => target_binders(target, out),
        _ => {}
    }
}

/// The names on the left of a tuple assignment (ADR 0102).
fn target_binders<'a>(e: &'a Expr, out: &mut HashSet<&'a str>) {
    match &e.kind {
        ExprKind::Name(n) => {
            out.insert(n);
        }
        ExprKind::Tuple(items) => items.iter().for_each(|i| target_binders(i, out)),
        _ => {}
    }
}

/// Every name a pattern binds.
fn pattern_binders<'a>(p: &'a ast::Pat, out: &mut HashSet<&'a str>) {
    match &p.kind {
        PatKind::Bind(n) => {
            out.insert(n);
        }
        PatKind::Or(alts) | PatKind::Tuple(alts) => alts.iter().for_each(|a| pattern_binders(a, out)),
        PatKind::Variant { fields, .. } => {
            for f in fields {
                match &f.pat {
                    None => {
                        out.insert(&f.name);
                    }
                    Some(sub) => pattern_binders(sub, out),
                }
            }
        }
        _ => {}
    }
}

struct Walk<'a> {
    names: &'a Names,
    bound: &'a HashSet<&'a str>,
}

impl Walk<'_> {
    fn block(&self, b: &ast::Block, why: &mut BTreeSet<&'static str>) {
        for s in &b.stmts {
            self.stmt(s, why);
        }
    }

    fn stmt(&self, s: &Stmt, why: &mut BTreeSet<&'static str>) {
        match &s.kind {
            StmtKind::Let { ty: Some(t), .. } if mentions_fn(t) => {
                why.insert("fn-type");
            }
            StmtKind::Set { value, .. } | StmtKind::Let { value, .. } => self.expr(value, why),
            StmtKind::Assign { target, value, .. } => {
                self.expr(target, why);
                self.expr(value, why);
            }
            StmtKind::Expr(e) => self.expr(e, why),
            StmtKind::If { cond, then, els } => {
                self.expr(cond, why);
                self.block(then, why);
                match els.as_deref() {
                    Some(Else::Block(b)) => self.block(b, why),
                    Some(Else::If(s)) => self.stmt(s, why),
                    None => {}
                }
            }
            StmtKind::While { cond, body } => {
                self.expr(cond, why);
                self.block(body, why);
            }
            StmtKind::For { iter, body, .. } => {
                match &iter.kind {
                    ExprKind::Range { start, end, .. } => {
                        self.expr(start, why);
                        self.expr(end, why);
                    }
                    _ => self.expr(iter, why),
                }
                self.block(body, why);
            }
            StmtKind::Return(v) => {
                if let Some(v) = v {
                    self.expr(v, why);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
            StmtKind::Destructure { value, .. } => self.expr(value, why),
            StmtKind::TupleAssign { target, value } => {
                self.expr(target, why);
                self.expr(value, why);
            }
            StmtKind::Fail(e) => self.expr(e, why),
            StmtKind::IfLet { value, then, els, .. } => {
                self.expr(value, why);
                self.block(then, why);
                if let Some(b) = els {
                    self.block(b, why);
                }
            }
            StmtKind::Region { .. } => {
                why.insert("region");
            }
        }
    }

    /// Why a constructor's name is skipped, if it is: a name the
    /// function binds may be a local, a sum type's own name builds
    /// nothing, and a generic type's constructors are SH4c's.
    fn ctor_reason(&self, name: &str) -> Option<&'static str> {
        if self.bound.contains(name) || self.names.sums.contains(name) {
            Some("ctor")
        } else if self.names.generic.contains(name) {
            Some("generic")
        } else {
            None
        }
    }

    /// An argument of a method taking a function: a lambda, whose
    /// parameters its body binds; the name of a function whose calls are
    /// checked; or anything else, which may read `it`.
    fn fn_arg(&self, e: &Expr, why: &mut BTreeSet<&'static str>) {
        let mut bound: HashSet<&str> = self.bound.iter().copied().collect();
        let body = match &e.kind {
            ExprKind::Lambda { params, body } => {
                bound.extend(params.iter().map(|(n, _)| n.as_str()));
                body
            }
            ExprKind::Name(n) if self.names.plain.contains(n) => return,
            _ => {
                bound.insert("it");
                e
            }
        };
        Walk { names: self.names, bound: &bound }.expr(body, why);
    }

    fn expr(&self, e: &Expr, why: &mut BTreeSet<&'static str>) {
        let later = match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Byte(_) | ExprKind::Bool(_) | ExprKind::Error => return,
            ExprKind::Str(parts) => {
                for p in parts {
                    if let StrPart::Hole(h, _) = p {
                        self.expr(h, why);
                    }
                }
                return;
            }
            ExprKind::Name(n) if self.names.fns.contains(n) => "fn-value",
            ExprKind::Name(n) if self.names.ctors.contains(n) => match self.ctor_reason(n) {
                Some(why) => why,
                None => return,
            },
            ExprKind::Name(_) => return,
            // Only `assert … fails` makes one (ADR 0093 T2), inside a
            // `panic` report with holes, which is not walked.
            ExprKind::Shown { .. } => "assert-fails",
            // Only a test's cases make one (`fastc_syntax::testing`).
            ExprKind::CaseRow { .. } => "test-cases",
            ExprKind::Unary(_, x) => return self.expr(x, why),
            ExprKind::Binary(_, a, b) => {
                self.expr(a, why);
                return self.expr(b, why);
            }
            ExprKind::IfElse(c, a, b) => {
                self.expr(c, why);
                self.expr(a, why);
                return self.expr(b, why);
            }
            ExprKind::Call { name, targs, args, .. } => {
                if !targs.is_empty() {
                    "targs"
                } else if name.contains('.') {
                    "qualified"
                } else if self.names.ctors.contains(name) {
                    if let Some(why) = self.ctor_reason(name) {
                        why
                    } else {
                        for a in args {
                            self.expr(&a.value, why);
                        }
                        return;
                    }
                } else if self.bound.contains(name.as_str()) {
                    "call-local"
                } else if name == "panic" && args.iter().any(|a| matches!(&a.value.kind, ExprKind::Str(ps) if ps.iter().any(|p| matches!(p, StrPart::Hole(..))))) {
                    "panic-holes"
                } else if name == "print" || name == "eprint" || name == "panic" {
                    for a in args {
                        self.expr(&a.value, why);
                    }
                    return;
                } else if self.names.fns.contains(name) && !self.names.plain.contains(name) {
                    "call"
                } else {
                    for a in args {
                        self.expr(&a.value, why);
                    }
                    return;
                }
            }
            ExprKind::Array(xs) | ExprKind::Tuple(xs) => {
                for x in xs {
                    self.expr(x, why);
                }
                return;
            }
            ExprKind::Index(a, b) => {
                self.expr(a, why);
                return self.expr(b, why);
            }
            ExprKind::Field { base, .. } => match &base.kind {
                ExprKind::Name(n) if self.names.ctors.contains(n) && !self.bound.contains(n.as_str()) => "qualified",
                _ => return self.expr(base, why),
            },
            ExprKind::None => return,
            ExprKind::Map(entries) => {
                for (k, v) in entries {
                    self.expr(k, why);
                    self.expr(v, why);
                }
                return;
            }
            ExprKind::Lambda { .. } => "lambda",
            // Refused without checking its bounds.
            ExprKind::Range { .. } => return,
            ExprKind::Method { recv, name, targs, args, named, .. } if targs.is_empty() && self.names.method_ok(name) => {
                self.expr(recv, why);
                let each = EACH_METHODS.contains(&name.as_str());
                for a in args.iter().chain(named.iter().map(|(_, _, v)| v)) {
                    if each {
                        self.fn_arg(a, why);
                    } else {
                        self.expr(a, why);
                    }
                }
                return;
            }
            ExprKind::Method { .. } => "method",
            ExprKind::Slice { base, start, end } => {
                self.expr(base, why);
                for x in [start, end].into_iter().flatten() {
                    self.expr(x, why);
                }
                return;
            }
            ExprKind::With { base, fields } => {
                self.expr(base, why);
                for (_, _, v) in fields {
                    self.expr(v, why);
                }
                return;
            }
            ExprKind::Match { scrut, arms } => {
                self.expr(scrut, why);
                for a in arms {
                    // The arm's pattern names and its block's are bound in it.
                    let mut bound: HashSet<&str> = self.bound.iter().copied().collect();
                    pattern_binders(&a.pat, &mut bound);
                    if let ArmBody::Block(b) = &a.body {
                        b.stmts.iter().for_each(|s| binders(s, &mut bound));
                    }
                    let w = Walk { names: self.names, bound: &bound };
                    if let Some(g) = &a.guard {
                        w.expr(g, why);
                    }
                    match &a.body {
                        ArmBody::Expr(e) => w.expr(e, why),
                        ArmBody::Block(b) => w.block(b, why),
                    }
                }
                return;
            }
            ExprKind::Try(inner) => return self.expr(inner, why),
            ExprKind::Catch { value, bind, handler } => {
                self.expr(value, why);
                // The error's name, and the names a handler block binds,
                // are bound in the handler.
                let mut bound: HashSet<&str> = self.bound.iter().copied().collect();
                if let Some((n, _)) = bind {
                    bound.insert(n);
                }
                if let Handler::Block(b) = &**handler {
                    b.stmts.iter().for_each(|s| binders(s, &mut bound));
                }
                let w = Walk { names: self.names, bound: &bound };
                match &**handler {
                    Handler::Value(e) => w.expr(e, why),
                    Handler::Jump(s) => w.stmt(s, why),
                    Handler::Block(b) => w.block(b, why),
                }
                return;
            }
            ExprKind::Sql { .. } => "sql",
            ExprKind::Transaction { .. } => "transaction",
        };
        why.insert(later);
    }
}

fn main() {
    let mut out = String::new();
    for path in std::env::args().skip(1) {
        out.push_str(&format!("== {path}\n"));
        let Ok(src) = std::fs::read_to_string(&path) else {
            out.push_str("skip unreadable\n");
            continue;
        };
        let (prog, decls, diags) = parse_module(&src);
        if let Some(why) = file_skip::skip(&prog, decls.imports.len(), decls.exports.len(), diags.len()) {
            out.push_str(&format!("skip {why}\n"));
            continue;
        }
        let names = names(&prog);
        let skipped: Vec<String> = prog.fns.iter().map(|f| reasons(f, &names)).collect();
        let file = SourceFile::new(path.clone(), src.clone());
        out.push_str(&fastc_check::selfhost::bodies(&prog, &file, &skipped));
    }
    print!("{out}");
}

/// The file's function names and constructor names: its types', their
/// variants', and the prelude's `InvalidUtf8`.
fn names(prog: &Program) -> Names {
    let mut ctors: HashSet<String> = HashSet::from(["InvalidUtf8".to_string()]);
    let mut sums = HashSet::new();
    let mut generic = HashSet::new();
    for t in &prog.types {
        let mut add = |n: &str| {
            ctors.insert(n.to_string());
            if !t.generics.is_empty() {
                generic.insert(n.to_string());
            }
        };
        if let TypeBody::Sum(vs) = &t.body {
            sums.insert(t.name.clone());
            for v in vs {
                add(&v.name);
            }
        }
        add(&t.name);
    }
    let mut fn_fields = HashSet::new();
    for t in &prog.types {
        let fields: Vec<&ast::Param> = match &t.body {
            TypeBody::Record(fs) => fs.iter().collect(),
            TypeBody::Sum(vs) => vs.iter().flat_map(|v| v.fields.iter()).collect(),
            TypeBody::Interface(_) => Vec::new(),
        };
        for f in fields {
            let param = matches!(&f.ty, TypeExpr::Name(n, _) if t.generics.iter().any(|g| &g.name == n));
            if matches!(f.ty, TypeExpr::Fn(..)) || param {
                fn_fields.insert(f.name.clone());
            }
        }
    }
    let declared = |n: &str| prog.fns.iter().filter(|f| f.name == n).count();
    let plain = prog.fns.iter()
        .filter(|f| f.generics.is_empty() && !inferred(f) && declared(&f.name) == 1 && matches!(f.body, FnBody::Block(_) | FnBody::Expr(_)))
        .filter(|f| !f.params.iter().map(|p| &p.ty).chain(f.ret.as_ref()).any(mentions_fn))
        .map(|f| f.name.clone()).collect();
    Names { fns: prog.fns.iter().map(|f| f.name.clone()).collect(), ctors, sums, generic, plain, fn_fields }
}
