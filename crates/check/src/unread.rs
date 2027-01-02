//! Which records' fields the program reads (ADR 0079): a field nothing
//! reads needn't be built when it is decoded, only checked.
//!
//! A field counts as read when:
//! - `x.f` names it, or a place's path (`x.f = …`, `x.f += …`) goes
//!   through it;
//! - a `match` pattern takes a record apart (every field of the matched
//!   type then counts);
//! - a value holding the record is used whole by something other than
//!   compiled code: formatted (interpolation, `print`, std.log), compared,
//!   used as a map key, passed to C or to a builtin other than the few
//!   that only move values (`count`, `enumerate`, `take`, slices, `copy`,
//!   `repeat`, and `scratch_push`, which the direct reader of an array
//!   keeps its elements with), written as bytes (`push_le` and its like),
//!   sorted by, or sorted in place (`xs.sort()`);
//! - it is in an error type, which the runtime prints whole when the
//!   error leaves `main` or a test.
//!
//! The conversions the compiler writes count like any other code:
//! `encode` reads every field it writes with `x.f`, and a `check:`
//! function is ordinary code. Templates aren't read: their copies are.
//! Anything else is a whole use, so the set only ever grows.
use crate::hir::*;
use crate::visit::by_ref::{walk_block, Node};
use std::collections::HashSet;

/// Each `(record type, field)` that `fns` may read.
pub(crate) fn read_fields(fns: &[HFn], skip: &dyn Fn(usize) -> bool, types: &[HType]) -> HashSet<(usize, usize)> {
    let mut r = Reads { types, read: HashSet::new(), whole: HashSet::new() };
    for (i, f) in fns.iter().enumerate() {
        if skip(i) {
            continue;
        }
        // An error that leaves `main` or a test is printed whole.
        for e in f.errs.iter().flatten() {
            r.all(e);
        }
        for &p in &f.params {
            r.ty_maps(&f.locals[p].ty);
        }
        for l in &f.locals {
            r.ty_maps(&l.ty);
        }
        walk_block(&f.body, &mut |n| match n {
            Node::Expr(e) => r.expr(e, f),
            Node::Stmt(s) => r.stmt(s, f),
        });
    }
    r.read
}

struct Reads<'a> {
    types: &'a [HType],
    read: HashSet<(usize, usize)>,
    /// Types already marked whole.
    whole: HashSet<usize>,
}

impl Reads<'_> {
    fn expr(&mut self, e: &HExpr, f: &HFn) {
        self.ty_maps(&e.ty);
        match &e.kind {
            HExprKind::Field(base, i) => {
                if let Ty::Record(r) = &base.ty {
                    self.read.insert((r.id, *i));
                }
            }
            HExprKind::Interp(pieces) => self.pieces(pieces),
            HExprKind::LogWrite(w) => {
                self.pieces(&w.message);
                for (_, v) in &w.fields {
                    self.all(&v.ty);
                }
            }
            HExprKind::Cmp(_, a, b) => {
                self.all(&a.ty);
                self.all(&b.ty);
            }
            HExprKind::Builtin(b, args) => {
                let moves_only = matches!(b, Builtin::ArrCount | Builtin::Enumerate | Builtin::Take | Builtin::Flatten | Builtin::ArraySlice
                    | Builtin::ArraySliceFrom | Builtin::Copy | Builtin::ArrayRepeat | Builtin::ScratchPush);
                if !moves_only {
                    for a in args {
                        self.all(&a.ty);
                    }
                }
            }
            HExprKind::ExternCall(_, args) => {
                for a in args {
                    self.all(&a.ty);
                }
            }
            HExprKind::Each { op: Each::SortBy, lambda, .. } => self.all(&lambda.body.ty),
            HExprKind::Match { scrut, arms } => {
                if arms.iter().any(|a| takes_apart(&a.pat)) {
                    self.all(&scrut.ty);
                }
            }
            // Every method that changes a place; `Sort` is below.
            HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Remove(p, _)
            | HExprKind::Truncate(p, _) => self.place(p, f),
            // A record with a layout is written whole (ADR 0069).
            HExprKind::WriteBytes { place, value, .. } => {
                self.place(place, f);
                self.all(&value.ty);
            }
            // `xs.sort()` compares its elements whole (ADR 0110).
            HExprKind::Sort(p, _) => {
                self.place(p, f);
                self.all(&f.locals[p.local].ty);
            }
            // These move a value, or use one that holds no record. Listed,
            // so that a new kind of expression has to be thought about.
            HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_) | HExprKind::ApiDoc(_)
            | HExprKind::IntNeg(_) | HExprKind::FloatNeg(_) | HExprKind::BitNot(_) | HExprKind::Not(_) | HExprKind::Arith(..)
            | HExprKind::And(..) | HExprKind::Or(..) | HExprKind::Local(_) | HExprKind::Array(_) | HExprKind::Map(_) | HExprKind::Tuple(_)
            | HExprKind::Call(..) | HExprKind::Lambda(_) | HExprKind::CallParam(..) | HExprKind::MakeFn(..) | HExprKind::CallFn(..)
            | HExprKind::Inline { .. } | HExprKind::Each { .. } | HExprKind::Record { .. } | HExprKind::Variant { .. } | HExprKind::None
            | HExprKind::Some(_) | HExprKind::Try(_) | HExprKind::Catch { .. } | HExprKind::Fallible { .. } | HExprKind::Index { .. }
            | HExprKind::Key { .. } | HExprKind::IfElse(..) => {}
        }
    }

    fn stmt(&mut self, s: &HStmt, f: &HFn) {
        match &s.kind {
            HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } => self.place(place, f),
            HStmtKind::Let { .. } | HStmtKind::Assign { .. } | HStmtKind::Compound { .. } | HStmtKind::Expr(_) | HStmtKind::If { .. }
            | HStmtKind::While { .. } | HStmtKind::ForRange { .. } | HStmtKind::ForArray { .. } | HStmtKind::Return(_) | HStmtKind::Raise(_)
            | HStmtKind::IfLet { .. } | HStmtKind::Seq(_) | HStmtKind::Break | HStmtKind::Continue | HStmtKind::Region { .. } => {}
        }
    }

    fn pieces(&mut self, pieces: &[HPiece]) {
        for p in pieces {
            if let HPiece::Hole(h, _) = p {
                self.all(&h.ty);
            }
        }
    }

    /// The fields a place's path goes through.
    fn place(&mut self, p: &Place, f: &HFn) {
        let mut ty = f.locals[p.local].ty.clone();
        for step in &p.path {
            ty = match (step, &ty) {
                (Step::Field(i), Ty::Record(r)) => {
                    self.read.insert((r.id, *i));
                    match self.field_ty(r, *i) {
                        Some(t) => t,
                        None => return self.all(&f.locals[p.local].ty),
                    }
                }
                (Step::Field(i), Ty::Tuple(ts)) => ts[*i].clone(),
                (Step::Index { .. }, Ty::Array(x)) => (**x).clone(),
                (Step::Key(_), Ty::Map(_, x)) => (**x).clone(),
                // A path the types don't explain: everything it could reach.
                _ => return self.all(&f.locals[p.local].ty),
            };
        }
    }

    fn field_ty(&self, r: &TyRef, i: usize) -> Option<Ty> {
        let t = self.types.get(r.id)?;
        let (_, ft) = t.variants.first()?.fields.get(i)?;
        let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
        Some(crate::generic::subst(ft, &binding))
    }

    /// A map's keys are hashed and compared whole.
    fn ty_maps(&mut self, t: &Ty) {
        match t {
            Ty::Map(k, v) => {
                self.all(k);
                self.ty_maps(v);
            }
            Ty::Array(x) | Ty::Opt(x) => self.ty_maps(x),
            Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().for_each(|x| self.ty_maps(x)),
            Ty::Fail(x, es) => {
                self.ty_maps(x);
                es.iter().for_each(|x| self.ty_maps(x));
            }
            _ => {}
        }
    }

    /// Every field of every record `t` holds.
    fn all(&mut self, t: &Ty) {
        match t {
            Ty::Record(r) | Ty::Sum(r) => {
                if !self.whole.insert(r.id) {
                    return;
                }
                let Some(ty) = self.types.get(r.id) else { return };
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                let fields: Vec<(usize, usize, Ty)> = ty.variants.iter().enumerate()
                    .flat_map(|(v, var)| var.fields.iter().enumerate().map(move |(i, (_, ft))| (v, i, ft.clone())))
                    .collect();
                let record = !ty.sum;
                for (_, i, ft) in fields {
                    if record {
                        self.read.insert((r.id, i));
                    }
                    self.all(&crate::generic::subst(&ft, &binding));
                }
            }
            Ty::Array(x) | Ty::Opt(x) => self.all(x),
            Ty::Map(k, v) => {
                self.all(k);
                self.all(v);
            }
            Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().for_each(|x| self.all(x)),
            Ty::Fail(x, es) => {
                self.all(x);
                es.iter().for_each(|x| self.all(x));
            }
            Ty::Fn(ps, ret) => {
                ps.iter().for_each(|x| self.all(x));
                self.all(ret);
            }
            _ => {}
        }
    }
}

/// Whether a pattern looks inside a record or variant's fields.
fn takes_apart(p: &HPat) -> bool {
    match p {
        HPat::Variant { fields, .. } => !fields.is_empty(),
        HPat::Or(ps) => ps.iter().any(takes_apart),
        HPat::Some(x) | HPat::Member(_, x) => takes_apart(x),
        _ => false,
    }
}
