//! Function values (ADR 0008), lowered to sum types before code generation.
//!
//! Each function type a program uses as a value becomes a sum type whose
//! variants are the lambdas and named functions it turns into that type,
//! each holding the values it reads from where it was written. Making a
//! value constructs its variant. Calling one calls a dispatch function
//! made per type, which matches on the variant and runs that lambda's body
//! in place. Code generation sees only sum types, matches and calls.

use std::collections::HashMap;

use crate::hir::*;
use crate::specialize::{bind, remap, Bound};
use crate::types::held_by_value;
use crate::visit::by_mut::{walk_block, NodeMut};

/// A function value this slice can't lower, at the lambda that made it.
pub(crate) struct Refused {
    pub site: FnSite,
    pub message: String,
    pub help: String,
}

/// One function type in use as a value.
struct FnType {
    ty: Ty,
    /// The distinct functions made into it, by key, and where each was
    /// first written.
    variants: Vec<(Bound, FnSite)>,
    keys: HashMap<String, usize>,
}

/// Lowers every function value in `prog`. Generic templates are left as
/// they are: only their specialized copies are compiled.
pub(crate) fn run(prog: &mut HProgram) -> Result<(), Vec<Refused>> {
    let live: Vec<usize> = (0..prog.fns.len()).filter(|&i| !prog.fns[i].is_generic()).collect();
    let mut found: Vec<Ty> = Vec::new();
    for t in prog.types.iter().filter(|t| !t.template) {
        for (_, ty) in t.variants.iter().flat_map(|v| &v.fields) {
            collect(ty, &mut found);
        }
    }
    for &i in &live {
        // Not every local: a specialized copy keeps the function parameter
        // it replaced, unused. Every local in use is in an expression.
        let f = &prog.fns[i];
        f.params.iter().for_each(|&p| collect(&f.locals[p].ty, &mut found));
        collect(&f.ret, &mut found);
        let mut tys = Vec::new();
        crate::visit::by_ref::walk_block(&f.body, &mut |n| {
            if let crate::visit::by_ref::Node::Expr(e) = n {
                tys.push(e.ty.clone());
            }
        });
        tys.iter().for_each(|t| collect(t, &mut found));
    }
    if found.is_empty() {
        return Ok(());
    }
    let first_type = prog.types.len();
    let first_fn = prog.fns.len();
    let index: HashMap<Ty, usize> = found.iter().enumerate().map(|(k, t)| (t.clone(), k)).collect();
    let refs: Vec<TyRef> = found.iter().enumerate()
        .map(|(k, t)| TyRef { id: first_type + k, name: t.name(), c: format!("fcfn{k}"), drop: true, args: Vec::new() })
        .collect();
    // Lowercase type names can't meet a user type's, which start uppercase.
    // A function's can, so the dispatch functions take a prefix no
    // function of the program starts with.
    let mut prefix = String::from("fcfn");
    while prog.fns.iter().any(|f| f.name.starts_with(&prefix)) {
        prefix.push('x');
    }
    let mut types: Vec<FnType> = found.iter().map(|t| FnType { ty: t.clone(), variants: Vec::new(), keys: HashMap::new() }).collect();

    // Making a value constructs its variant; calling one calls its type's
    // dispatch function. Inner lambdas are lowered before the ones holding
    // them, so a lambda's body is final when it is bound.
    for &i in &live {
        let mut body = std::mem::take(&mut prog.fns[i].body);
        let locals = prog.fns[i].locals.clone();
        walk_block(&mut body, &mut |n| {
            let NodeMut::Expr(e) = n else { return };
            match &mut e.kind {
                HExprKind::MakeFn(l, site) => {
                    let k = index[&e.ty];
                    if let Some(f) = forwards(l, first_fn + k, &locals, &e.ty) {
                        e.kind = HExprKind::Local(f);
                        return;
                    }
                    let (b, reads) = bind(l, &locals);
                    let t = &mut types[k];
                    let tag = *t.keys.entry(b.key.clone()).or_insert_with(|| {
                        t.variants.push((b, *site));
                        t.variants.len() - 1
                    });
                    let fields = reads.iter().enumerate()
                        .map(|(n, &r)| (n, HExpr { kind: HExprKind::Local(r), ty: locals[r].ty.clone() }))
                        .collect();
                    e.kind = HExprKind::Variant { tag, fields };
                }
                HExprKind::CallFn(callee, args) => {
                    let k = index[&callee.ty];
                    let mut all = vec![std::mem::replace(&mut **callee, HExpr { kind: HExprKind::Int(0), ty: Ty::Int })];
                    all.append(args);
                    e.kind = HExprKind::Call(first_fn + k, all);
                }
                _ => {}
            }
        });
        prog.fns[i].body = body;
    }

    for (k, t) in types.iter().enumerate() {
        let ty = sum_type(k, t, &prog.types);
        prog.types.push(ty);
        prog.fns.push(dispatch(&format!("{prefix}_call{k}"), t, None));
    }
    // After every dispatch function, which keep their indices.
    for (k, t) in types.iter().enumerate() {
        if t.variants.len() >= ENTRY_VARIANTS {
            let first = prog.fns.len();
            prog.fns.extend((0..t.variants.len()).map(|tag| dispatch(&format!("{prefix}_call{k}_v{tag}"), t, Some(tag))));
            prog.types[first_type + k].entries = Some(Entries { dispatch: first_fn + k, fns: (first..prog.fns.len()).collect() });
        }
    }
    let lower_ty = |t: &Ty| lower(t, &index, &refs);
    for t in prog.types.iter_mut().filter(|t| !t.template) {
        for (_, ty) in t.variants.iter_mut().flat_map(|v| &mut v.fields) {
            *ty = lower_ty(ty);
        }
    }
    // Propagate `secret` (and `drop`) through lowered function-value fields to
    // nested closures and records/sums holding closures that capture a Secret.
    loop {
        let mut changed = false;
        for i in 0..prog.types.len() {
            if prog.types[i].template || prog.types[i].secret {
                continue;
            }
            if prog.types[i].variants.iter().flat_map(|v| &v.fields).any(|(_, ty)| ty.is_secret(&prog.types)) {
                prog.types[i].secret = true;
                prog.types[i].drop = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for i in live.iter().copied().chain(first_fn..prog.fns.len()) {
        let f = &mut prog.fns[i];
        f.locals.iter_mut().for_each(|l| l.ty = lower_ty(&l.ty));
        f.ret = lower_ty(&f.ret);
        if let Some(errs) = &mut f.errs {
            errs.iter_mut().for_each(|e| *e = lower_ty(e));
        }
        walk_block(&mut f.body, &mut |n| {
            if let NodeMut::Expr(e) = n {
                e.ty = lower_ty(&e.ty);
            }
        });
    }
    crate::task_dispatch::run(prog, first_fn);
    let refused = refusals(prog, &types, first_type);
    if refused.is_empty() { Ok(()) } else { Err(refused) }
}

/// The value a lambda only passes its arguments on to, `x => f(x)` with
/// `f` of the lambda's own type, which is used as it is: a function
/// parameter that is stored is passed this way. `dispatch` is the type's
/// dispatch function, which calls through `f` have already become.
fn forwards(l: &HLambda, dispatch: usize, locals: &[Local], ty: &Ty) -> Option<LocalId> {
    let mut alias: HashMap<LocalId, LocalId> = l.params.iter().map(|&p| (p, p)).collect();
    let mut body = &l.body;
    loop {
        match &body.kind {
            HExprKind::Inline { binds, body: inner, .. } => {
                for (id, x) in binds {
                    let HExprKind::Local(src) = x.kind else { return None };
                    alias.insert(*id, *alias.get(&src)?);
                }
                body = inner;
            }
            // `x => f(x)?` with `f` failing as the lambda's type does.
            HExprKind::Try(inner) => body = inner,
            HExprKind::Call(target, args) if *target == dispatch => {
                let (callee, args) = args.split_first()?;
                let HExprKind::Local(f) = callee.kind else { return None };
                let passed = args.iter().map(|a| match a.kind {
                    HExprKind::Local(id) => alias.get(&id).copied(),
                    _ => None,
                });
                let in_order = args.len() == l.params.len() && passed.zip(&l.params).all(|(a, p)| a == Some(*p));
                return (in_order && !alias.contains_key(&f) && &locals[f].ty == ty).then_some(f);
            }
            _ => return None,
        }
    }
}

/// Adds the function types inside `t`, and `t` itself if it is one, inner
/// ones first.
fn collect(t: &Ty, found: &mut Vec<Ty>) {
    match t {
        Ty::Fn(ps, r) => {
            ps.iter().for_each(|p| collect(p, found));
            collect(r, found);
            if !found.contains(t) {
                found.push(t.clone());
            }
        }
        Ty::Array(x) | Ty::Opt(x) => collect(x, found),
        Ty::Map(k, v) => {
            collect(k, found);
            collect(v, found);
        }
        Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().for_each(|t| collect(t, found)),
        Ty::Fail(ok, errs) => {
            collect(ok, found);
            errs.iter().for_each(|t| collect(t, found));
        }
        _ => {}
    }
}

/// `t` with every function type replaced by its sum type.
fn lower(t: &Ty, index: &HashMap<Ty, usize>, refs: &[TyRef]) -> Ty {
    let l = |t: &Ty| lower(t, index, refs);
    match t {
        Ty::Fn(..) => index.get(t).map_or_else(|| t.clone(), |&k| Ty::Sum(refs[k].clone())),
        Ty::Array(x) => Ty::Array(Box::new(l(x))),
        Ty::Opt(x) => Ty::Opt(Box::new(l(x))),
        Ty::Map(k, v) => Ty::Map(Box::new(l(k)), Box::new(l(v))),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(l).collect()),
        Ty::Errs(ts) => Ty::Errs(ts.iter().map(l).collect()),
        Ty::Fail(ok, errs) => Ty::Fail(Box::new(l(ok)), errs.iter().map(l).collect()),
        other => other.clone(),
    }
}

/// The sum type for function type `k`: one variant per function, holding
/// what it reads. A type nothing is ever made into gets one variant that
/// is never built, since C has no empty unions.
fn sum_type(k: usize, t: &FnType, known_types: &[HType]) -> HType {
    let name = t.ty.name();
    let mut variants: Vec<HVariant> = t.variants.iter().enumerate().map(|(tag, (b, _))| HVariant {
        name: name.clone(),
        c: format!("fcfn{k}_v{tag}"),
        fields: b.locals[..b.reads].iter().enumerate().map(|(n, l)| (format!("c{n}"), l.ty.clone())).collect(),
    }).collect();
    if variants.is_empty() {
        variants.push(HVariant { name: name.clone(), c: format!("fcfn{k}_unused"), fields: Vec::new() });
    }
    let secret = variants.iter().any(|v| v.fields.iter().any(|(_, ty)| ty.is_secret(known_types)));
    HType { name, c: format!("fcfn{k}"), sum: true, variants, drop: true, secret, opaque: true, function: true, entries: None, template: false, copy_of: None, args: Vec::new(), layout: None, show: None, ordered: false }
}

/// Whether `f` is a dispatch function: its first parameter is a lowered
/// function value.
pub fn is_dispatch(prog: &HProgram, f: &HFn) -> bool {
    f.params.first().is_some_and(|&p| matches!(&f.locals[p].ty, Ty::Sum(r) if prog.types[r.id].function))
}

/// The fewest variants for which a type gets entry functions
/// (`HType::entries`): where GCC and Clang start compiling a `switch` as a
/// jump table. A call through one then reads the value, then the table,
/// then jumps; through a stored entry it reads the value and calls, one
/// dependent load fewer, which is what an unpredictable call waits on
/// (`bench/function_values`). With fewer variants the `switch` is a few
/// compares the C compiler can also lift out of a loop.
pub const ENTRY_VARIANTS: usize = 5;

/// `name(f, args…)`: matches on which function `f` is and runs its body,
/// with what it reads bound from the variant's fields. With `only`, the
/// entry function of that variant: its body alone, for an `f` known to be
/// that variant.
fn dispatch(name: &str, t: &FnType, only: Option<usize>) -> HFn {
    let Ty::Fn(ps, r) = &t.ty else { unreachable!("a function type") };
    // A failing function type's dispatch fails with its errors (ADR 0054);
    // each lambda's body gives the ok value and passes its errors on.
    let (r, errs) = match &**r {
        Ty::Fail(ok, errs) => (ok, Some(errs.clone())),
        _ => (r, None),
    };
    let mut locals = vec![Local { name: "f".into(), ty: t.ty.clone(), kind: LocalKind::Param, mutable: false, borrow: None, by_ref: false, value: false, site: None }];
    locals.extend(ps.iter().map(|p| Local { name: "arg".into(), ty: p.clone(), kind: LocalKind::Param, mutable: false, borrow: None, by_ref: false, value: false, site: None }));
    let params: Vec<LocalId> = (0..locals.len()).collect();
    let mut arms = Vec::new();
    for (tag, (b, _)) in t.variants.iter().enumerate().filter(|(tag, _)| only.is_none_or(|o| o == *tag)) {
        let captures: Vec<LocalId> = b.locals[..b.reads].iter().map(|l| {
            // A capture holds a copy of the value the lambda read: a `mut`
            // parameter it read is the value, not the caller's variable.
            locals.push(Local { kind: LocalKind::Pattern, mutable: false, by_ref: false, ..l.clone() });
            locals.len() - 1
        }).collect();
        let base = locals.len();
        locals.extend(b.locals[b.reads..].iter().cloned());
        let map = |x: LocalId| if x < b.reads { captures[x] } else { base + x - b.reads };
        let mut body = b.lambda.body.clone();
        remap(&mut body, &map);
        let binds = b.lambda.params.iter().zip(1..).map(|(&p, a)| (map(p), HExpr { kind: HExprKind::Local(a), ty: locals[a].ty.clone() })).collect();
        arms.push(HArm {
            pat: HPat::Variant { tag, fields: captures.iter().enumerate().map(|(n, &c)| (n, HPat::Bind(c))).collect() },
            guard: None,
            body: HArmBody::Expr(HExpr { kind: HExprKind::Inline { binds, body: Box::new(body), at: b.lambda.at }, ty: (**r).clone() }),
        });
    }
    let scrut = HExpr { kind: HExprKind::Local(0), ty: t.ty.clone() };
    let result = match arms.pop() {
        // An entry of a variant that reads nothing needs no match.
        Some(HArm { pat: HPat::Variant { fields, .. }, body: HArmBody::Expr(body), .. }) if only.is_some() && fields.is_empty() => body,
        Some(arm) => {
            arms.push(arm);
            HExpr { kind: HExprKind::Match { scrut: Box::new(scrut), arms }, ty: (**r).clone() }
        }
        None => HExpr { kind: HExprKind::Match { scrut: Box::new(scrut), arms }, ty: (**r).clone() },
    };
    let stmt = if **r == Ty::Unit { HStmtKind::Expr(result) } else { HStmtKind::Return(Some(result)) };
    HFn { site: None,
        name: name.to_string(),
        instance: 0,
        params,
        ret: (**r).clone(),
        errs,
        locals,
        body: HBlock { stmts: vec![HStmt { kind: stmt, line: 0 }], end_line: 0 },
        line: 0,
    }
}

/// What ADR 0008 leaves for later: a function that holds a value of its
/// own type (point 6). Suspension (point 7) is refused where it is known,
/// by the experimental timer pipeline.
fn refusals(prog: &HProgram, types: &[FnType], first_type: usize) -> Vec<Refused> {
    let mut refused = Vec::new();
    for (k, t) in types.iter().enumerate() {
        let id = first_type + k;
        for (tag, (_, site)) in t.variants.iter().enumerate() {
            let fields = &prog.types[id].variants[tag].fields;
            if fields.iter().any(|(_, ty)| holds_by_value(prog, ty, id, &mut vec![false; prog.types.len()])) {
                refused.push(Refused {
                    site: *site,
                    message: format!("this function holds a value of its own type, {}", t.ty.name()),
                    help: "a function value that keeps another of its type isn't supported yet (ADR 0008, point 6)".into(),
                });
            }
        }
    }
    if refused.is_empty() {
        let sites: Vec<Vec<FnSite>> = types.iter().map(|t| t.variants.iter().map(|(_, s)| *s).collect()).collect();
        refused.extend(crate::slots::captured_too_much(prog, first_type, &sites).into_iter().map(|site| Refused {
            site,
            message: format!("this function value captures too much: {}", crate::slots::CAPTURES_TOO_LARGE),
            help: "capture an array of the values instead, or pass them as parameters".into(),
        }));
    }
    refused
}

/// Whether a value of type `t` holds type `target` inline.
fn holds_by_value(prog: &HProgram, t: &Ty, target: usize, seen: &mut Vec<bool>) -> bool {
    held_by_value(t).into_iter().any(|id| {
        if id == target {
            return true;
        }
        if seen[id] {
            return false;
        }
        seen[id] = true;
        prog.types[id].variants.iter().flat_map(|v| &v.fields).any(|(_, ty)| holds_by_value(prog, ty, target, seen))
    })
}
