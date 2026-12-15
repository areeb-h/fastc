//! Patterns that can't fail: `(a, b) = value` and `for (k, v) in …`.
//!
//! The value is held in a local the program can't name, and each name in
//! the pattern becomes a `let` reading its part: `a = held.0`, `b = held.1`.

use super::*;
use fastc_syntax::ast::{Pat, PatKind};
use crate::builtins::Known;

/// The locals a pattern declares, each with the tuple path to its part.
type Binds = Vec<(LocalId, Vec<usize>)>;

impl Checker<'_> {
    /// `(a, b) = value`
    pub(crate) fn destructure(&mut self, cx: &mut FnCx, pat: &Pat, value: &Expr, mutable: bool, line: usize) -> Option<HStmtKind> {
        if let Some((name, span)) = twice(pat, &mut Vec::new()) {
            self.err(span, format!("`{name}` is assigned twice in one statement"), "each name appears once on the left");
            self.expr(cx, value, None);
            self.declare_as_error(cx, pat);
            return None;
        }
        let v = self.expr(cx, value, None);
        let Some(ty) = self.bindable(&v, value.span) else {
            self.declare_as_error(cx, pat);
            return None;
        };
        let held = self.hidden(cx, "held", ty.clone());
        let binds = self.unpack(cx, pat, &ty, LocalKind::Var, mutable);
        let mut stmts = vec![HStmt { kind: HStmtKind::Let { local: held, value: v }, line }];
        stmts.extend(lets(local(held, ty), &binds, line));
        Some(HStmtKind::Seq(stmts))
    }

    /// `for pat in iter { body }`
    pub(crate) fn for_stmt(&mut self, cx: &mut FnCx, pat: &Pat, iter: &Expr, body: &ast::Block, line: usize) -> Option<HStmtKind> {
        cx.scopes.push(Vec::new());
        let result = self.for_kind(cx, pat, iter, body, line);
        self.pop_scope(cx);
        result
    }

    fn for_kind(&mut self, cx: &mut FnCx, pat: &Pat, iter: &Expr, body: &ast::Block, line: usize) -> Option<HStmtKind> {
        if let ExprKind::Range { start, end, inclusive } = &iter.kind {
            let s = self.expr(cx, start, Some(&Ty::Int));
            let e = self.expr(cx, end, Some(&Ty::Int));
            self.expect_ty(&s.ty, &Ty::Int, start.span, || "ranges are made of ints".into());
            self.expect_ty(&e.ty, &Ty::Int, end.span, || "ranges are made of ints".into());
            let var = self.loop_var(cx, pat, &Ty::Int);
            let b = self.loop_body(cx, body);
            return Some(HStmtKind::ForRange { var, start: s, end: e, inclusive: *inclusive, body: b });
        }
        // `for (i, x) in xs.enumerate()` walks xs by index, building no pairs.
        if let (ExprKind::Method { recv, name, args, .. }, PatKind::Tuple(parts)) = (&iter.kind, &pat.kind) {
            if name == "enumerate" && args.is_empty() && parts.len() == 2 {
                let a = self.expr(cx, recv, None);
                if matches!(a.ty, Ty::Block(_)) && !matches!(a.kind, HExprKind::Local(_)) {
                    self.err(recv.span, "`.enumerate()` walks a block held in a binding", "bind it first: `b = …`, then `for (i, x) in b.enumerate()`");
                    self.declare_as_error(cx, pat);
                    return None;
                }
                if let Ty::Array(elem) | Ty::Block(elem) = a.ty.clone() {
                    return Some(self.for_enumerate(cx, a, &elem, &parts[0], &parts[1], body, line));
                }
                if a.ty.has_error() {
                    self.declare_as_error(cx, pat);
                    return None;
                }
            }
        }
        // `for x in db.rows[T](sql { … })? { … }` (ADR 0083 section 10).
        if rows_call(iter) {
            return self.rows_loop(cx, pat, iter, body, line);
        }
        let a = self.expr(cx, iter, None);
        self.for_checked(cx, pat, iter, a, body, line)
    }

    /// A `for` over `a`, the iterable `iter` already checked.
    fn for_checked(&mut self, cx: &mut FnCx, pat: &Pat, iter: &Expr, mut a: HExpr, body: &ast::Block, line: usize) -> Option<HStmtKind> {
        // Direct entry iteration has the same insertion-ordered snapshot
        // semantics as pairs(), including when the source map is mutated.
        if let Ty::Map(k, v) = &a.ty {
            if matches!(&pat.kind, PatKind::Tuple(parts) if parts.len() == 2) {
                let ty = Ty::Array(Box::new(Ty::Tuple(vec![(**k).clone(), (**v).clone()])));
                a = HExpr { kind: HExprKind::Builtin(Builtin::Map(MapOp::Pairs), vec![a]), ty };
            }
        }
        let elem = match &a.ty {
            Ty::Array(t) | Ty::Block(t) => (**t).clone(),
            Ty::Error => {
                self.declare_as_error(cx, pat);
                return None;
            }
            Ty::Map(..) => {
                self.err(iter.span, "a `for` loop says what it walks in a map", "write `for k in m.keys()`, `for v in m.values()` or `for (k, v) in m.pairs()`");
                self.declare_as_error(cx, pat);
                return None;
            }
            other => {
                let help = if *other == Ty::Int { "use a range: `for i in 0..n`" } else { "" };
                self.err(iter.span, format!("can't loop over {}", other.name()), help);
                self.declare_as_error(cx, pat);
                return None;
            }
        };
        let (var, prelude) = match &pat.kind {
            PatKind::Bind(_) | PatKind::Wild => (self.loop_var(cx, pat, &elem), Vec::new()),
            _ => {
                let held = self.hidden(cx, "item", elem.clone());
                let binds = self.unpack(cx, pat, &elem, LocalKind::LoopVar, false);
                (Some(held), lets(local(held, elem), &binds, line))
            }
        };
        let mut b = self.loop_body(cx, body);
        b.stmts.splice(0..0, prelude);
        Some(HStmtKind::ForArray { var, arr: a, body: b })
    }

    /// A `for` over std.sqlite's `rows`: each step reads the next row, and
    /// the statement and its cursor are held in a scope of their own, so
    /// they are released on every way out of the loop (ADR 0083
    /// section 10). The loop is
    /// `{ held = rows…?; while true { row = rows_next(held)?; if let x = row { body } else { break } } }`.
    fn rows_loop(&mut self, cx: &mut FnCx, pat: &Pat, iter: &Expr, body: &ast::Block, line: usize) -> Option<HStmtKind> {
        self.rows_for = true;
        let r = self.expr(cx, iter, None);
        self.rows_for = false;
        let HExprKind::Try(call) = &r.kind else { return self.for_checked(cx, pat, iter, r, body, line) };
        let row = match (call.kind.clone(), self.known(Known::SqlRows)) {
            (HExprKind::Call(id, _), Some(template)) => id.checked_sub(self.sigs.len())
                .and_then(|k| self.instances.keys.get(k))
                .and_then(|(target, args)| match target {
                    generic::Target::Fn(f) if *f == template => args.first().cloned(),
                    _ => None,
                }),
            _ => None,
        };
        // A function of the program's own named `rows`, or a `rows`
        // call without `?`, already refused as an unhandled failure.
        let Some(row) = row else { return self.for_checked(cx, pat, iter, r, body, line) };
        let var = match &pat.kind {
            PatKind::Bind(_) | PatKind::Wild => self.loop_var(cx, pat, &row),
            _ => {
                self.err(pat.span, "a `rows` loop binds each row to one name", "read its fields from that name: `for b in … { print(b.title) }`");
                self.declare_as_error(cx, pat);
                return None;
            }
        };
        let next = self.known(Known::RowsNext)?;
        let step_fn = self.instances.id(self.sigs.len(), generic::Target::Fn(next), vec![row.clone()]);
        let errs = self.sigs[next].errs.clone().unwrap_or_default();
        let rows_ty = r.ty.clone();
        let held = self.hidden(cx, "rows", rows_ty.clone());
        let item_ty = Ty::Opt(Box::new(row.clone()));
        let step = HExpr { kind: HExprKind::Call(step_fn, vec![local(held, rows_ty)]), ty: Ty::Fail(Box::new(item_ty.clone()), errs) };
        let step = HExpr { kind: HExprKind::Try(Box::new(step)), ty: item_ty.clone() };
        let item = self.hidden(cx, "row", item_ty.clone());
        let b = self.loop_body(cx, body);
        let end_line = b.end_line;
        let bound = var.unwrap_or_else(|| self.hidden(cx, "unread", row));
        let stop = HBlock { stmts: vec![HStmt { kind: HStmtKind::Break, line }], end_line };
        let each = HStmtKind::IfLet { local: bound, value: local(item, item_ty), then: b, els: Some(stop) };
        let truth = || HExpr { kind: HExprKind::Bool(true), ty: Ty::Bool };
        let walk = HStmtKind::While { cond: truth(), body: HBlock {
            stmts: vec![HStmt { kind: HStmtKind::Let { local: item, value: step }, line }, HStmt { kind: each, line }], end_line } };
        let scope = HBlock { stmts: vec![HStmt { kind: HStmtKind::Let { local: held, value: r }, line }, HStmt { kind: walk, line }], end_line };
        Some(HStmtKind::If { cond: truth(), then: scope, els: None })
    }

    #[allow(clippy::too_many_arguments)]
    fn for_enumerate(&mut self, cx: &mut FnCx, arr: HExpr, elem: &Ty, index: &Pat, item: &Pat, body: &ast::Block, line: usize) -> HStmtKind {
        let arr_ty = arr.ty.clone();
        // A block is walked through its own binding: binding it again
        // would move it.
        let (items, held) = match arr.kind {
            HExprKind::Local(b) if matches!(arr_ty, Ty::Block(_)) => (b, None),
            _ => (self.hidden(cx, "items", arr_ty.clone()), Some(arr)),
        };
        let i = match self.loop_var(cx, index, &Ty::Int) {
            Some(i) => i,
            None => self.hidden(cx, "i", Ty::Int),
        };
        let binds = self.unpack(cx, item, elem, LocalKind::LoopVar, false);
        let at = HExpr { kind: HExprKind::Index { arr: Box::new(local(items, arr_ty.clone())), index: Box::new(local(i, Ty::Int)), from_end: false }, ty: elem.clone() };
        let mut b = self.loop_body(cx, body);
        b.stmts.splice(0..0, lets(at, &binds, line));
        let counted = if matches!(arr_ty, Ty::Block(_)) { Builtin::BlockCount } else { Builtin::ArrCount };
        let count = HExpr { kind: HExprKind::Builtin(counted, vec![local(items, arr_ty)]), ty: Ty::Int };
        let walk = HStmtKind::ForRange { var: Some(i), start: HExpr { kind: HExprKind::Int(0), ty: Ty::Int }, end: count, inclusive: false, body: b };
        let mut stmts: Vec<HStmt> = held.map(|value| HStmt { kind: HStmtKind::Let { local: items, value }, line }).into_iter().collect();
        stmts.push(HStmt { kind: walk, line });
        HStmtKind::Seq(stmts)
    }

    fn loop_body(&mut self, cx: &mut FnCx, body: &ast::Block) -> HBlock {
        cx.loops += 1;
        let b = self.block(cx, body);
        cx.loops -= 1;
        b
    }

    /// The variable of a loop over values of type `ty`: one name, or `_`.
    fn loop_var(&mut self, cx: &mut FnCx, pat: &Pat, ty: &Ty) -> Option<LocalId> {
        match &pat.kind {
            PatKind::Wild => None,
            PatKind::Bind(name) => Some(self.declare(cx, name, pat.span, ty.clone(), LocalKind::LoopVar, false)),
            _ => {
                if !ty.has_error() {
                    self.err(pat.span, format!("this loop gives one {} at a time", ty.name()), "name it with one name");
                }
                self.declare_as_error(cx, pat);
                None
            }
        }
    }

    /// Declares the names in `pat`, matched against a `ty` that it must
    /// always match.
    fn unpack(&mut self, cx: &mut FnCx, pat: &Pat, ty: &Ty, kind: LocalKind, mutable: bool) -> Binds {
        let mut out = Vec::new();
        self.unpack_into(cx, pat, ty, kind, mutable, &mut Vec::new(), &mut out);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn unpack_into(&mut self, cx: &mut FnCx, pat: &Pat, ty: &Ty, kind: LocalKind, mutable: bool, path: &mut Vec<usize>, out: &mut Binds) {
        match (&pat.kind, ty) {
            (PatKind::Wild, _) => {}
            (PatKind::Bind(name), _) => {
                if self.lookup(cx, name).is_some() {
                    let help = if mutable { format!("`mut (…) = …` declares new names; drop `mut` to change `{name}`") } else { "use a new name; fastc doesn't shadow bindings".to_string() };
                    self.err(pat.span, format!("`{name}` is already declared"), help);
                    return;
                }
                let id = self.declare(cx, name, pat.span, ty.clone(), kind, mutable);
                out.push((id, path.clone()));
            }
            (_, Ty::Error) => self.declare_as_error(cx, pat),
            (PatKind::Tuple(items), Ty::Tuple(ts)) if items.len() == ts.len() => {
                for (i, (sub, t)) in items.iter().zip(ts).enumerate() {
                    path.push(i);
                    self.unpack_into(cx, sub, t, kind, mutable, path, out);
                    path.pop();
                }
            }
            (PatKind::Tuple(items), _) => {
                self.err(pat.span, format!("a tuple of {} can't match {}", items.len(), ty.name()), "");
                self.declare_as_error(cx, pat);
            }
            _ => {
                self.err(pat.span, "this pattern might not match", "only names, `_` and tuples of them can be unpacked here; use `match` to test a value");
                self.declare_as_error(cx, pat);
            }
        }
    }

    /// A local the program can't name: it isn't in any scope.
    pub(crate) fn hidden(&mut self, cx: &mut FnCx, name: &str, ty: Ty) -> LocalId {
        let id = cx.locals.len();
        cx.locals.push(LocalInfo { name: name.to_string(), ty, kind: LocalKind::Var, mutable: false, used: true, span: Span::new(0, 0), field: None });
        id
    }
}

/// The first name a pattern binds twice.
fn twice(pat: &Pat, seen: &mut Vec<String>) -> Option<(String, Span)> {
    match &pat.kind {
        PatKind::Bind(name) if seen.contains(name) => Some((name.clone(), pat.span)),
        PatKind::Bind(name) => {
            seen.push(name.clone());
            None
        }
        PatKind::Tuple(items) => items.iter().find_map(|p| twice(p, seen)),
        _ => None,
    }
}

fn local(id: LocalId, ty: Ty) -> HExpr {
    HExpr { kind: HExprKind::Local(id), ty }
}

/// `name = base.i.j` for each bound name.
fn lets(base: HExpr, binds: &Binds, line: usize) -> Vec<HStmt> {
    binds
        .iter()
        .map(|(id, path)| {
            let value = path.iter().fold(base.clone(), |e, &i| {
                let Ty::Tuple(ts) = &e.ty else { unreachable!("unpack only follows tuples") };
                let ty = ts[i].clone();
                HExpr { kind: HExprKind::Field(Box::new(e), i), ty }
            });
            HStmt { kind: HStmtKind::Let { local: *id, value }, line }
        })
        .collect()
}

/// `rows(…)`, `x.rows(…)` or either with `?`: what a `for` reads as
/// std.sqlite's `rows` when the call resolves to it.
fn rows_call(iter: &Expr) -> bool {
    let call = match &iter.kind {
        ExprKind::Try(x) => &**x,
        _ => iter,
    };
    matches!(&call.kind, ExprKind::Call { name, .. } | ExprKind::Method { name, .. } if name == "rows")
}
