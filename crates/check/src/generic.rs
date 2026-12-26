//! Generic functions (ADR 0058), compiled by copying.
//!
//! A generic function is checked once, its type parameters standing for
//! any type with their constraints (`Ty::Param`). A call binds them, by
//! unifying the parameters with the arguments, and calls a reserved
//! function number: the template and its type arguments. After checking,
//! `instantiate` builds each reserved function that a compiled function
//! calls, by copying the template's HIR with the types substituted.

use std::collections::HashMap;

use crate::builtins::Known;
use crate::derive::Derive;
use crate::hir::*;
use crate::visit::by_mut::{walk_block, NodeMut};

/// The most copies `instantiate` makes before deciding a function needs a
/// new type for every copy, as `f[T]` calling `f[[T]]` would.
const COPY_BUDGET: usize = 1_000;

/// Why `instantiate` built no program: copying the function numbered
/// never ends, or its copies' values' types, with those of the values
/// checked before, have more than `types::PROGRAM_TYPE_PARTS` parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    Endless(usize),
    TooLarge(usize),
}

/// Binds the type parameters in `pattern` so it matches `ty`. False when
/// they can't be: a parameter already bound to another type, or shapes
/// that differ.
pub(crate) fn unify(pattern: &Ty, ty: &Ty, binding: &mut [Option<Ty>]) -> bool {
    if ty.has_error() {
        // Already reported: what the pattern's parameters stand for is
        // unknown, not missing, so nothing more is said about them.
        for (i, b) in binding.iter_mut().enumerate() {
            if b.is_none() && mentions(pattern, i) {
                *b = Some(Ty::Error);
            }
        }
        return true;
    }
    match (pattern, ty) {
        (Ty::Param(p), t) => match &binding[p.index] {
            Some(bound) if bound.has_error() => {
                binding[p.index] = Some(t.clone());
                true
            }
            Some(bound) => bound == t,
            None => {
                binding[p.index] = Some(t.clone());
                true
            }
        },
        (Ty::Array(a), Ty::Array(b)) | (Ty::Block(a), Ty::Block(b)) => unify(a, b, binding),
        (Ty::Opt(a), Ty::Opt(b)) => unify(a, b, binding),
        // A plain value is passed where an optional is taken.
        (Ty::Opt(a), b) => unify(a, b, binding),
        (Ty::Map(k, v), Ty::Map(k2, v2)) => unify(k, k2, binding) && unify(v, v2, binding),
        (Ty::Tuple(xs), Ty::Tuple(ys)) => xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| unify(x, y, binding)),
        (Ty::Fn(ps, r), Ty::Fn(qs, r2)) => ps.len() == qs.len() && ps.iter().zip(qs).all(|(p, q)| unify(p, q, binding)) && unify(r, r2, binding),
        (Ty::Fail(ok, es), Ty::Fail(ok2, es2)) => unify_errs(es, es2, binding) && unify(ok, ok2, binding),
        // A function that can't fail, where one failing with a set is taken.
        (Ty::Fail(ok, es), ok2) if es.iter().any(|e| matches!(e, Ty::Param(_))) => unify_errs(es, &[], binding) && unify(ok, ok2, binding),
        (Ty::Record(a), Ty::Record(b)) | (Ty::Sum(a), Ty::Sum(b)) if a.id == b.id && !a.args.is_empty() =>
            a.args.len() == b.args.len() && a.args.iter().zip(&b.args).all(|(x, y)| unify(x, y, binding)),
        (a, b) => a == b,
    }
}

/// Binds the type parameter standing for an error set in `pattern`, as
/// `E` in `fails E | NetError`, to the errors of `found` the pattern
/// doesn't list. Already bound, it grows to take them in: function values
/// failing with fewer errors are widened to it. Two parameters in one set
/// can't be told apart, so neither is bound.
fn unify_errs(pattern: &[Ty], found: &[Ty], binding: &mut [Option<Ty>]) -> bool {
    let params: Vec<usize> = pattern.iter().filter_map(|e| match e { Ty::Param(p) => Some(p.index), _ => None }).collect();
    // A generic caller's own parameters are errors to bind like any other.
    let rest: Vec<Ty> = found.iter().filter(|e| !pattern.iter().any(|p| p == *e && !matches!(p, Ty::Param(_)))).cloned().collect();
    match params.as_slice() {
        [] => rest.is_empty(),
        [p] => {
            let mut set = binding[*p].as_ref().map(members).unwrap_or_default();
            set.extend(rest);
            binding[*p] = Some(error_set(set));
            true
        }
        _ => true,
    }
}

/// Whether `t` is a function type failing with a set that has a type
/// parameter, as `fn() -> T fails E`: arguments for it each add their
/// errors to `E`, and are widened to the whole set once it's known.
pub(crate) fn takes_error_set(t: &Ty) -> bool {
    matches!(t, Ty::Fn(_, r) if matches!(&**r, Ty::Fail(_, es) if es.iter().any(|e| matches!(e, Ty::Param(_)))))
}

/// The errors a type standing for an error set holds.
pub(crate) fn members(t: &Ty) -> Vec<Ty> {
    match t {
        Ty::Errs(ts) => ts.clone(),
        t => vec![t.clone()],
    }
}

/// A set of errors as a type: one error is itself, more an `Errs`, in the
/// order every error set is kept in.
pub(crate) fn error_set(mut set: Vec<Ty>) -> Ty {
    canonical_errors(&mut set);
    if set.len() == 1 {
        return set.remove(0);
    }
    Ty::Errs(set)
}

/// Sorts errors as declared sets are: by type, type parameters last, each
/// once.
pub(crate) fn canonical_errors(set: &mut Vec<Ty>) {
    set.sort_by_key(|t| match t {
        Ty::Record(r) | Ty::Sum(r) => (0, r.id, format!("{:?}", r.args)),
        Ty::Param(p) => (1, p.index, String::new()),
        _ => (2, 0, String::new()),
    });
    set.dedup();
}

/// An error set with the type parameters bound in `binding` replaced by
/// the errors they stand for.
pub(crate) fn subst_errors(es: &[Ty], binding: &[Option<Ty>]) -> Vec<Ty> {
    let mut set: Vec<Ty> = es.iter().flat_map(|e| match e {
        Ty::Param(p) => match binding.get(p.index).cloned().flatten() {
            Some(t) => members(&t),
            None => vec![e.clone()],
        },
        e => vec![subst(e, binding)],
    }).collect();
    canonical_errors(&mut set);
    set
}

/// Whether `pattern` mentions a type parameter that `binding` leaves
/// unbound. Asked of the declared type, before substituting: after, a
/// generic caller's own type parameters would look unbound too.
pub(crate) fn unbound(pattern: &Ty, binding: &[Option<Ty>]) -> bool {
    match pattern {
        Ty::Param(p) => binding.get(p.index).is_some_and(Option::is_none),
        Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => unbound(x, binding),
        Ty::Map(k, v) => unbound(k, binding) || unbound(v, binding),
        Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(|t| unbound(t, binding)),
        Ty::Fn(ps, r) => ps.iter().any(|t| unbound(t, binding)) || unbound(r, binding),
        Ty::Fail(ok, es) => unbound(ok, binding) || es.iter().any(|t| unbound(t, binding)),
        Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(|t| unbound(t, binding)),
        _ => false,
    }
}

/// `t` with each type parameter bound in `binding` replaced; unbound ones
/// stay as they are. One that would have more than `TYPE_PARTS_LIMIT`
/// parts is not made: it is the error type, noted for the checker to
/// report (`types::take_too_large`).
pub(crate) fn subst(t: &Ty, binding: &[Option<Ty>]) -> Ty {
    let mut left = crate::types::TYPE_PARTS_LIMIT;
    if !subst_fits(t, binding, &mut left) {
        crate::types::note_too_large();
        return Ty::Error;
    }
    replaced(t, binding)
}

/// Takes the parts `t` would have once substituted from `left`; false once
/// it runs out.
fn subst_fits(t: &Ty, binding: &[Option<Ty>], left: &mut usize) -> bool {
    let fits = |t: &Ty, left: &mut usize| subst_fits(t, binding, left);
    if let Ty::Param(p) = t {
        if let Some(Some(b)) = binding.get(p.index) {
            return crate::types::count_type(b, left);
        }
    }
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match t {
        Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => fits(x, left),
        Ty::Map(k, v) => fits(k, left) && fits(v, left),
        Ty::Tuple(xs) | Ty::Errs(xs) => xs.iter().all(|x| fits(x, left)),
        Ty::Fail(x, es) => fits(x, left) && es.iter().all(|e| fits(e, left)),
        Ty::Fn(ps, r) => ps.iter().all(|p| fits(p, left)) && fits(r, left),
        Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => r.args.iter().all(|a| fits(a, left)),
        _ => true,
    }
}

fn replaced(t: &Ty, binding: &[Option<Ty>]) -> Ty {
    let s = |t: &Ty| replaced(t, binding);
    match t {
        Ty::Param(p) => binding.get(p.index).cloned().flatten().unwrap_or_else(|| t.clone()),
        Ty::Array(x) => Ty::Array(Box::new(s(x))),
        Ty::Opt(x) => Ty::Opt(Box::new(s(x))),
        Ty::Block(x) => Ty::Block(Box::new(s(x))),
        Ty::Map(k, v) => Ty::Map(Box::new(s(k)), Box::new(s(v))),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(s).collect()),
        Ty::Errs(ts) => error_set(subst_errors(ts, binding)),
        Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(s).collect(), Box::new(s(r))),
        Ty::Fail(ok, es) => Ty::Fail(Box::new(s(ok)), subst_errors(es, binding)),
        Ty::Record(r) | Ty::Sum(r) if !r.args.is_empty() => {
            // Substituting only adds parts, so a type that dropped still does.
            let args: Vec<Ty> = r.args.iter().map(s).collect();
            let drop = r.drop || args.iter().any(Ty::needs_drop);
            let r = TyRef { args, drop, ..r.clone() };
            if matches!(t, Ty::Sum(_)) { Ty::Sum(r) } else { Ty::Record(r) }
        }
        other => other.clone(),
    }
}

/// What a reserved function number stands for: a generic function, or in
/// a generic body an interface's function, called on a value whose type
/// is a type parameter. Each copy replaces the second by the function its
/// type satisfies the interface with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    Fn(usize),
    Method { iface: usize, method: usize },
}

/// The function each type satisfies each interface function with:
/// (interface, its function, the type) to the function.
pub(crate) type Impls = HashMap<(usize, usize, Ty), usize>;

/// The reserved functions: a target with these type arguments, numbered
/// from `base`, the number of declared functions.
#[derive(Default)]
pub(crate) struct Instances {
    pub keys: Vec<(Target, Vec<Ty>)>,
    pub ids: HashMap<(Target, Vec<Ty>), usize>,
}

impl Instances {
    /// The function number for `target` with `args`, reserved if new.
    pub(crate) fn id(&mut self, base: usize, target: Target, args: Vec<Ty>) -> usize {
        let key = (target, args);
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
/// never end. `derive` writes the bodies of std.json's conversions.
pub(crate) fn instantiate(mut fns: Vec<HFn>, templates: &[bool], mut instances: Instances, impls: &Impls, derive: Option<&Derive>) -> Result<Vec<HFn>, Refused> {
    let base = fns.len();
    let stub = |name: &str| HFn { site: None, name: name.to_string(), instance: 0, params: vec![], ret: Ty::Unit, errs: None, locals: vec![], body: HBlock::default(), line: 0 };
    let mut built: Vec<bool> = Vec::new();
    let mut work: Vec<usize> = (0..base).filter(|&i| !templates[i]).collect();
    let mut copies: HashMap<usize, usize> = HashMap::new();
    build_copies(&mut fns, &mut work, &mut built, &mut copies, base, &mut instances, impls, derive)?;
    // With every copy built, the fields nothing reads are known: the
    // direct readers of records holding some are written again to check
    // those fields without building them (ADR 0079), and what they call
    // is built.
    if let Some(d) = derive {
        let read_value = d.fns.get(&Known::ReadValue).copied();
        let unread = unread_fields(&fns, templates, base, &built, &d.types);
        if !unread.is_empty() {
            d.unread.replace(unread);
            for (k, key) in instances.keys.clone().into_iter().enumerate() {
                let (Target::Fn(template), args) = key else { continue };
                if Some(template) != read_value || !built.get(k).copied().unwrap_or(false) {
                    continue;
                }
                let Some(Ty::Record(r)) = args.first() else { continue };
                if !d.unread.borrow().iter().any(|&(t, _)| t == r.id) {
                    continue;
                }
                let id = base + k;
                let name = fns[id].name.clone();
                let mut copy = copy_of(&fns[template], &args, 0, base, &mut instances, impls);
                if let Some(body) = d.body(template, &args, &mut copy, &mut instances) {
                    copy.body = body;
                }
                copy.name = name;
                fns[id] = copy;
                work.push(id);
            }
            build_copies(&mut fns, &mut work, &mut built, &mut copies, base, &mut instances, impls, derive)?;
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

/// Builds each reserved function the functions in `work` call, and what
/// those call in turn.
#[allow(clippy::too_many_arguments)]
fn build_copies(fns: &mut Vec<HFn>, work: &mut Vec<usize>, built: &mut Vec<bool>, copies: &mut HashMap<usize, usize>, base: usize,
    instances: &mut Instances, impls: &Impls, derive: Option<&Derive>) -> Result<(), Refused> {
    let stub = |name: &str| HFn { site: None, name: name.to_string(), instance: 0, params: vec![], ret: Ty::Unit, errs: None, locals: vec![], body: HBlock::default(), line: 0 };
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
            // Interface functions are only called from templates, never compiled.
            let (Target::Fn(template), args) = instances.keys[k].clone() else { continue };
            let n = copies.entry(template).or_insert(0);
            *n += 1;
            if instances.keys.len() > COPY_BUDGET {
                return Err(Refused::Endless(template));
            }
            // Each value of the copy holds its type whole: they count
            // against the program's budget before the copy is made.
            if !copy_fits(&fns[template], &args) {
                // Types that grow from the earlier copies' are a copy that
                // needs a new type each time.
                let earlier = instances.keys.iter().filter(|(t, a)| *t == Target::Fn(template) && *a != args && a.iter().any(|x| args.iter().any(|y| holds(y, x)))).count();
                return Err(if earlier >= 2 { Refused::Endless(template) } else { Refused::TooLarge(template) });
            }
            let mut copy = copy_of(&fns[template], &args, *n, base, instances, impls);
            if let Some(body) = derive.and_then(|d| d.body(template, &args, &mut copy, instances)) {
                copy.body = body;
            }
            while fns.len() <= id {
                fns.push(stub(""));
            }
            fns[id] = copy;
            work.push(id);
        }
    }
    Ok(())
}

/// Whether `t` holds `part` inside it, not as itself.
fn holds(t: &Ty, part: &Ty) -> bool {
    let inside = |x: &Ty| x == part || holds(x, part);
    match t {
        Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => inside(x),
        Ty::Map(k, v) => inside(k) || inside(v),
        Ty::Tuple(xs) | Ty::Errs(xs) => xs.iter().any(inside),
        Ty::Fail(x, es) => inside(x) || es.iter().any(inside),
        Ty::Fn(ps, r) => ps.iter().any(inside) || inside(r),
        Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => r.args.iter().any(inside),
        _ => false,
    }
}

/// Counts the parts of the types a copy of `template` with `args` would
/// give its values against the program's budget (`types::count_parts`),
/// as checking counts each value's; false if they take it past.
fn copy_fits(template: &HFn, args: &[Ty]) -> bool {
    let binding: Vec<Option<Ty>> = args.iter().cloned().map(Some).collect();
    let mut left = crate::types::program_parts_left();
    let mut fits = true;
    crate::visit::by_ref::walk_block(&template.body, &mut |n| {
        if let crate::visit::by_ref::Node::Expr(e) = n {
            fits = fits && subst_fits(&e.ty, &binding, &mut left);
        }
    });
    let used = crate::types::program_parts_left() - left;
    !crate::types::count_parts(used + usize::from(!fits)) && fits
}

/// The record fields nothing compiled reads: templates, and reserved
/// functions not built, don't count.
fn unread_fields(fns: &[HFn], templates: &[bool], base: usize, built: &[bool], types: &[HType]) -> std::collections::HashSet<(usize, usize)> {
    let skip = |i: usize| if i < base { templates[i] } else { !built.get(i - base).copied().unwrap_or(false) };
    let read = crate::unread::read_fields(fns, &skip, types);
    let mut unread = std::collections::HashSet::new();
    for (id, t) in types.iter().enumerate() {
        if t.sum || t.template {
            continue;
        }
        for i in 0..t.variants.first().map_or(0, |v| v.fields.len()) {
            if !read.contains(&(id, i)) {
                unread.insert((id, i));
            }
        }
    }
    unread
}

/// Copy `n` of `template` with type arguments `args`. Calls in it to other
/// reserved functions are remapped to those functions with `args`
/// substituted, reserving them as needed.
fn copy_of(template: &HFn, args: &[Ty], n: usize, base: usize, instances: &mut Instances, impls: &Impls) -> HFn {
    let binding: Vec<Option<Ty>> = args.iter().cloned().map(Some).collect();
    let mut f = template.clone();
    f.name = format!("{}__t{n}", template.name);
    f.locals.iter_mut().for_each(|l| {
        l.value |= matches!(l.ty, Ty::Param(_));
        l.ty = subst(&l.ty, &binding);
    });
    f.ret = subst(&f.ret, &binding);
    if let Some(errs) = &mut f.errs {
        *errs = subst_errors(errs, &binding);
    }
    walk_block(&mut f.body, &mut |node| {
        let NodeMut::Expr(e) = node else { return };
        e.ty = subst(&e.ty, &binding);
        if let HExprKind::Call(idx, args) = &mut e.kind {
            if *idx >= base {
                let (inner, inner_args) = instances.keys[*idx - base].clone();
                let concrete: Vec<Ty> = inner_args.iter().map(|t| subst(t, &binding)).collect();
                *idx = match inner {
                    Target::Fn(_) => instances.id(base, inner, concrete),
                    // The type's conformance was checked where it was bound.
                    Target::Method { iface, method } => match impls.get(&(iface, method, concrete[0].clone())) {
                        Some(&f) => f,
                        // An operator on numbers is the machine's (ADR 0120).
                        None => {
                            let op = crate::operator::Op::of_id(iface).expect("conformance checked where bound");
                            e.kind = op.on_numbers(&concrete[0], std::mem::take(args));
                            return;
                        }
                    },
                };
            }
        }
    });
    f
}

/// Replaces each generic type with its type arguments, like `Page[int]`,
/// by a compiled copy of the type, added to `types` the first time it's
/// used. Templates stay as they are, marked, and are never compiled.
pub(crate) fn concrete_types(fns: &mut [HFn], types: &mut Vec<HType>) -> Result<(), usize> {
    let mut c = Concrete { types, ids: HashMap::new(), pending: Vec::new(), parts: crate::types::PROGRAM_TYPE_PARTS, refused: None };
    for id in 0..c.types.len() {
        if c.types[id].template {
            continue;
        }
        for tag in 0..c.types[id].variants.len() {
            for fi in 0..c.types[id].variants[tag].fields.len() {
                let t = c.ty(&c.types[id].variants[tag].fields[fi].1.clone());
                c.types[id].variants[tag].fields[fi].1 = t;
            }
        }
    }
    for f in fns.iter_mut() {
        for l in &mut f.locals {
            l.ty = c.ty(&l.ty);
        }
        f.ret = c.ty(&f.ret);
        if let Some(errs) = &mut f.errs {
            errs.iter_mut().for_each(|e| *e = c.ty(e));
        }
        walk_block(&mut f.body, &mut |node| {
            if let NodeMut::Expr(e) = node {
                e.ty = c.ty(&e.ty);
            }
        });
    }
    // Each copy's fields, which may need more copies; a list, not
    // recursion, so a long chain of generic types can't exhaust the stack.
    while let Some((id, template, args)) = c.pending.pop() {
        if c.refused.is_some() {
            break;
        }
        let t = c.types[template].clone();
        let binding: Vec<Option<Ty>> = args.into_iter().map(Some).collect();
        let copy_c = c.types[id].c.clone();
        let variants = t.variants.iter().map(|v| HVariant {
            name: v.name.clone(),
            // Variant names are C symbols, so each copy needs its own.
            c: format!("{copy_c}_{}", v.c),
            fields: v.fields.iter().map(|(n, ty)| (n.clone(), c.ty(&subst(ty, &binding)))).collect(),
        }).collect();
        c.types[id].variants = variants;
    }
    c.refused.map_or(Ok(()), Err)
}

/// The most copies of generic types one program may need; each is a C
/// struct of its own.
pub(crate) const TYPE_COPIES_LIMIT: usize = 10_000;

struct Concrete<'a> {
    types: &'a mut Vec<HType>,
    ids: HashMap<(usize, Vec<Ty>), usize>,
    /// Copies whose fields are still to be built: id, template, arguments.
    pending: Vec<(usize, usize, Vec<Ty>)>,
    /// The parts the copies' type arguments may still have together.
    parts: usize,
    /// The template whose copies went past `TYPE_COPIES_LIMIT` or the
    /// program's type parts; nothing more is copied.
    refused: Option<usize>,
}

impl Concrete<'_> {
    fn ty(&mut self, t: &Ty) -> Ty {
        let mut s = |t: &Ty| self.ty(t);
        match t {
            Ty::Record(r) | Ty::Sum(r) if !r.args.is_empty() => {
                let args: Vec<Ty> = r.args.iter().map(&mut s).collect();
                let id = self.instance(r.id, args);
                let h = &self.types[id];
                let r = TyRef { id, name: h.name.clone(), c: h.c.clone(), drop: h.drop, args: Vec::new() };
                if h.sum { Ty::Sum(r) } else { Ty::Record(r) }
            }
            Ty::Array(x) => Ty::Array(Box::new(s(x))),
            Ty::Opt(x) => Ty::Opt(Box::new(s(x))),
            Ty::Block(x) => Ty::Block(Box::new(s(x))),
            Ty::Map(k, v) => Ty::Map(Box::new(s(k)), Box::new(s(v))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(s).collect()),
            Ty::Errs(ts) => Ty::Errs(ts.iter().map(s).collect()),
            Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(&mut s).collect(), Box::new(s(r))),
            Ty::Fail(ok, es) => Ty::Fail(Box::new(s(ok)), es.iter().map(s).collect()),
            other => other.clone(),
        }
    }

    /// The copy of type `template` for `args`, which hold no generic types.
    /// It's recorded before its fields are built, so a field can hold it;
    /// they are built from `pending`. Once refused, the template itself
    /// stands in for every new copy: the program is not emitted.
    fn instance(&mut self, template: usize, args: Vec<Ty>) -> usize {
        if self.refused.is_some() {
            return template;
        }
        let key = (template, args);
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let mut parts = self.parts;
        if self.ids.len() >= TYPE_COPIES_LIMIT || !key.1.iter().all(|a| crate::types::count_type(a, &mut parts)) {
            self.refused = Some(template);
            return template;
        }
        self.parts = parts;
        let id = self.types.len();
        let t = &self.types[template];
        let args = key.1.clone();
        // Printed as it's built, `Page(items: …)`; the C name tells copies apart.
        let secret = t.secret || args.iter().any(|a| a.is_secret(self.types));
        let drop = t.drop || secret || args.iter().any(Ty::needs_drop);
        let c = format!("{}__t{id}", t.c);
        let copy = HType { name: t.name.clone(), c, sum: t.sum, variants: Vec::new(), drop, secret, opaque: t.opaque, function: t.function, entries: t.entries.clone(), template: false, copy_of: Some(template), args: args.clone(), layout: None, show: t.show.clone(), ordered: t.ordered };
        self.types.push(copy);
        self.ids.insert(key, id);
        self.pending.push((id, template, args));
        id
    }
}

/// Whether `t` uses type parameter `index`.
pub(crate) fn mentions(t: &Ty, index: usize) -> bool {
    match t {
        Ty::Param(p) => p.index == index,
        Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => mentions(x, index),
        Ty::Map(k, v) => mentions(k, index) || mentions(v, index),
        Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(|t| mentions(t, index)),
        Ty::Fn(ps, r) => ps.iter().any(|t| mentions(t, index)) || mentions(r, index),
        Ty::Fail(ok, es) => mentions(ok, index) || es.iter().any(|t| mentions(t, index)),
        Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(|t| mentions(t, index)),
        _ => false,
    }
}

/// A generic type's arguments as a binding for its fields' types.
pub(crate) fn bind_args(args: &[Ty]) -> Vec<Option<Ty>> {
    args.iter().cloned().map(Some).collect()
}
