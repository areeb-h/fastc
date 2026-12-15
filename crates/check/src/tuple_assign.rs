//! `(a, xs[i]) = (b, a + b)`: a tuple assigned to new names, existing
//! variables and places (ADR 0102).
//!
//! Each part follows the rule of `target = part`. The statement runs in
//! three phases: the places' operands, left to right; the right side,
//! each written-out part into a temporary (or the whole value once); then
//! the assignments, left to right. It lowers to existing statements.

use super::*;
use fastc_syntax::ast::{Pat, PatKind};

/// One target, resolved in phase 1.
enum Target {
    Wild,
    New(String, Span),
    Local(LocalId, Ty),
    Place(Place, Ty),
    Tuple(Vec<Target>, Span),
    /// A target with an error already reported.
    Broken,
}

/// The value each target receives, from phase 2.
enum Part {
    Value(HExpr, Span),
    Tuple(Vec<Part>),
}

/// A left side: the pattern of a `Destructure`, or the tuple of a
/// `TupleAssign`.
pub(crate) enum Left<'a> {
    Pat(&'a Pat),
    Expr(&'a Expr),
}

impl Checker<'_> {
    /// Whether a `Destructure` pattern must take this path: it names an
    /// existing variable. Otherwise it declares only, as before.
    pub(crate) fn assigns_existing(&self, cx: &FnCx, pat: &Pat) -> bool {
        match &pat.kind {
            PatKind::Bind(name) => self.lookup(cx, name).is_some(),
            PatKind::Tuple(items) => items.iter().any(|p| self.assigns_existing(cx, p)),
            _ => false,
        }
    }

    /// The statement, as one `Seq` of existing statements.
    pub(crate) fn tuple_assign(&mut self, cx: &mut FnCx, left: Left, value: &Expr, line: usize) -> Option<HStmtKind> {
        let mut stmts = Vec::new();
        let mut seen = Vec::new();
        let target = self.target(cx, &left, &mut seen, &mut stmts, line);
        let part = self.parts(cx, &target, value, &mut stmts, line);
        let ok = self.assign_parts(cx, target, part, &mut stmts, line);
        ok.then_some(HStmtKind::Seq(stmts))
    }

    /// Phase 1: resolves each target left to right, holding each place's
    /// index and key operands in temporaries.
    fn target(&mut self, cx: &mut FnCx, left: &Left, seen: &mut Vec<String>, stmts: &mut Vec<HStmt>, line: usize) -> Target {
        match left {
            Left::Pat(p) => match &p.kind {
                PatKind::Wild => Target::Wild,
                PatKind::Bind(name) => self.name_target(cx, name, p.span, seen),
                PatKind::Tuple(items) => Target::Tuple(items.iter().map(|i| self.target(cx, &Left::Pat(i), seen, stmts, line)).collect(), p.span),
                _ => unreachable!("the parser makes only names, `_` and tuples"),
            },
            Left::Expr(e) => match &e.kind {
                ExprKind::Name(n) if n == "_" => Target::Wild,
                ExprKind::Name(n) => self.name_target(cx, n, e.span, seen),
                ExprKind::Tuple(items) => Target::Tuple(items.iter().map(|i| self.target(cx, &Left::Expr(i), seen, stmts, line)).collect(), e.span),
                _ => match self.place_target(cx, e) {
                    Some((mut place, ty)) => {
                        for step in &mut place.path {
                            if let Step::Index { index: x, .. } | Step::Key(x) = step {
                                hold(self, cx, x, stmts, line);
                            }
                        }
                        Target::Place(place, ty)
                    }
                    None => Target::Broken,
                },
            },
        }
    }

    fn name_target(&mut self, cx: &mut FnCx, name: &str, span: Span, seen: &mut Vec<String>) -> Target {
        if seen.iter().any(|s| s == name) {
            self.err(span, format!("`{name}` is assigned twice in one statement"), "each name appears once on the left");
            return Target::Broken;
        }
        seen.push(name.to_string());
        if self.lookup(cx, name).is_none() {
            return Target::New(name.to_string(), span);
        }
        match self.set_target(cx, name, span) {
            Some((id, ty)) => Target::Local(id, ty),
            None => Target::Broken,
        }
    }

    /// Phase 2: the right side. A tuple written out with the target's
    /// shape is evaluated part by part, each expecting its target's type;
    /// anything else once, its parts read from it.
    fn parts(&mut self, cx: &mut FnCx, target: &Target, value: &Expr, stmts: &mut Vec<HStmt>, line: usize) -> Option<Part> {
        if let (Target::Tuple(ts, _), ExprKind::Tuple(items)) = (target, &value.kind) {
            if ts.len() == items.len() {
                let parts: Vec<Option<Part>> = ts.iter().zip(items).map(|(t, v)| self.parts(cx, t, v, stmts, line)).collect();
                return parts.into_iter().collect::<Option<Vec<_>>>().map(Part::Tuple);
            }
        }
        let expected = match target {
            Target::Local(_, t) | Target::Place(_, t) => Some(t.clone()),
            _ => None,
        };
        let v = self.expr(cx, value, expected.as_ref());
        let ty = self.bindable(&v, value.span)?;
        if matches!(target, Target::Wild) {
            // Evaluated for its effects, in its turn; nothing holds it.
            stmts.push(HStmt { kind: HStmtKind::Expr(v), line });
            return Some(Part::Value(HExpr { kind: HExprKind::Bool(false), ty: Ty::Bool }, value.span));
        }
        // Numbered from 1 in the statement, so reports can tell them apart.
        let n = stmts.iter().filter(|s| matches!(&s.kind, HStmtKind::Let { local, .. } if cx.locals[*local].name.starts_with("part"))).count();
        let held = self.hidden(cx, &format!("part{}", n + 1), ty.clone());
        stmts.push(HStmt { kind: HStmtKind::Let { local: held, value: v }, line });
        Some(Part::Value(HExpr { kind: HExprKind::Local(held), ty }, value.span))
    }

    /// Phase 3: each target takes its part, left to right. False when an
    /// error was reported.
    fn assign_parts(&mut self, cx: &mut FnCx, target: Target, part: Option<Part>, stmts: &mut Vec<HStmt>, line: usize) -> bool {
        let Some(part) = part else {
            self.declare_target_broken(cx, &target);
            return false;
        };
        match (target, part) {
            (Target::Broken, _) => false,
            (Target::Wild, _) => true,
            (Target::Tuple(ts, _), Part::Tuple(ps)) => {
                let mut ok = true;
                for (t, p) in ts.into_iter().zip(ps) {
                    ok &= self.assign_parts(cx, t, Some(p), stmts, line);
                }
                ok
            }
            (Target::Tuple(ts, span), Part::Value(v, at)) => match v.ty.clone() {
                Ty::Tuple(tys) if tys.len() == ts.len() => {
                    let mut ok = true;
                    for (i, (t, ty)) in ts.into_iter().zip(tys).enumerate() {
                        let p = Part::Value(HExpr { kind: HExprKind::Field(Box::new(v.clone()), i), ty }, at);
                        ok &= self.assign_parts(cx, t, Some(p), stmts, line);
                    }
                    ok
                }
                ty => {
                    if !ty.has_error() {
                        self.err(span, format!("a tuple of {} can't match {}", ts.len(), ty.name()), "");
                    }
                    for t in &ts {
                        self.declare_target_broken(cx, t);
                    }
                    false
                }
            },
            (Target::New(name, span), Part::Value(v, _)) => {
                let id = self.declare(cx, &name, span, v.ty.clone(), LocalKind::Var, false);
                stmts.push(HStmt { kind: HStmtKind::Let { local: id, value: v }, line });
                true
            }
            (Target::Local(id, ty), Part::Value(v, at)) => {
                let name = cx.locals[id].name.clone();
                let v = self.fit(v, &ty, at, || format!("`{name}` holds {}", ty.name()));
                stmts.push(HStmt { kind: HStmtKind::Assign { local: id, value: v }, line });
                true
            }
            (Target::Place(place, ty), Part::Value(v, at)) => {
                let v = self.fit(v, &ty, at, || format!("the target holds {}", ty.name()));
                stmts.push(HStmt { kind: HStmtKind::PlaceSet { place, value: v }, line });
                true
            }
            // `parts` splits a written-out tuple only for a tuple target.
            (_, Part::Tuple(_)) => unreachable!("a split value for a single target"),
        }
    }

    /// New names in a target whose value had an error: declared, so their
    /// uses don't report "not defined" too.
    fn declare_target_broken(&mut self, cx: &mut FnCx, target: &Target) {
        match target {
            Target::New(name, span) => {
                if self.lookup(cx, name).is_none() {
                    let id = self.declare(cx, name, *span, Ty::Error, LocalKind::Var, false);
                    cx.locals[id].used = true;
                }
            }
            Target::Tuple(ts, _) => ts.iter().for_each(|t| self.declare_target_broken(cx, t)),
            _ => {}
        }
    }
}

/// Moves an operand into a temporary, so it is evaluated in phase 1.
fn hold(c: &mut Checker, cx: &mut FnCx, x: &mut HExpr, stmts: &mut Vec<HStmt>, line: usize) {
    // A local is held too: the statement may assign it before the store.
    if matches!(x.kind, HExprKind::Int(_)) {
        return;
    }
    let id = c.hidden(cx, "operand", x.ty.clone());
    let ty = x.ty.clone();
    let value = std::mem::replace(x, HExpr { kind: HExprKind::Local(id), ty });
    stmts.push(HStmt { kind: HStmtKind::Let { local: id, value }, line });
}
