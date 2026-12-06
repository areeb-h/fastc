//! Name resolution and type checking: AST -> typed HIR.
//!
//! Rules enforced here (design.md §2–§4):
//!   - `x = v` declares, or assigns to a `mut` binding; assigning to an
//!     immutable binding is an error (no accidental shadowing)
//!   - unused bindings are errors (`_name` opts out)
//!   - conditions must be bool (no truthiness); no implicit int/float mixing
//!   - top-level functions resolve in any order
//!
//! Diagnostics name the fix; suggestions are within one edit or from a table
//! of other languages' spellings, never a guess.

pub mod hir;

use std::collections::HashMap;

use fastc_syntax::ast::{self, BinOp, Expr, ExprKind, FnBody, Stmt, StmtKind, StrPart, TypeExpr, UnOp};
use fastc_syntax::diag::near_match;
use fastc_syntax::{Diagnostic, SourceFile, Span};
use hir::*;

pub fn check(prog: &ast::Program, file: &SourceFile) -> Result<HProgram, Vec<Diagnostic>> {
    let mut c = Checker { file, sigs: Vec::new(), fn_index: HashMap::new(), diags: Vec::new() };
    c.collect(prog);
    let mut fns = Vec::new();
    for (i, f) in prog.fns.iter().enumerate() {
        if c.fn_index.get(&f.name) == Some(&i) {
            fns.push(c.function(f, i));
        } else {
            // duplicate: already reported; keep indices aligned
            fns.push(HFn { name: f.name.clone(), params: vec![], ret: Ty::Unit, locals: vec![], body: HBlock::default(), line: 0 });
        }
    }
    let main = match c.fn_index.get("main") {
        Some(&i) => {
            let sig = &c.sigs[i];
            if !sig.params.is_empty() {
                c.err(prog.fns[i].name_span, "`main` can't take parameters yet", "command-line arguments as `main` parameters come in milestone 2");
            } else if sig.ret != Ty::Unit {
                c.err(prog.fns[i].name_span, "`main` must not return a value", "remove `-> …` from `fn main()`");
            }
            i
        }
        None => {
            c.err(Span::new(0, 0), "this program has no `fn main()`", "add `fn main() { … }`: it's where the program starts");
            0
        }
    };
    if c.diags.is_empty() {
        Ok(HProgram { fns, main })
    } else {
        c.diags.sort_by_key(|d| d.span.start);
        Err(c.diags)
    }
}

struct Sig {
    params: Vec<(String, Ty)>,
    ret: Ty,
}

struct Checker<'a> {
    file: &'a SourceFile,
    sigs: Vec<Sig>,
    fn_index: HashMap<String, usize>,
    diags: Vec<Diagnostic>,
}

struct LocalInfo {
    name: String,
    ty: Ty,
    kind: LocalKind,
    mutable: bool,
    used: bool,
    span: Span,
}

struct FnCx {
    locals: Vec<LocalInfo>,
    scopes: Vec<Vec<LocalId>>,
    ret: Ty,
    loops: usize,
}

const BUILTIN_TYPES: [&str; 4] = ["int", "float", "bool", "str"];

impl<'a> Checker<'a> {
    fn err(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        self.diags.push(Diagnostic::new(span, msg).help(help));
    }

    fn line(&self, span: Span) -> usize {
        self.file.line_of(span.start)
    }

    // ------------------------------------------------------------ declarations

    fn collect(&mut self, prog: &ast::Program) {
        for (i, f) in prog.fns.iter().enumerate() {
            let params = f.params.iter().map(|p| (p.name.clone(), self.resolve_type(&p.ty))).collect();
            let ret = f.ret.as_ref().map(|t| self.resolve_type(t)).unwrap_or(Ty::Unit);
            self.sigs.push(Sig { params, ret });
            if self.fn_index.contains_key(&f.name) {
                self.err(f.name_span, format!("`{}` is declared twice", f.name), "rename one of them");
            } else {
                self.fn_index.insert(f.name.clone(), i);
            }
            let mut seen = Vec::new();
            for p in &f.params {
                if seen.contains(&p.name) {
                    self.err(p.span, format!("parameter `{}` appears twice", p.name), "");
                }
                seen.push(p.name.clone());
            }
        }
    }

    fn resolve_type(&mut self, t: &TypeExpr) -> Ty {
        match t {
            TypeExpr::Array(inner, _) => Ty::Array(Box::new(self.resolve_type(inner))),
            TypeExpr::Name(name, span) => match name.as_str() {
                "int" => Ty::Int,
                "float" => Ty::Float,
                "bool" => Ty::Bool,
                "str" => Ty::Str,
                other => {
                    let help = match other {
                        "string" | "String" => "the string type is `str`".to_string(),
                        "number" => "fastc has `int` and `float`".to_string(),
                        "integer" | "i64" | "i32" | "isize" | "usize" | "long" | "u64" | "u32" => "use `int` (exact-width integers come with C interop)".to_string(),
                        "double" | "f64" | "f32" => "use `float`".to_string(),
                        "boolean" | "Bool" => "use `bool`".to_string(),
                        "void" | "None" | "unit" | "Unit" | "()" => "leave out `-> …` for a function that returns nothing".to_string(),
                        "Array" | "Vec" | "list" | "List" => "arrays are written `[T]`, like `[int]`".to_string(),
                        _ => near_match(other, BUILTIN_TYPES).map(|m| format!("did you mean `{m}`?")).unwrap_or_default(),
                    };
                    self.err(*span, format!("unknown type `{other}`"), help);
                    Ty::Error
                }
            },
        }
    }

    // ------------------------------------------------------------ functions

    fn function(&mut self, f: &ast::FnDecl, index: usize) -> HFn {
        let ret = self.sigs[index].ret.clone();
        let mut cx = FnCx { locals: Vec::new(), scopes: vec![Vec::new()], ret: ret.clone(), loops: 0 };
        let mut params = Vec::new();
        for (p, (_, ty)) in f.params.iter().zip(self.sigs[index].params.clone()) {
            let id = self.declare(&mut cx, &p.name, p.span, ty, LocalKind::Param, false);
            params.push(id);
        }
        let body = match &f.body {
            FnBody::Expr(e) => {
                let v = self.expr(&mut cx, e, Some(&ret));
                self.expect_ty(&v.ty, &ret, e.span, || format!("`{}` should return {}", f.name, ret.name()));
                HBlock { stmts: vec![], tail: Some(v), end_line: self.line(e.span) }
            }
            FnBody::Block(b) => {
                let n = b.stmts.len();
                let mut stmts = Vec::new();
                let mut tail = None;
                for (i, s) in b.stmts.iter().enumerate() {
                    if i + 1 == n && ret != Ty::Unit {
                        if let StmtKind::Expr(e) = &s.kind {
                            let v = self.expr(&mut cx, e, Some(&ret));
                            self.expect_ty(&v.ty, &ret, e.span, || format!("`{}` should return {}", f.name, ret.name()));
                            tail = Some(v);
                            continue;
                        }
                    }
                    if let Some(st) = self.stmt(&mut cx, s) {
                        stmts.push(st);
                    }
                }
                if ret != Ty::Unit && tail.is_none() && !ret.has_error() && !block_returns(&b.stmts) {
                    let end = Span::new(b.span.end as usize - 1, b.span.end as usize);
                    self.err(
                        end,
                        format!("`{}` must end with a value of type {}", f.name, ret.name()),
                        format!("make the last line an expression of type {}, or `return` one", ret.name()),
                    );
                }
                HBlock { stmts, tail, end_line: self.line(Span::new(b.span.end as usize - 1, b.span.end as usize)) }
            }
        };
        self.pop_scope(&mut cx);
        let locals = cx.locals.into_iter().map(|l| Local { name: l.name, ty: l.ty, kind: l.kind, mutable: l.mutable }).collect();
        HFn { name: f.name.clone(), params, ret, locals, body, line: self.line(f.span) }
    }

    fn declare(&mut self, cx: &mut FnCx, name: &str, span: Span, ty: Ty, kind: LocalKind, mutable: bool) -> LocalId {
        let id = cx.locals.len();
        cx.locals.push(LocalInfo { name: name.to_string(), ty, kind, mutable, used: false, span });
        cx.scopes.last_mut().unwrap().push(id);
        id
    }

    fn lookup(&self, cx: &FnCx, name: &str) -> Option<LocalId> {
        cx.scopes.iter().rev().flat_map(|s| s.iter().rev()).copied().find(|&id| cx.locals[id].name == name)
    }

    fn pop_scope(&mut self, cx: &mut FnCx) {
        let scope = cx.scopes.pop().unwrap_or_default();
        for id in scope {
            let l = &cx.locals[id];
            if !l.used && !l.name.starts_with('_') && l.kind != LocalKind::Param {
                let (span, name) = (l.span, l.name.clone());
                self.err(span, format!("`{name}` is never used"), format!("remove it, or rename it to `_{name}` to keep it"));
            }
        }
    }

    fn block(&mut self, cx: &mut FnCx, b: &ast::Block) -> HBlock {
        cx.scopes.push(Vec::new());
        let stmts = b.stmts.iter().filter_map(|s| self.stmt(cx, s)).collect();
        self.pop_scope(cx);
        HBlock { stmts, tail: None, end_line: self.line(Span::new(b.span.end as usize - 1, b.span.end as usize)) }
    }

    // ------------------------------------------------------------ statements

    fn stmt(&mut self, cx: &mut FnCx, s: &Stmt) -> Option<HStmt> {
        let line = self.line(s.span);
        let kind = match &s.kind {
            StmtKind::Set { name, name_span, value } => {
                if name == "_" {
                    let v = self.expr(cx, value, None);
                    HStmtKind::Expr(v)
                } else if let Some(id) = self.lookup(cx, name) {
                    let l = &cx.locals[id];
                    let ty = l.ty.clone();
                    if !l.mutable {
                        let help = match l.kind {
                            LocalKind::Param => format!("parameters can't be changed; copy it first: `mut {name}2 = {name}`"),
                            LocalKind::LoopVar => "loop variables can't be changed; use a new name".to_string(),
                            LocalKind::Var => format!("to change it, declare it with `mut {name} = …`; for a new value, use a new name"),
                        };
                        self.err(*name_span, format!("`{name}` is immutable"), help);
                        return None;
                    }
                    let v = self.expr(cx, value, Some(&ty));
                    self.expect_ty(&v.ty, &ty, value.span, || format!("`{name}` holds {}", ty.name()));
                    HStmtKind::Assign { local: id, value: v }
                } else {
                    let v = self.expr(cx, value, None);
                    let ty = self.bindable(&v, value.span)?;
                    let id = self.declare(cx, name, *name_span, ty, LocalKind::Var, false);
                    HStmtKind::Let { local: id, value: v }
                }
            }
            StmtKind::Let { name, name_span, mutable, ty, value } => {
                let declared = ty.as_ref().map(|t| self.resolve_type(t));
                if self.lookup(cx, name).is_some() {
                    self.err(*name_span, format!("`{name}` is already declared"), "use a new name; fastc doesn't shadow bindings");
                    return None;
                }
                let v = self.expr(cx, value, declared.as_ref());
                let ty = match declared {
                    Some(t) => {
                        self.expect_ty(&v.ty, &t, value.span, || format!("`{name}` is declared as {}", t.name()));
                        t
                    }
                    None => self.bindable(&v, value.span)?,
                };
                let id = self.declare(cx, name, *name_span, ty, LocalKind::Var, *mutable);
                HStmtKind::Let { local: id, value: v }
            }
            StmtKind::Assign { target, op, value } => return self.assign(cx, target, *op, value, line),
            StmtKind::Expr(e) => HStmtKind::Expr(self.expr(cx, e, None)),
            StmtKind::If { cond, then, els } => {
                let c = self.cond(cx, cond);
                let t = self.block(cx, then);
                let e = els.as_ref().map(|e| match e.as_ref() {
                    ast::Else::Block(b) => self.block(cx, b),
                    ast::Else::If(s) => {
                        let st = self.stmt(cx, s);
                        HBlock { stmts: st.into_iter().collect(), tail: None, end_line: line }
                    }
                });
                HStmtKind::If { cond: c, then: t, els: e }
            }
            StmtKind::While { cond, body } => {
                let c = self.cond(cx, cond);
                cx.loops += 1;
                let b = self.block(cx, body);
                cx.loops -= 1;
                HStmtKind::While { cond: c, body: b }
            }
            StmtKind::For { var, var_span, iter, body } => {
                cx.scopes.push(Vec::new());
                let result = match &iter.kind {
                    ExprKind::Range { start, end, inclusive } => {
                        let s = self.expr(cx, start, Some(&Ty::Int));
                        let e = self.expr(cx, end, Some(&Ty::Int));
                        self.expect_ty(&s.ty, &Ty::Int, start.span, || "ranges are made of ints".into());
                        self.expect_ty(&e.ty, &Ty::Int, end.span, || "ranges are made of ints".into());
                        let v = (var != "_").then(|| self.declare(cx, var, *var_span, Ty::Int, LocalKind::LoopVar, false));
                        cx.loops += 1;
                        let b = self.block(cx, body);
                        cx.loops -= 1;
                        Some(HStmtKind::ForRange { var: v, start: s, end: e, inclusive: *inclusive, body: b })
                    }
                    _ => {
                        let a = self.expr(cx, iter, None);
                        let elem = match &a.ty {
                            Ty::Array(t) => Some((**t).clone()),
                            Ty::Error => None,
                            other => {
                                let help = if *other == Ty::Int { "use a range: `for i in 0..n`" } else { "" };
                                self.err(iter.span, format!("can't loop over {}", other.name()), help);
                                None
                            }
                        };
                        elem.map(|elem| {
                            let v = (var != "_").then(|| self.declare(cx, var, *var_span, elem, LocalKind::LoopVar, false));
                            cx.loops += 1;
                            let b = self.block(cx, body);
                            cx.loops -= 1;
                            HStmtKind::ForArray { var: v, arr: a, body: b }
                        })
                    }
                };
                self.pop_scope(cx);
                result?
            }
            StmtKind::Return(value) => {
                let ret = cx.ret.clone();
                match value {
                    Some(e) => {
                        let v = self.expr(cx, e, Some(&ret));
                        if ret == Ty::Unit {
                            self.err(e.span, "this function doesn't return a value", "remove the value, or add `-> type` to the function");
                        } else {
                            self.expect_ty(&v.ty, &ret, e.span, || format!("the function returns {}", ret.name()));
                        }
                        HStmtKind::Return(Some(v))
                    }
                    None => {
                        if ret != Ty::Unit && !ret.has_error() {
                            self.err(s.span, format!("`return` needs a value of type {}", ret.name()), "");
                        }
                        HStmtKind::Return(None)
                    }
                }
            }
            StmtKind::Break | StmtKind::Continue => {
                if cx.loops == 0 {
                    let w = if matches!(s.kind, StmtKind::Break) { "break" } else { "continue" };
                    self.err(s.span, format!("`{w}` outside of a loop"), "");
                    return None;
                }
                if matches!(s.kind, StmtKind::Break) {
                    HStmtKind::Break
                } else {
                    HStmtKind::Continue
                }
            }
        };
        Some(HStmt { kind, line })
    }

    /// The type a new binding gets from its value, or an error.
    fn bindable(&mut self, v: &HExpr, span: Span) -> Option<Ty> {
        match &v.ty {
            Ty::Unit => {
                self.err(span, "this returns nothing, so it can't be bound to a name", "call it on its own line");
                None
            }
            t if t.has_error() => None,
            t => Some(t.clone()),
        }
    }

    fn assign(&mut self, cx: &mut FnCx, target: &Expr, op: Option<BinOp>, value: &Expr, line: usize) -> Option<HStmt> {
        let (name, name_span, index) = match &target.kind {
            ExprKind::Name(n) => (n.clone(), target.span, None),
            ExprKind::Index(base, idx) => match &base.kind {
                ExprKind::Name(n) => (n.clone(), base.span, Some(idx)),
                _ => {
                    self.err(target.span, "only `xs[i] = …` on a variable can be assigned for now", "nested updates come in milestone 2");
                    return None;
                }
            },
            _ => unreachable!("parser only builds Assign for names and indexes"),
        };
        let Some(id) = self.lookup(cx, &name) else {
            let help = if index.is_none() { format!("declare it first: `mut {name} = …`") } else { String::new() };
            self.err(name_span, format!("`{name}` is not defined"), help);
            return None;
        };
        if !cx.locals[id].mutable {
            self.err(name_span, format!("`{name}` is immutable"), format!("declare it with `mut {name} = …` to change it"));
            return None;
        }
        let local_ty = cx.locals[id].ty.clone();
        let (slot_ty, idx) = match index {
            None => (local_ty.clone(), None),
            Some(idx) => {
                cx.locals[id].used = true;
                let elem = match &local_ty {
                    Ty::Array(t) => (**t).clone(),
                    Ty::Error => return None,
                    other => {
                        self.err(target.span, format!("{} can't be indexed", other.name()), "");
                        return None;
                    }
                };
                let (i, from_end) = self.index_expr(cx, idx);
                (elem, Some((i, from_end)))
            }
        };
        let v = self.expr(cx, value, Some(&slot_ty));
        let kind = match op {
            None => {
                self.expect_ty(&v.ty, &slot_ty, value.span, || format!("`{name}` holds {}", slot_ty.name()));
                match idx {
                    None => HStmtKind::Assign { local: id, value: v },
                    Some((index, from_end)) => HStmtKind::IndexSet { local: id, index, from_end, value: v },
                }
            }
            Some(op) => {
                let arith = self.arith_op(op, &slot_ty, &v.ty, target.span, value.span)?;
                if (arith == Arith::IntDivFloat) && slot_ty == Ty::Int {
                    self.err(target.span, "`/=` on an int would make a float", "use `//=`-style integer division: `x = x // n`");
                    return None;
                }
                match idx {
                    None => HStmtKind::Compound { local: id, op: arith, value: v },
                    Some((index, from_end)) => HStmtKind::IndexCompound { local: id, index, from_end, op: arith, value: v },
                }
            }
        };
        Some(HStmt { kind, line })
    }

    fn cond(&mut self, cx: &mut FnCx, e: &Expr) -> HExpr {
        let v = self.expr(cx, e, Some(&Ty::Bool));
        if v.ty != Ty::Bool && !v.ty.has_error() {
            let help = match &v.ty {
                Ty::Int | Ty::Float => "compare explicitly, like `x != 0`",
                Ty::Str => "compare explicitly, like `s.count() > 0`",
                Ty::Array(_) => "compare explicitly, like `xs.count() > 0`",
                _ => "",
            };
            self.err(e.span, format!("a condition must be a bool, found {}", v.ty.name()), help);
        }
        v
    }

    // ------------------------------------------------------------ expressions

    fn expect_ty(&mut self, found: &Ty, expected: &Ty, span: Span, ctx: impl FnOnce() -> String) {
        if found == expected || found.has_error() || expected.has_error() {
            return;
        }
        let help = conversion_help(found, expected);
        self.err(span, format!("expected {}, found {} ({})", expected.name(), found.name(), ctx()), help);
    }

    fn expr(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>) -> HExpr {
        let (kind, ty) = match &e.kind {
            ExprKind::Int(v) => (HExprKind::Int(*v), Ty::Int),
            ExprKind::Float(v) => (HExprKind::Float(*v), Ty::Float),
            ExprKind::Bool(b) => (HExprKind::Bool(*b), Ty::Bool),
            ExprKind::Error => (HExprKind::Int(0), Ty::Error),
            ExprKind::Str(parts) => {
                if let [StrPart::Lit(s)] = parts.as_slice() {
                    (HExprKind::Str(s.clone()), Ty::Str)
                } else {
                    let mut pieces = Vec::new();
                    for p in parts {
                        match p {
                            StrPart::Lit(s) => pieces.push(HPiece::Lit(s.clone())),
                            StrPart::Hole(h, spec) => {
                                let v = self.expr(cx, h, None);
                                self.printable(&v, h.span);
                                if let (Some(sp), false) = (spec, v.ty == Ty::Float || v.ty.has_error()) {
                                    if sp.prec.is_some() {
                                        self.err(h.span, format!("a precision like `:.2` applies to floats, not {}", v.ty.name()), "");
                                    }
                                }
                                pieces.push(HPiece::Hole(v, *spec));
                            }
                        }
                    }
                    (HExprKind::Interp(pieces), Ty::Str)
                }
            }
            ExprKind::Name(name) => match self.lookup(cx, name) {
                Some(id) => {
                    cx.locals[id].used = true;
                    (HExprKind::Local(id), cx.locals[id].ty.clone())
                }
                None => {
                    let help = self.unknown_name_help(cx, name);
                    self.err(e.span, format!("`{name}` is not defined"), help);
                    (HExprKind::Int(0), Ty::Error)
                }
            },
            ExprKind::Array(items) => {
                let want_elem = match expected {
                    Some(Ty::Array(t)) => Some((**t).clone()),
                    _ => None,
                };
                if items.is_empty() {
                    match want_elem {
                        Some(t) => (HExprKind::Array(vec![]), Ty::Array(Box::new(t))),
                        None => {
                            self.err(e.span, "can't tell the element type of `[]`", "annotate it, like `mut xs: [int] = []`");
                            (HExprKind::Array(vec![]), Ty::Error)
                        }
                    }
                } else {
                    let first = self.expr(cx, &items[0], want_elem.as_ref());
                    let elem = want_elem.unwrap_or_else(|| first.ty.clone());
                    if elem == Ty::Unit {
                        self.err(items[0].span, "this returns nothing, so it can't be an array element", "");
                    }
                    let mut out = vec![first];
                    for it in &items[1..] {
                        let v = self.expr(cx, it, Some(&elem));
                        self.expect_ty(&v.ty, &elem, it.span, || "all elements of an array have one type".into());
                        out.push(v);
                    }
                    self.expect_ty(&out[0].ty, &elem, items[0].span, || "array element".into());
                    (HExprKind::Array(out), Ty::Array(Box::new(elem)))
                }
            }
            ExprKind::Unary(op, inner) => {
                let v = self.expr(cx, inner, None);
                match (op, &v.ty) {
                    (_, Ty::Error) => (HExprKind::Int(0), Ty::Error),
                    (UnOp::Neg, Ty::Int) => (HExprKind::IntNeg(Box::new(v)), Ty::Int),
                    (UnOp::Neg, Ty::Float) => (HExprKind::FloatNeg(Box::new(v)), Ty::Float),
                    (UnOp::Not, Ty::Bool) => (HExprKind::Not(Box::new(v)), Ty::Bool),
                    (UnOp::Neg, t) => {
                        self.err(e.span, format!("can't negate {}", t.name()), "");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    (UnOp::Not, t) => {
                        self.err(e.span, format!("`not` needs a bool, found {}", t.name()), "compare explicitly, like `x == 0`");
                        (HExprKind::Int(0), Ty::Error)
                    }
                }
            }
            ExprKind::Binary(op, l, r) => self.binary(cx, *op, l, r, e.span),
            ExprKind::Range { .. } => {
                self.err(e.span, "a range can only be used in a `for` loop for now", "write `for i in a..b { … }`");
                (HExprKind::Int(0), Ty::Error)
            }
            ExprKind::Call { name, name_span, args } => self.call(cx, name, *name_span, args, e.span),
            ExprKind::Method { recv, name, name_span, args } => self.method(cx, recv, name, *name_span, args, e.span),
            ExprKind::Index(base, idx) => {
                let a = self.expr(cx, base, None);
                let (i, from_end) = self.index_expr(cx, idx);
                match &a.ty {
                    Ty::Array(t) => {
                        let t = (**t).clone();
                        (HExprKind::Index { arr: Box::new(a), index: Box::new(i), from_end }, t)
                    }
                    Ty::Error => (HExprKind::Int(0), Ty::Error),
                    Ty::Str => {
                        self.err(e.span, "strings can't be indexed by position", "character access comes in milestone 2");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    other => {
                        self.err(e.span, format!("{} can't be indexed", other.name()), "");
                        (HExprKind::Int(0), Ty::Error)
                    }
                }
            }
            ExprKind::IfElse(c, a, b) => {
                let cv = self.cond(cx, c);
                let av = self.expr(cx, a, expected);
                let bv = self.expr(cx, b, Some(expected.unwrap_or(&av.ty)));
                let ty = av.ty.clone();
                self.expect_ty(&bv.ty, &ty, b.span, || "both branches of `if … then … else` have one type".into());
                if ty == Ty::Unit {
                    // allowed as a statement: `if c then print(a) else print(b)`
                }
                (HExprKind::IfElse(Box::new(cv), Box::new(av), Box::new(bv)), ty)
            }
        };
        HExpr { kind, ty }
    }

    fn index_expr(&mut self, cx: &mut FnCx, idx: &Expr) -> (HExpr, bool) {
        // Negative indices count from the end, but only as literals:
        // a variable index never pays for a sign check.
        if let ExprKind::Unary(UnOp::Neg, inner) = &idx.kind {
            if let ExprKind::Int(n) = inner.kind {
                return (HExpr { kind: HExprKind::Int(-n), ty: Ty::Int }, true);
            }
        }
        let i = self.expr(cx, idx, Some(&Ty::Int));
        self.expect_ty(&i.ty, &Ty::Int, idx.span, || "indexes are ints".into());
        (i, false)
    }

    fn printable(&mut self, v: &HExpr, span: Span) {
        if v.ty == Ty::Unit {
            self.err(span, "this returns nothing, so there is nothing to show", "");
        }
    }

    fn unknown_name_help(&self, cx: &FnCx, name: &str) -> String {
        let table = match name {
            "null" | "nil" | "None" | "undefined" | "NULL" => Some("fastc has no null; optional values (`T?`) come in milestone 2"),
            "True" | "TRUE" => Some("booleans are `true` and `false`"),
            "False" | "FALSE" => Some("booleans are `true` and `false`"),
            "self" | "this" => Some("fastc has no `self`; pass the value as a parameter"),
            _ => None,
        };
        if let Some(h) = table {
            return h.to_string();
        }
        let names: Vec<&str> = cx.scopes.iter().flatten().map(|&id| cx.locals[id].name.as_str()).collect();
        near_match(name, names).map(|m| format!("did you mean `{m}`?")).unwrap_or_default()
    }

    fn arith_op(&mut self, op: BinOp, l: &Ty, r: &Ty, lspan: Span, rspan: Span) -> Option<Arith> {
        use Arith::*;
        if l.has_error() || r.has_error() {
            return None;
        }
        let span = lspan.to(rspan);
        let sym = op.text();
        let res = match (op, l, r) {
            (BinOp::Add, Ty::Int, Ty::Int) => IntAdd,
            (BinOp::Sub, Ty::Int, Ty::Int) => IntSub,
            (BinOp::Mul, Ty::Int, Ty::Int) => IntMul,
            (BinOp::Div, Ty::Int, Ty::Int) => IntDivFloat,
            (BinOp::IntDiv, Ty::Int, Ty::Int) => IntDiv,
            (BinOp::Mod, Ty::Int, Ty::Int) => IntMod,
            (BinOp::Add, Ty::Float, Ty::Float) => FloatAdd,
            (BinOp::Sub, Ty::Float, Ty::Float) => FloatSub,
            (BinOp::Mul, Ty::Float, Ty::Float) => FloatMul,
            (BinOp::Div, Ty::Float, Ty::Float) => FloatDiv,
            (BinOp::IntDiv | BinOp::Mod, Ty::Float, Ty::Float) => {
                self.err(span, format!("`{sym}` works on ints"), "for floats use `/`");
                return None;
            }
            (_, Ty::Int, Ty::Float) | (_, Ty::Float, Ty::Int) => {
                let help = if *l == Ty::Int { "convert the int: `x.to_float()`" } else { "convert the int on the right: `n.to_float()`" };
                self.err(span, format!("can't mix int and float in `{sym}`"), help);
                return None;
            }
            (BinOp::Add, Ty::Str, _) | (BinOp::Add, _, Ty::Str) => {
                self.err(span, "strings don't support `+`", "use interpolation: \"{a}{b}\"");
                return None;
            }
            (BinOp::Add, Ty::Array(_), _) => {
                self.err(span, "arrays don't support `+`", "add elements with `xs.push(x)`");
                return None;
            }
            _ => {
                self.err(span, format!("`{sym}` doesn't work on {} and {}", l.name(), r.name()), "");
                return None;
            }
        };
        Some(res)
    }

    fn binary(&mut self, cx: &mut FnCx, op: BinOp, l: &Expr, r: &Expr, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        match op {
            BinOp::And | BinOp::Or => {
                let a = self.expr(cx, l, Some(&Ty::Bool));
                let b = self.expr(cx, r, Some(&Ty::Bool));
                for (v, s) in [(&a, l.span), (&b, r.span)] {
                    if v.ty != Ty::Bool && !v.ty.has_error() {
                        self.err(s, format!("`{}` needs bools on both sides, found {}", op.text(), v.ty.name()), "compare explicitly, like `x != 0`");
                    }
                }
                let k = if op == BinOp::And { HExprKind::And(Box::new(a), Box::new(b)) } else { HExprKind::Or(Box::new(a), Box::new(b)) };
                (k, Ty::Bool)
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let a = self.expr(cx, l, None);
                let b = self.expr(cx, r, Some(&a.ty));
                if a.ty.has_error() || b.ty.has_error() {
                    return err;
                }
                if a.ty != b.ty {
                    let help = conversion_help(&b.ty, &a.ty);
                    self.err(span, format!("can't compare {} with {}", a.ty.name(), b.ty.name()), help);
                    return err;
                }
                let ordering = !matches!(op, BinOp::Eq | BinOp::Ne);
                match &a.ty {
                    Ty::Unit => {
                        self.err(span, "can't compare nothing", "");
                        return err;
                    }
                    Ty::Bool | Ty::Array(_) if ordering => {
                        self.err(span, format!("{} values have no order", a.ty.name()), "only ints, floats and strs can be compared with `<`");
                        return err;
                    }
                    _ => {}
                }
                let cmp = match op {
                    BinOp::Eq => Cmp::Eq,
                    BinOp::Ne => Cmp::Ne,
                    BinOp::Lt => Cmp::Lt,
                    BinOp::Le => Cmp::Le,
                    BinOp::Gt => Cmp::Gt,
                    _ => Cmp::Ge,
                };
                (HExprKind::Cmp(cmp, Box::new(a), Box::new(b)), Ty::Bool)
            }
            _ => {
                let a = self.expr(cx, l, None);
                let b = self.expr(cx, r, Some(&a.ty));
                match self.arith_op(op, &a.ty, &b.ty, l.span, r.span) {
                    Some(arith) => {
                        let ty = if matches!(arith, Arith::IntAdd | Arith::IntSub | Arith::IntMul | Arith::IntDiv | Arith::IntMod) { Ty::Int } else { Ty::Float };
                        (HExprKind::Arith(arith, Box::new(a), Box::new(b)), ty)
                    }
                    None => err,
                }
            }
        }
    }

    fn call(&mut self, cx: &mut FnCx, name: &str, name_span: Span, args: &[Expr], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if let Some(&idx) = self.fn_index.get(name) {
            let params: Vec<Ty> = self.sigs[idx].params.iter().map(|(_, t)| t.clone()).collect();
            let ret = self.sigs[idx].ret.clone();
            if args.len() != params.len() {
                let s = if params.len() == 1 { "" } else { "s" };
                self.err(span, format!("`{name}` takes {} argument{s}, but {} {} given", params.len(), args.len(), if args.len() == 1 { "was" } else { "were" }), "");
                for a in args {
                    self.expr(cx, a, None);
                }
                return err;
            }
            let mut hargs = Vec::new();
            for (i, (a, p)) in args.iter().zip(&params).enumerate() {
                let v = self.expr(cx, a, Some(p));
                self.expect_ty(&v.ty, p, a.span, || format!("argument {} of `{name}`", i + 1));
                hargs.push(v);
            }
            return (HExprKind::Call(idx, hargs), ret);
        }
        if name == "print" {
            let mut hargs = Vec::new();
            for a in args {
                let v = self.expr(cx, a, None);
                self.printable(&v, a.span);
                hargs.push(v);
            }
            return (HExprKind::Builtin(Builtin::Print, hargs), Ty::Unit);
        }
        for a in args {
            self.expr(cx, a, None);
        }
        let help = match name {
            "println" | "printf" | "puts" | "echo" | "log" | "console" | "printLn" => "use `print(…)`".to_string(),
            "len" | "length" | "size" | "count" => "it's a method: `xs.count()`".to_string(),
            "sum" | "abs" | "sqrt" | "push" | "pop" => format!("`{name}` is a method: `x.{name}()`"),
            "int" | "Int" | "parseInt" => "convert with `x.to_int()`".to_string(),
            "float" | "Float" | "parseFloat" => "convert with `x.to_float()`".to_string(),
            "str" | "string" | "String" | "toString" | "to_string" => "use interpolation: \"{x}\"".to_string(),
            _ => {
                let mut cands: Vec<&str> = self.fn_index.keys().map(|s| s.as_str()).collect();
                cands.push("print");
                near_match(name, cands).map(|m| format!("did you mean `{m}`?")).unwrap_or_default()
            }
        };
        self.err(name_span, format!("`{name}` is not a known function"), help);
        err
    }

    fn method(&mut self, cx: &mut FnCx, recv: &Expr, name: &str, name_span: Span, args: &[Expr], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let r = self.expr(cx, recv, None);
        if r.ty.has_error() {
            for a in args {
                self.expr(cx, a, None);
            }
            return err;
        }
        let rty = r.ty.clone();
        let builtin = |b: Builtin, ty: Ty| Some((b, ty));
        let simple = match (&rty, name) {
            (Ty::Array(_), "count") => builtin(Builtin::ArrCount, Ty::Int),
            (Ty::Str, "count") => builtin(Builtin::StrCount, Ty::Int),
            (Ty::Array(t), "sum") if **t == Ty::Int => builtin(Builtin::SumInt, Ty::Int),
            (Ty::Array(t), "sum") if **t == Ty::Float => builtin(Builtin::SumFloat, Ty::Float),
            (Ty::Int, "to_float") => builtin(Builtin::IntToFloat, Ty::Float),
            (Ty::Float, "to_int") => builtin(Builtin::FloatToInt, Ty::Int),
            (Ty::Int, "abs") => builtin(Builtin::IntAbs, Ty::Int),
            (Ty::Float, "abs") => builtin(Builtin::FloatAbs, Ty::Float),
            (Ty::Float, "sqrt") => builtin(Builtin::Sqrt, Ty::Float),
            _ => None,
        };
        if let Some((b, ty)) = simple {
            if !args.is_empty() {
                self.err(span, format!("`.{name}()` takes no arguments"), "");
                return err;
            }
            return (HExprKind::Builtin(b, vec![r]), ty);
        }
        if let (Ty::Array(elem), "push" | "pop") = (&rty, name) {
            let elem = (**elem).clone();
            let local = match (&recv.kind, &r.kind) {
                (ExprKind::Name(_), HExprKind::Local(id)) => *id,
                _ => {
                    self.err(recv.span, format!("`.{name}()` changes its array, so it needs a variable"), format!("bind it first: `mut xs = …` then `xs.{name}(…)`"));
                    return err;
                }
            };
            if !cx.locals[local].mutable {
                let n = cx.locals[local].name.clone();
                self.err(recv.span, format!("`{n}` is immutable, so `.{name}()` can't change it"), format!("declare it with `mut {n} = …`"));
                return err;
            }
            if name == "push" {
                if args.len() != 1 {
                    self.err(span, "`.push()` takes one value", "");
                    return err;
                }
                let v = self.expr(cx, &args[0], Some(&elem));
                self.expect_ty(&v.ty, &elem, args[0].span, || "the array's element type".into());
                return (HExprKind::Push(local, Box::new(v)), Ty::Unit);
            }
            if !args.is_empty() {
                self.err(span, "`.pop()` takes no arguments", "");
                return err;
            }
            return (HExprKind::Pop(local), elem);
        }
        // UFCS: `x.f(a)` calls a free function `f(x, a)` whose first parameter is x's type.
        if let Some(&idx) = self.fn_index.get(name) {
            let params: Vec<Ty> = self.sigs[idx].params.iter().map(|(_, t)| t.clone()).collect();
            if params.first() == Some(&rty) {
                if args.len() + 1 != params.len() {
                    self.err(span, format!("`{name}` takes {} argument(s) after the receiver, but {} were given", params.len() - 1, args.len()), "");
                    return err;
                }
                let mut hargs = vec![r];
                for (i, (a, p)) in args.iter().zip(&params[1..]).enumerate() {
                    let v = self.expr(cx, a, Some(p));
                    self.expect_ty(&v.ty, p, a.span, || format!("argument {} of `{name}`", i + 2));
                    hargs.push(v);
                }
                let ret = self.sigs[idx].ret.clone();
                return (HExprKind::Call(idx, hargs), ret);
            }
        }
        for a in args {
            self.expr(cx, a, None);
        }
        let methods = methods_of(&rty);
        let help = match name {
            "len" | "length" | "size" => "use `.count()`".to_string(),
            "append" | "push_back" | "add" => "use `.push(x)`".to_string(),
            "to_string" | "toString" | "to_str" | "str" => "use interpolation: \"{x}\"".to_string(),
            "to_i" | "int" => "use `.to_int()`".to_string(),
            "to_f" | "float" => "use `.to_float()`".to_string(),
            "sqrt" if rty == Ty::Int => "convert first: `x.to_float().sqrt()`".to_string(),
            "push" | "pop" => "these work on `mut` arrays".to_string(),
            _ => near_match(name, methods.iter().copied()).map(|m| format!("did you mean `.{m}()`?")).unwrap_or_else(|| {
                if methods.is_empty() {
                    String::new()
                } else {
                    format!("{} has: {}", rty.name(), methods.iter().map(|m| format!(".{m}()")).collect::<Vec<_>>().join(", "))
                }
            }),
        };
        self.err(name_span, format!("{} has no method `{name}`", rty.name()), help);
        err
    }
}

fn methods_of(t: &Ty) -> Vec<&'static str> {
    match t {
        Ty::Array(e) if **e == Ty::Int || **e == Ty::Float => vec!["count", "push", "pop", "sum"],
        Ty::Array(_) => vec!["count", "push", "pop"],
        Ty::Str => vec!["count"],
        Ty::Int => vec!["abs", "to_float"],
        Ty::Float => vec!["abs", "sqrt", "to_int"],
        _ => vec![],
    }
}

fn conversion_help(found: &Ty, expected: &Ty) -> String {
    match (found, expected) {
        (Ty::Int, Ty::Float) => "convert with `.to_float()`".into(),
        (Ty::Float, Ty::Int) => "convert with `.to_int()` (it truncates)".into(),
        (_, Ty::Str) if *found != Ty::Unit => "use interpolation: \"{x}\"".into(),
        _ => String::new(),
    }
}

/// Does every path through these statements end in `return`?
fn block_returns(stmts: &[Stmt]) -> bool {
    match stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_)) => true,
        Some(StmtKind::If { then, els: Some(els), .. }) => {
            block_returns(&then.stmts)
                && match els.as_ref() {
                    ast::Else::Block(b) => block_returns(&b.stmts),
                    ast::Else::If(s) => block_returns(std::slice::from_ref(s)),
                }
        }
        _ => false,
    }
}
