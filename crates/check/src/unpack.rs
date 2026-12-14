//! Patterns that can't fail: `(a, b) = value` and `for (k, v) in …`.
//!
//! The value is held in a local the program can't name, and each name in
//! the pattern becomes a `let` reading its part: `a = held.0`, `b = held.1`.

use super::*;
use fastc_syntax::ast::{Pat, PatKind};

/// The locals a pattern declares, each with the tuple path to its part.
type Binds = Vec<(LocalId, Vec<usize>)>;

impl Checker<'_> {
    /// `(a, b) = value`
    pub(crate) fn destructure(&mut self, cx: &mut FnCx, pat: &Pat, value: &Expr, line: usize) -> Option<HStmtKind> {
        let v = self.expr(cx, value, None);
        let Some(ty) = self.bindable(&v, value.span) else {
            self.declare_as_error(cx, pat);
            return None;
        };
        let held = self.hidden(cx, "held", ty.clone());
        let binds = self.unpack(cx, pat, &ty, LocalKind::Var);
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
        let mut a = self.expr(cx, iter, None);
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
                let binds = self.unpack(cx, pat, &elem, LocalKind::LoopVar);
                (Some(held), lets(local(held, elem), &binds, line))
            }
        };
        let mut b = self.loop_body(cx, body);
        b.stmts.splice(0..0, prelude);
        Some(HStmtKind::ForArray { var, arr: a, body: b })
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
        let binds = self.unpack(cx, item, elem, LocalKind::LoopVar);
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
    fn unpack(&mut self, cx: &mut FnCx, pat: &Pat, ty: &Ty, kind: LocalKind) -> Binds {
        let mut out = Vec::new();
        self.unpack_into(cx, pat, ty, kind, &mut Vec::new(), &mut out);
        out
    }

    fn unpack_into(&mut self, cx: &mut FnCx, pat: &Pat, ty: &Ty, kind: LocalKind, path: &mut Vec<usize>, out: &mut Binds) {
        match (&pat.kind, ty) {
            (PatKind::Wild, _) => {}
            (PatKind::Bind(name), _) => {
                if self.lookup(cx, name).is_some() {
                    self.err(pat.span, format!("`{name}` is already declared"), "use a new name; fastc doesn't shadow bindings");
                    return;
                }
                let id = self.declare(cx, name, pat.span, ty.clone(), kind, false);
                out.push((id, path.clone()));
            }
            (_, Ty::Error) => self.declare_as_error(cx, pat),
            (PatKind::Tuple(items), Ty::Tuple(ts)) if items.len() == ts.len() => {
                for (i, (sub, t)) in items.iter().zip(ts).enumerate() {
                    path.push(i);
                    self.unpack_into(cx, sub, t, kind, path, out);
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
