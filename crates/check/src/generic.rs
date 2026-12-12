//! Generic functions (ADR 0058), compiled by copying.
//!
//! A generic function is checked once, its type parameters standing for
//! any type with their constraints (`Ty::Param`). A call binds them, by
//! unifying the parameters with the arguments, and calls a reserved
//! function number: the template and its type arguments. After checking,
//! `instantiate` builds each reserved function that a compiled function
//! calls, by copying the template's HIR with the types substituted.

use std::collections::HashMap;

use crate::hir::*;
use crate::visit::by_mut::{walk_block, NodeMut};

/// The most copies `instantiate` makes before deciding a function needs a
/// new type for every copy, as `f[T]` calling `f[[T]]` would.
const COPY_BUDGET: usize = 1_000;

/// Binds the type parameters in `pattern` so it matches `ty`. False when
/// they can't be: a parameter already bound to another type, or shapes
/// that differ.
pub(crate) fn unify(pattern: &Ty, ty: &Ty, binding: &mut [Option<Ty>]) -> bool {
    if ty.has_error() {
        return true;
    }
    match (pattern, ty) {
        (Ty::Param(p), t) => match &binding[p.index] {
            Some(bound) => bound == t,
            None => {
                binding[p.index] = Some(t.clone());
                true
            }
        },
        (Ty::Array(a), Ty::Array(b)) => unify(a, b, binding),
        (Ty::Opt(a), Ty::Opt(b)) => unify(a, b, binding),
        // A plain value is passed where an optional is taken.
        (Ty::Opt(a), b) => unify(a, b, binding),
        (Ty::Map(k, v), Ty::Map(k2, v2)) => unify(k, k2, binding) && unify(v, v2, binding),
        (Ty::Tuple(xs), Ty::Tuple(ys)) => xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| unify(x, y, binding)),
        (Ty::Fn(ps, r), Ty::Fn(qs, r2)) => ps.len() == qs.len() && ps.iter().zip(qs).all(|(p, q)| unify(p, q, binding)) && unify(r, r2, binding),
        (Ty::Fail(ok, es), Ty::Fail(ok2, es2)) => es == es2 && unify(ok, ok2, binding),
        (a, b) => a == b,
    }
}

/// Whether `t` mentions a type parameter.
pub(crate) fn has_param(t: &Ty) -> bool {
    match t {
        Ty::Param(_) => true,
        Ty::Array(x) | Ty::Opt(x) => has_param(x),
        Ty::Map(k, v) => has_param(k) || has_param(v),
        Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(has_param),
        Ty::Fn(ps, r) => ps.iter().any(has_param) || has_param(r),
        Ty::Fail(ok, es) => has_param(ok) || es.iter().any(has_param),
        _ => false,
    }
}

/// `t` with each type parameter bound in `binding` replaced; unbound ones
/// stay as they are.
pub(crate) fn subst(t: &Ty, binding: &[Option<Ty>]) -> Ty {
    let s = |t: &Ty| subst(t, binding);
    match t {
        Ty::Param(p) => binding.get(p.index).cloned().flatten().unwrap_or_else(|| t.clone()),
        Ty::Array(x) => Ty::Array(Box::new(s(x))),
        Ty::Opt(x) => Ty::Opt(Box::new(s(x))),
        Ty::Map(k, v) => Ty::Map(Box::new(s(k)), Box::new(s(v))),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(s).collect()),
        Ty::Errs(ts) => Ty::Errs(ts.iter().map(s).collect()),
        Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(s).collect(), Box::new(s(r))),
        Ty::Fail(ok, es) => Ty::Fail(Box::new(s(ok)), es.iter().map(s).collect()),
        other => other.clone(),
    }
}

/// The reserved functions: generic function `template` with these type
/// arguments, numbered from `base`, the number of declared functions.
#[derive(Default)]
pub(crate) struct Instances {
    pub keys: Vec<(usize, Vec<Ty>)>,
    pub ids: HashMap<(usize, Vec<Ty>), usize>,
}

impl Instances {
    /// The function number for `template` with `args`, reserved if new.
    pub(crate) fn id(&mut self, base: usize, template: usize, args: Vec<Ty>) -> usize {
        let key = (template, args);
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let id = base + self.keys.len();
        self.keys.push(key.clone());
        self.ids.insert(key, id);
        id
    }
}

/// Builds every reserved function a compiled function calls. `fns` holds
/// the declared functions, `templates[i]` saying which are generic. The
/// result numbers them as the checker did: declared ones, then reserved
/// ones. Templates, and reserved ones nothing compiled calls, become empty
/// functions that nothing calls. `Err` names a template whose copies
/// never end.
pub(crate) fn instantiate(mut fns: Vec<HFn>, templates: &[bool], mut instances: Instances) -> Result<Vec<HFn>, usize> {
    let base = fns.len();
    let stub = |name: &str| HFn { name: name.to_string(), instance: 0, params: vec![], ret: Ty::Unit, errs: None, locals: vec![], body: HBlock::default(), line: 0 };
    let mut built: Vec<bool> = Vec::new();
    let mut work: Vec<usize> = (0..base).filter(|&i| !templates[i]).collect();
    let mut copies: HashMap<usize, usize> = HashMap::new();
    while let Some(i) = work.pop() {
        let mut calls = Vec::new();
        crate::visit::by_ref::walk_block(&fns[i].body, &mut |n| {
            if let crate::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Call(idx, _), .. }) = n {
                if *idx >= base {
                    calls.push(*idx);
                }
            }
        });
        for id in calls {
            let k = id - base;
            if built.len() <= k {
                built.resize(instances.keys.len(), false);
            }
            if built[k] {
                continue;
            }
            built[k] = true;
            let (template, args) = instances.keys[k].clone();
            let n = copies.entry(template).or_insert(0);
            *n += 1;
            if instances.keys.len() > COPY_BUDGET {
                return Err(template);
            }
            let copy = copy_of(&fns[template], &args, *n, base, &mut instances);
            while fns.len() <= id {
                fns.push(stub(""));
            }
            fns[id] = copy;
            work.push(id);
        }
    }
    while fns.len() < base + instances.keys.len() {
        fns.push(stub(""));
    }
    for (i, f) in fns.iter_mut().enumerate().take(base) {
        if templates[i] {
            *f = stub(&f.name);
        }
    }
    for (k, f) in fns.iter_mut().enumerate().skip(base) {
        if f.name.is_empty() {
            f.name = format!("fcgeneric_unused{k}");
        }
    }
    Ok(fns)
}

/// Copy `n` of `template` with type arguments `args`. Calls in it to other
/// reserved functions are remapped to those functions with `args`
/// substituted, reserving them as needed.
fn copy_of(template: &HFn, args: &[Ty], n: usize, base: usize, instances: &mut Instances) -> HFn {
    let binding: Vec<Option<Ty>> = args.iter().cloned().map(Some).collect();
    let mut f = template.clone();
    f.name = format!("{}__t{n}", template.name);
    f.locals.iter_mut().for_each(|l| l.ty = subst(&l.ty, &binding));
    f.ret = subst(&f.ret, &binding);
    if let Some(errs) = &mut f.errs {
        errs.iter_mut().for_each(|e| *e = subst(e, &binding));
    }
    walk_block(&mut f.body, &mut |node| {
        let NodeMut::Expr(e) = node else { return };
        e.ty = subst(&e.ty, &binding);
        if let HExprKind::Call(idx, _) = &mut e.kind {
            if *idx >= base {
                let (inner, inner_args) = instances.keys[*idx - base].clone();
                let concrete = inner_args.iter().map(|t| subst(t, &binding)).collect();
                *idx = instances.id(base, inner, concrete);
            }
        }
    });
    f
}
