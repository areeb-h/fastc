//! A generic function called with nothing (unit) for a type parameter,
//! like `transaction(db, d => record(d)?)` whose body returns nothing.
//!
//! Nothing is a value with no bits: a copy taking it for `T` declares no
//! variable of it, passes no argument for it and returns no value
//! (emit_c). What it can't do is keep it: outside generics an array,
//! optional, tuple, map or record never holds nothing ("this returns
//! nothing, so it can't be an array element"), and a copy that would is
//! refused here, at the call that chose it, naming where it is kept.

use crate::hir::{HFn, HExpr, HExprKind, Ty};
use crate::visit::by_ref::{walk_block, Node};
use crate::Checker;
use fastc_syntax::Span;

/// A call that chose nothing for some type parameter of a generic function.
pub(crate) struct UnitCall {
    /// The copy it runs.
    pub id: usize,
    pub span: Span,
    pub module: usize,
    pub name: String,
    /// The type parameters it set to nothing, as declared.
    pub params: Vec<String>,
}

/// Where `t` keeps nothing: "an array" for `[()]`, and so on.
fn kept(t: &Ty) -> Option<String> {
    fn holds(t: &Ty) -> bool {
        match t {
            Ty::Unit => true,
            Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => holds(x),
            Ty::Map(k, v) => holds(k) || holds(v),
            Ty::Tuple(ts) => ts.iter().any(holds),
            Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(holds),
            Ty::Fn(ps, r) => ps.iter().any(holds) || holds(r),
            Ty::Fail(ok, _) => holds(ok),
            _ => false,
        }
    }
    match t {
        Ty::Array(x) if holds(x) => Some("an array".into()),
        Ty::Opt(x) if holds(x) => Some("an optional".into()),
        Ty::Block(x) if holds(x) => Some("a block".into()),
        Ty::Map(k, v) if holds(k) || holds(v) => Some("a map".into()),
        Ty::Tuple(ts) if ts.iter().any(holds) => Some("a tuple".into()),
        Ty::Record(r) | Ty::Sum(r) if r.args.iter().any(holds) => Some(format!("a `{}`", r.name)),
        // A function returning nothing, or failing with nothing to give,
        // keeps nothing; one returning a container might.
        Ty::Fn(ps, r) => ps.iter().find_map(kept).or_else(|| kept(r)),
        Ty::Fail(ok, _) => kept(ok),
        _ => None,
    }
}

/// Where copy `f` keeps nothing, if it does.
fn kept_in(f: &HFn) -> Option<String> {
    if let Some(k) = f.locals.iter().find_map(|l| kept(&l.ty)).or_else(|| kept(&f.ret)) {
        return Some(k);
    }
    let mut found = None;
    walk_block(&f.body, &mut |n| {
        if found.is_none() {
            if let Node::Expr(e) = n {
                found = kept(&e.ty);
            }
        }
    });
    found
}

/// The copies `id` runs, itself first: those numbered from `base`.
fn reached(fns: &[HFn], id: usize, base: usize) -> Vec<usize> {
    let mut seen = vec![id];
    let mut work = vec![id];
    while let Some(i) = work.pop() {
        walk_block(&fns[i].body, &mut |n| {
            if let Node::Expr(HExpr { kind: HExprKind::Call(c, _), .. }) = n {
                if *c >= base && !seen.contains(c) {
                    seen.push(*c);
                    work.push(*c);
                }
            }
        });
    }
    seen
}

impl Checker<'_> {
    /// Refuses each call choosing nothing for a type parameter whose copy,
    /// or a copy it runs, would keep it. `fns` are the instantiated
    /// functions, copies numbered from `base`.
    pub(crate) fn refuse_kept_unit(&mut self, fns: &[HFn], base: usize) {
        let calls = std::mem::take(&mut self.unit_calls);
        let module = self.current_module;
        for call in calls {
            let Some(place) = reached(fns, call.id, base).into_iter().find_map(|i| kept_in(&fns[i])) else { continue };
            self.current_module = call.module;
            let params = call.params.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(" and ");
            self.err(call.span, format!("{params} is nothing in this call to `{}`, which keeps it in {place}", call.name),
                "a value that is nothing can't be kept: call what gives it on its own line, or have it return a value");
        }
        self.current_module = module;
    }
}
