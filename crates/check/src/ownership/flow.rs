//! Where each value goes: into another local, into a sink that outlives
//! the function (a return, an error, a capture, a callee that keeps it,
//! C), or nowhere. Flow-insensitive and conservative: a builtin whose
//! result needs dropping may hold any of its arguments, and a call whose
//! target isn't known keeps, changes and invalidates everything it's
//! given (ADR 0067 section 3).
use super::{Escape, ParamSummary};
use crate::hir::*;
use crate::visit::by_ref::{walk_expr, Node as Walked};
use std::collections::BTreeSet;

/// Where a value goes. `Local` is a flow node: a local, or past the
/// function's locals a junction that passes a value on to several places.
/// An edge never leads to `None`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Dest {
    None,
    Local(usize),
    Sink(usize),
}

pub(super) struct Sink {
    pub how: Escape,
    pub line: usize,
    /// Whether reaching it means the value outlives the function.
    pub escapes: bool,
    pub mutates: bool,
}

pub(super) struct Flow<'a> {
    prog: &'a HProgram,
    summaries: &'a super::Summaries,
    line: usize,
    pub edges: Vec<(usize, Dest)>,
    pub sinks: Vec<Sink>,
    /// Per flow node: the first line that changes it.
    pub mutated: Vec<Option<usize>>,
    pub unknown_calls: bool,
    /// A callee that may invalidate what it's given.
    pub invalidating_call: bool,
    /// The line of the first call that may invalidate.
    pub invalidated_at: Option<usize>,
}

impl<'a> Flow<'a> {
    pub fn new(prog: &'a HProgram, f: &HFn, summaries: &'a super::Summaries) -> Self {
        Self {
            prog, summaries, line: f.line, edges: Vec::new(), sinks: Vec::new(),
            mutated: vec![None; f.locals.len()], unknown_calls: false, invalidating_call: false, invalidated_at: None,
        }
    }

    pub fn nodes(&self) -> usize {
        self.mutated.len()
    }

    /// A junction: what flows into it flows on to each of `to`.
    fn junction(&mut self, to: &[Dest]) -> Dest {
        let node = self.mutated.len();
        self.mutated.push(None);
        for &d in to {
            self.edge(node, d);
        }
        Dest::Local(node)
    }

    fn sink(&mut self, how: Escape, escapes: bool, mutates: bool) -> Dest {
        self.sinks.push(Sink { how, line: self.line, escapes, mutates });
        Dest::Sink(self.sinks.len() - 1)
    }

    fn unknown(&mut self, how: Escape) -> Dest {
        self.unknown_calls = true;
        self.invalidated_at.get_or_insert(self.line);
        self.sink(how, true, true)
    }

    pub fn block(&mut self, b: &HBlock) {
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &HStmt) {
        let saved = self.line;
        self.line = s.line;
        match &s.kind {
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } | HStmtKind::Compound { local, value, .. } => {
                self.value(value, Dest::Local(*local));
            }
            HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
                self.value(value, Dest::Local(place.local));
                self.place(place);
            }
            HStmtKind::Expr(e) => self.value(e, Dest::None),
            HStmtKind::If { cond, then, els } => {
                self.value(cond, Dest::None);
                self.block(then);
                if let Some(b) = els {
                    self.block(b);
                }
            }
            HStmtKind::While { cond, body } => {
                self.value(cond, Dest::None);
                self.block(body);
            }
            HStmtKind::ForRange { start, end, body, .. } => {
                self.value(start, Dest::None);
                self.value(end, Dest::None);
                self.block(body);
            }
            HStmtKind::ForArray { var, arr, body } => {
                self.value(arr, var.map_or(Dest::None, Dest::Local));
                self.block(body);
            }
            HStmtKind::Return(Some(e)) => {
                let d = self.sink(Escape::Returned, true, false);
                self.value(e, d);
            }
            HStmtKind::Raise(e) => {
                let d = self.sink(Escape::Raised, true, false);
                self.value(e, d);
            }
            HStmtKind::IfLet { local, value, then, els } => {
                self.value(value, Dest::Local(*local));
                self.block(then);
                if let Some(b) = els {
                    self.block(b);
                }
            }
            HStmtKind::Seq(stmts) => {
                for s in stmts {
                    self.stmt(s);
                }
            }
            HStmtKind::Region { body, .. } => self.block(body),
            HStmtKind::Return(None) | HStmtKind::Break | HStmtKind::Continue => {}
        }
        self.line = saved;
    }

    /// A change to the place's local, and its index expressions.
    fn place(&mut self, p: &Place) {
        self.mutated[p.local].get_or_insert(self.line);
        for step in &p.path {
            if let Step::Index { index, .. } | Step::Key(index) = step {
                self.value(index, Dest::None);
            }
        }
    }

    fn edge(&mut self, from: usize, to: Dest) {
        match to {
            Dest::None => {}
            Dest::Local(l) if l == from => {}
            _ => self.edges.push((from, to)),
        }
    }

    /// `e`'s value goes to `dest`; its parts are only read unless they
    /// become part of that value.
    /// Whether `e`'s value, or an error it may raise, holds references.
    fn carries(&self, e: &HExpr) -> bool {
        fn managed(t: &Ty) -> bool {
            match t {
                Ty::Fail(ok, errs) => managed(ok) || errs.iter().any(managed),
                t => t.needs_drop(),
            }
        }
        let raises = match &e.kind {
            HExprKind::Call(g, _) => self.prog.fns[*g].errs.as_ref().is_some_and(|es| es.iter().any(managed)),
            _ => false,
        };
        managed(&e.ty) || raises
    }

    fn value(&mut self, e: &HExpr, dest: Dest) {
        let kept = if self.carries(e) { dest } else { Dest::None };
        match &e.kind {
            HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_)
            | HExprKind::ApiDoc(_) | HExprKind::None => {}
            HExprKind::Interp(ps) => self.pieces(ps),
            HExprKind::LogWrite(w) => {
                self.pieces(&w.message);
                for (_, e) in &w.fields {
                    self.value(e, Dest::None);
                }
            }
            HExprKind::Local(id) => self.edge(*id, kept),
            HExprKind::Array(es) | HExprKind::Tuple(es) => {
                for x in es {
                    self.value(x, kept);
                }
            }
            HExprKind::Map(pairs) => {
                for (k, v) in pairs {
                    self.value(k, kept);
                    self.value(v, kept);
                }
            }
            HExprKind::Some(x) => self.value(x, kept),
            HExprKind::IntNeg(x) | HExprKind::FloatNeg(x) | HExprKind::BitNot(x) | HExprKind::Not(x) => self.value(x, Dest::None),
            HExprKind::Arith(_, a, b) | HExprKind::Cmp(_, a, b) | HExprKind::And(a, b) | HExprKind::Or(a, b) => {
                self.value(a, Dest::None);
                self.value(b, Dest::None);
            }
            HExprKind::Call(g, args) => self.call(*g, args, kept),
            HExprKind::ExternCall(x, args) if self.prog.externs.get(*x).is_some_and(crate::hir::only_reads) => {
                for a in args {
                    self.value(a, Dest::None);
                }
            }
            HExprKind::ExternCall(x, args) => {
                // C may return part of what it's given. Given numbers and
                // strings only, it reaches nothing else to release.
                let sink = if crate::hir::reaches_no_values(self.prog, *x, args) { self.sink(Escape::Extern, true, true) } else { self.unknown(Escape::Extern) };
                let d = if kept == Dest::None { sink } else { self.junction(&[sink, kept]) };
                for a in args {
                    self.value(a, d);
                }
            }
            HExprKind::Lambda(l) => self.value(&l.body, kept),
            HExprKind::CallParam(local, args) => {
                let d = self.unknown(Escape::UnknownCall);
                for a in args {
                    self.value(a, d);
                }
                self.edge(*local, Dest::None);
            }
            HExprKind::MakeFn(l, _) => {
                let d = self.sink(Escape::Captured, true, false);
                for id in free_locals(l) {
                    self.edge(id, d);
                }
                self.value(&l.body, d);
            }
            HExprKind::CallFn(callee, args) => {
                self.value(callee, Dest::None);
                let d = self.unknown(Escape::UnknownCall);
                for a in args {
                    self.value(a, d);
                }
            }
            HExprKind::Inline { binds, body, .. } => {
                for (id, x) in binds {
                    self.value(x, Dest::Local(*id));
                }
                self.value(body, kept);
            }
            HExprKind::Each { arr, init, lambda, .. } => {
                for &p in &lambda.params {
                    self.value(arr, Dest::Local(p));
                }
                self.value(arr, kept);
                if let Some(i) = init {
                    self.value(i, kept);
                }
                self.value(&lambda.body, kept);
            }
            HExprKind::Builtin(_, args) => {
                for a in args {
                    self.value(a, kept);
                }
            }
            HExprKind::Push(place, v) | HExprKind::Append(place, v) => {
                self.value(v, Dest::Local(place.local));
                self.place(place);
            }
            HExprKind::Pop(place) => {
                self.edge(place.local, kept);
                self.place(place);
            }
            HExprKind::Truncate(place, n) => {
                self.value(n, Dest::None);
                self.place(place);
            }
            HExprKind::Sort(place, range) => {
                for n in range.iter().flat_map(|r| r.iter()) {
                    self.value(n, Dest::None);
                }
                self.place(place);
            }
            HExprKind::WriteBytes { place, at, value, .. } => {
                if let Some(at) = at {
                    self.value(at, Dest::None);
                }
                self.value(value, Dest::None);
                self.place(place);
            }
            HExprKind::Remove(place, k) => {
                self.value(k, Dest::None);
                self.edge(place.local, kept);
                self.place(place);
            }
            HExprKind::Record { spread, fields } => {
                if let Some(s) = spread {
                    self.value(s, kept);
                }
                for (_, x) in fields {
                    self.value(x, kept);
                }
            }
            HExprKind::Variant { fields, .. } => {
                for (_, x) in fields {
                    self.value(x, kept);
                }
            }
            HExprKind::Match { scrut, arms } => {
                let binds: Vec<LocalId> = arms.iter().flat_map(|a| pattern_binds(&a.pat)).collect();
                match binds.first() {
                    None => self.value(scrut, Dest::None),
                    Some(&first) => {
                        self.value(scrut, Dest::Local(first));
                        for &b in &binds[1..] {
                            self.edge(first, Dest::Local(b));
                        }
                    }
                }
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.value(g, Dest::None);
                    }
                    match &a.body {
                        HArmBody::Expr(x) => self.value(x, kept),
                        HArmBody::Block(b) => self.block(b),
                        HArmBody::Valued(b, x) => {
                            self.block(b);
                            self.value(x, kept);
                        }
                    }
                }
            }
            // `?` passes the error on to the caller, the value here.
            HExprKind::Try(x) => {
                let d = if self.carries(x) {
                    let raised = self.sink(Escape::Raised, true, false);
                    if kept == Dest::None { raised } else { self.junction(&[raised, kept]) }
                } else {
                    Dest::None
                };
                self.value(x, d);
            }
            // The binding holds the error `value` raised.
            HExprKind::Catch { value, bind, handler } => {
                let d = match (bind, kept) {
                    (Some(b), Dest::None) => Dest::Local(*b),
                    (Some(b), _) => self.junction(&[kept, Dest::Local(*b)]),
                    (None, _) => kept,
                };
                self.value(value, d);
                match &**handler {
                    HHandler::Value(h) => self.value(h, kept),
                    HHandler::Jump(s) => self.stmt(s),
                    HHandler::Block(b, x) => {
                        self.block(b);
                        if let Some(x) = x {
                            self.value(x, kept);
                        }
                    }
                }
            }
            HExprKind::Fallible { body, value, .. } => {
                self.block(body);
                if let Some(x) = value {
                    self.value(x, kept);
                }
            }
            HExprKind::Field(base, _) => self.value(base, kept),
            HExprKind::Index { arr, index, .. } => {
                self.value(arr, kept);
                self.value(index, Dest::None);
            }
            HExprKind::Key { map, key } => {
                self.value(map, kept);
                self.value(key, Dest::None);
            }
            HExprKind::IfElse(c, a, b) => {
                self.value(c, Dest::None);
                self.value(a, kept);
                self.value(b, kept);
            }
        }
    }

    fn pieces(&mut self, ps: &[HPiece]) {
        for p in ps {
            if let HPiece::Hole(e, _) = p {
                self.value(e, Dest::None);
            }
        }
    }

    /// A call to a function of this program: each argument goes where the
    /// callee's summary says. A lambda's result may become part of the
    /// call's result.
    fn call(&mut self, g: usize, args: &[HExpr], kept: Dest) {
        let callee = &self.prog.fns[g];
        let summary = self.summaries.params.get(g).cloned().unwrap_or_default();
        if self.summaries.invalidates.get(g).copied().unwrap_or(true) {
            self.invalidating_call = true;
            self.invalidated_at.get_or_insert(self.line);
        }
        for (i, a) in args.iter().enumerate() {
            if let HExprKind::Lambda(l) = &a.kind {
                self.value(&l.body, kept);
                continue;
            }
            let p = summary.get(i).copied().unwrap_or(ParamSummary::PESSIMISTIC);
            let mut to = Vec::new();
            if p.kept || p.mutated {
                to.push(self.sink(Escape::KeptBy(super::dump::function_name(callee)), p.kept, p.mutated));
            }
            if p.returned && kept != Dest::None {
                to.push(kept);
            }
            let d = match to[..] {
                [] => Dest::None,
                [d] => d,
                _ => self.junction(&to),
            };
            self.value(a, d);
        }
        // A `mut` argument is changed by the call (ADR 0073).
        let changed: Vec<LocalId> = crate::hir::mut_args(self.prog, g, args).map(|(_, id)| id).collect();
        for id in changed {
            self.mutated[id].get_or_insert(self.line);
        }
    }
}

/// The locals a lambda reads that it doesn't bind itself: its captures.
pub(crate) fn free_locals(l: &HLambda) -> Vec<LocalId> {
    let mut bound: BTreeSet<LocalId> = l.params.iter().copied().collect();
    let mut read = Vec::new();
    let mut visit = |n: Walked<'_>| match n {
        Walked::Expr(e) => match &e.kind {
            HExprKind::Local(id) => read.push(*id),
            HExprKind::Inline { binds, .. } => bound.extend(binds.iter().map(|(id, _)| *id)),
            HExprKind::Lambda(inner) | HExprKind::MakeFn(inner, _) => bound.extend(inner.params.iter().copied()),
            HExprKind::Each { lambda, .. } => bound.extend(lambda.params.iter().copied()),
            HExprKind::Catch { bind: Some(b), .. } => {
                bound.insert(*b);
            }
            HExprKind::Match { arms, .. } => bound.extend(arms.iter().flat_map(|a| pattern_binds(&a.pat))),
            _ => {}
        },
        Walked::Stmt(s) => match &s.kind {
            HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. } => {
                bound.insert(*local);
            }
            HStmtKind::ForArray { var: Some(v), .. } | HStmtKind::ForRange { var: Some(v), .. } => {
                bound.insert(*v);
            }
            _ => {}
        },
    };
    walk_expr(&l.body, &mut visit);
    let mut seen = BTreeSet::new();
    read.into_iter().filter(|id| !bound.contains(id) && seen.insert(*id)).collect()
}

/// The locals a pattern binds.
pub(super) fn pattern_binds(p: &HPat) -> Vec<LocalId> {
    let mut out = Vec::new();
    fn go(p: &HPat, out: &mut Vec<LocalId>) {
        match p {
            HPat::Bind(id) => out.push(*id),
            HPat::Variant { fields, .. } => fields.iter().for_each(|(_, q)| go(q, out)),
            HPat::Or(ps) => ps.iter().for_each(|q| go(q, out)),
            HPat::Some(q) | HPat::Member(_, q) => go(q, out),
            HPat::Wild | HPat::Int(_) | HPat::Range { .. } | HPat::Bool(_) | HPat::Str(_) | HPat::None => {}
        }
    }
    go(p, &mut out);
    out
}
