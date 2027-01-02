//! Compiling functions that take functions (ADR 0007, point 5).
//!
//! A function with a parameter of function type is never compiled as is.
//! Each call to it that passes functions gets a copy of it made for those
//! functions: in the copy, calling the parameter is the function's body in
//! place, and the variables the function reads from where it was written
//! are passed to the copy as extra parameters. Calls passing equal
//! functions share a copy, so recursion that passes its parameter on
//! reuses the copy it is in.

use std::collections::HashMap;

use crate::hir::*;
use crate::visit::by_mut::{walk_block, walk_expr, NodeMut};
use crate::visit::by_ref;

/// A function argument made independent of the function it came from: the
/// locals it reads from outside are numbered `0..reads`, and the ones it
/// declares follow.
#[derive(Clone)]
pub(crate) struct Bound {
    pub(crate) lambda: HLambda,
    pub(crate) locals: Vec<Local>,
    pub(crate) reads: usize,
    /// Equal for equal functions: what a copy is made for.
    pub(crate) key: String,
}

/// What a parameter of function type is in the copy being compiled: the
/// function, and the parameters holding what it reads.
type Env = HashMap<LocalId, (Bound, Vec<LocalId>)>;

/// How deep copies can nest before the pass decides they never end.
const MAX_DEPTH: usize = 64;

/// The most text the copies may have together, as `hir_text` writes it: a
/// copy counts its function's text, a call that passes functions counts
/// theirs, and calling a parameter counts the text put in its place. The
/// largest program in this repository has 165 KB.
const COPY_TEXT: usize = 16 << 20;

/// Why `run` built no program: the copies of the function numbered never
/// end, or have more than `COPY_TEXT` together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    Endless(usize),
    TooLarge(usize),
}

impl Refused {
    /// The function to report it at.
    pub(crate) fn function(self) -> usize {
        match self {
            Refused::Endless(i) | Refused::TooLarge(i) => i,
        }
    }

    /// What the checker says at that function, called `name`, and its help.
    pub(crate) fn says(self, name: &str) -> (String, &'static str) {
        match self {
            Refused::Endless(_) => (endless(name), ENDLESS_HELP),
            Refused::TooLarge(_) => (
                format!("the copies of `{name}` and of what it calls, made for the functions they are given, are too large together"),
                "pass the function parameter on unchanged, or call it in fewer places",
            ),
        }
    }
}

/// What the checker says at a function whose copies never end.
pub(crate) fn endless(name: &str) -> String {
    format!("specializing `{name}` never ends: each call passes it a new function")
}

pub(crate) const ENDLESS_HELP: &str = "pass the function parameter on unchanged";

/// The program with every call that passes functions pointed at a copy
/// made for them.
pub(crate) fn run(fns: Vec<HFn>) -> Result<Vec<HFn>, Refused> {
    let mut prefix = String::from("fctask");
    while fns.iter().any(|f| f.name.starts_with(&prefix)) {
        prefix.push('x');
    }
    let mut s = Spec { fns, copies: HashMap::new(), count: HashMap::new(), depth: 0, text: 0, texts: HashMap::new(), tasks: HashMap::new(), prefix };
    for i in 0..s.fns.len() {
        if !s.fns[i].is_generic() {
            s.compile(i, &Env::new())?;
        }
    }
    // Stable numeric labels for unchanged keys, even when other copies are
    // inserted. Resolve collisions deterministically within each template.
    // Exact keys still determine specialization equality.
    let mut copies: Vec<_> = s.copies.into_iter().collect();
    copies.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut used = std::collections::HashSet::new();
    for ((template, key), index) in copies {
        let instance = reserve_label(&mut used, template, instance_label(&key));
        s.fns[index].instance = instance;
    }
    Ok(s.fns)
}

// Fixed FNV-1a, independent of randomized HashMap state. Use 32 bits so
// labels agree on 32- and 64-bit hosts. Zero is reserved for templates.
fn instance_label(key: &str) -> usize {
    let mut h = 2166136261u32;
    for b in key.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16777619);
    }
    h.max(1) as usize
}

fn reserve_label(used: &mut std::collections::HashSet<(usize, usize)>, template: usize, mut label: usize) -> usize {
    while !used.insert((template, label)) {
        label = if label == u32::MAX as usize { 1 } else { label + 1 };
    }
    label
}

struct Spec {
    fns: Vec<HFn>,
    /// (function, keys of its function arguments) -> the copy's index.
    copies: HashMap<(usize, String), usize>,
    /// Copies made of each function so far, to number them.
    count: HashMap<usize, usize>,
    depth: usize,
    /// The text of the copies so far, and of each function copied.
    text: usize,
    texts: HashMap<usize, usize>,
    /// Functions lifted from lambdas that std.http runs as tasks, by the
    /// lambda's key.
    tasks: HashMap<String, usize>,
    /// A prefix no function's name starts with, for the lifted ones.
    prefix: String,
}

impl Spec {
    /// Rewrites the body of function `i`, where `env` gives its function
    /// parameters.
    fn compile(&mut self, i: usize, env: &Env) -> Result<(), Refused> {
        let mut body = std::mem::take(&mut self.fns[i].body);
        // The calls std.http runs as tasks (`task_call`, ADR 0107 C2).
        let mut tasks = std::collections::HashSet::new();
        by_ref::walk_block(&body, &mut |n| {
            if let by_ref::Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::TaskCall, args), .. }) = n {
                tasks.insert(&args[0] as *const HExpr);
            }
        });
        let mut failed = None;
        walk_block(&mut body, &mut |n| {
            if let (NodeMut::Expr(e), None) = (n, failed) {
                let task = tasks.contains(&(&*e as *const HExpr));
                if let Err(f) = self.rewrite(i, env, e, task) {
                    failed = Some(f);
                }
            }
        });
        self.fns[i].body = body;
        failed.map_or(Ok(()), Err)
    }

    /// `task` says `e` is the call a `task_call` runs as a task.
    fn rewrite(&mut self, i: usize, env: &Env, e: &mut HExpr, task: bool) -> Result<(), Refused> {
        match &mut e.kind {
            HExprKind::CallParam(f, args) => {
                let (b, reads) = &env[f];
                self.count_text(b.key.len()).map_err(|()| Refused::TooLarge(i))?;
                let args = std::mem::take(args);
                e.kind = match task.then(|| self.lift(b)).flatten() {
                    Some(lifted) => {
                        let mut all = args;
                        all.extend(reads.iter().map(|&r| HExpr { kind: HExprKind::Local(r), ty: self.fns[i].locals[r].ty.clone() }));
                        HExprKind::Call(lifted, all)
                    }
                    None => self.inline(i, b, reads, args),
                };
            }
            HExprKind::Call(callee, args) if self.fns[*callee].is_generic() => {
                let callee = *callee;
                let mut plain = Vec::new();
                let mut bounds = Vec::new();
                for a in std::mem::take(args) {
                    match a.kind {
                        HExprKind::Lambda(l) => bounds.push(bind(&l, &self.fns[i].locals)),
                        HExprKind::Local(f) if a.ty.is_specialized_fn() => bounds.push(env[&f].clone()),
                        _ => plain.push(a),
                    }
                }
                let copy = self.copy(callee, &bounds)?;
                for (_, reads) in &bounds {
                    plain.extend(reads.iter().map(|&r| HExpr { kind: HExprKind::Local(r), ty: self.fns[i].locals[r].ty.clone() }));
                }
                e.kind = HExprKind::Call(copy, plain);
            }
            _ => {}
        }
        Ok(())
    }

    /// The copy of `callee` for these function arguments, made if needed.
    fn copy(&mut self, callee: usize, bounds: &[(Bound, Vec<LocalId>)]) -> Result<usize, Refused> {
        let key = (callee, bounds.iter().map(|(b, _)| b.key.as_str()).collect::<Vec<_>>().join("\n"));
        // Counted for a copy that is there too: looking it up reads it all.
        self.count_text(key.1.len()).map_err(|()| Refused::TooLarge(callee))?;
        if let Some(&c) = self.copies.get(&key) {
            return Ok(c);
        }
        if self.depth == MAX_DEPTH {
            return Err(Refused::Endless(callee));
        }
        let own = match self.texts.get(&callee) {
            Some(&n) => n,
            None => {
                let mut text = String::new();
                crate::hir_text::fn_lines(&mut text, "", &self.fns[callee], &crate::hir_text::Calls::default());
                self.texts.insert(callee, text.len());
                text.len()
            }
        };
        self.count_text(own).map_err(|()| Refused::TooLarge(callee))?;
        let mut f = self.fns[callee].clone();
        let n = self.count.entry(callee).or_insert(0);
        *n += 1;
        f.instance = *n;
        let mut env = Env::new();
        let mut params = Vec::new();
        let mut extra: Vec<LocalId> = Vec::new();
        let mut next = bounds.iter();
        for &p in &f.params {
            if !f.locals[p].ty.is_specialized_fn() {
                params.push(p);
                continue;
            }
            let (b, _) = next.next().expect("one function argument per function parameter");
            let reads: Vec<LocalId> = b.locals[..b.reads]
                .iter()
                .map(|l| {
                    f.locals.push(Local { kind: LocalKind::Param, mutable: false, ..l.clone() });
                    f.locals.len() - 1
                })
                .collect();
            extra.extend(&reads);
            env.insert(p, (b.clone(), reads));
        }
        params.extend(extra);
        f.params = params;
        let c = self.fns.len();
        self.fns.push(f);
        self.copies.insert(key, c);
        self.depth += 1;
        let done = self.compile(c, &env);
        self.depth -= 1;
        // Reported at the call it started from, not deep in the copies.
        done.map(|()| c).map_err(|e| match e {
            Refused::TooLarge(_) => Refused::TooLarge(callee),
            e => e,
        })
    }

    /// Counts `n` more bytes of text. Err when there are too many.
    fn count_text(&mut self, n: usize) -> Result<(), ()> {
        self.text += n;
        if self.text > COPY_TEXT { Err(()) } else { Ok(()) }
    }

    /// `b` as a function of its parameters and then what it reads, for a
    /// `task_call` of it: inlined into the server loop, the calls in its
    /// body's arguments would run in the loop, not in the task, and a
    /// sleep among them would stop the loop. None when `b` is one call
    /// whose arguments call nothing, which runs as the task by itself, or
    /// when it fails or reads a function parameter, as no task does.
    fn lift(&mut self, b: &Bound) -> Option<usize> {
        if crate::task_dispatch::only_calls(&b.lambda.body)
            || matches!(b.lambda.body.ty, Ty::Fail(..))
            || b.locals.iter().any(|l| l.ty.is_specialized_fn()) {
            return None;
        }
        if let Some(&f) = self.tasks.get(&b.key) {
            return Some(f);
        }
        let mut locals = b.locals.clone();
        let params: Vec<LocalId> = b.lambda.params.iter().copied().chain(0..b.reads).collect();
        for &p in &params {
            locals[p].kind = LocalKind::Param;
        }
        // The task gets a copy of each value it reads: a `mut` parameter
        // read is the caller's variable, which a parked task can outlive.
        for l in &mut locals[..b.reads] {
            l.mutable = false;
            l.by_ref = false;
        }
        let body = b.lambda.body.clone();
        let ret = body.ty.clone();
        // Where the lambda is written, for a panic in it.
        let body = HExpr { ty: ret.clone(), kind: HExprKind::Inline { binds: Vec::new(), body: Box::new(body), at: b.lambda.at } };
        let stmt = if ret == Ty::Unit { HStmtKind::Expr(body) } else { HStmtKind::Return(Some(body)) };
        let name = format!("{}{}", self.prefix, self.tasks.len());
        self.fns.push(HFn { site: None, name, instance: 0, params, ret, errs: None, locals,
            body: HBlock { stmts: vec![HStmt { kind: stmt, line: 0 }], end_line: 0 }, line: 0 });
        self.tasks.insert(b.key.clone(), self.fns.len() - 1);
        Some(self.fns.len() - 1)
    }

    /// Bound `b`'s body in function `i`, for a call with `args`: its own
    /// locals become new locals of `i`, and what it reads is `reads`.
    fn inline(&mut self, i: usize, b: &Bound, reads: &[LocalId], args: Vec<HExpr>) -> HExprKind {
        let locals = &mut self.fns[i].locals;
        let base = locals.len();
        locals.extend(b.locals[b.reads..].iter().cloned());
        let map = |x: LocalId| if x < b.reads { reads[x] } else { base + x - b.reads };
        let mut body = b.lambda.body.clone();
        remap(&mut body, &map);
        let binds = b.lambda.params.iter().map(|&p| map(p)).zip(args).collect();
        HExprKind::Inline { binds, body: Box::new(body), at: b.lambda.at }
    }
}

/// `l`, a lambda in a function with `locals`, as a Bound, with the locals
/// it reads from outside.
pub(crate) fn bind(l: &HLambda, locals: &[Local]) -> (Bound, Vec<LocalId>) {
    let mut own = l.params.clone();
    let mut used: Vec<LocalId> = Vec::new();
    by_ref::walk_expr(&l.body, &mut |n| match n {
        by_ref::Node::Expr(x) => match &x.kind {
            HExprKind::Local(id) => used.push(*id),
            HExprKind::Catch { bind: Some(b), .. } => own.push(*b),
            HExprKind::Match { arms, .. } => arms.iter().for_each(|a| pat_binds(&a.pat, &mut own)),
            HExprKind::Inline { binds, .. } => own.extend(binds.iter().map(|(id, _)| *id)),
            HExprKind::Lambda(m) | HExprKind::MakeFn(m, _) | HExprKind::Each { lambda: m, .. } => own.extend(&m.params),
            _ => {}
        },
        by_ref::Node::Stmt(s) => match &s.kind {
            HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. } => own.push(*local),
            HStmtKind::ForRange { var: Some(v), .. } | HStmtKind::ForArray { var: Some(v), .. } => own.push(*v),
            _ => {}
        },
    });
    own.sort_unstable();
    own.dedup();
    let mut reads: Vec<LocalId> = Vec::new();
    for x in used {
        if !own.contains(&x) && !reads.contains(&x) {
            reads.push(x);
        }
    }
    let k = reads.len();
    let map = |x: LocalId| match reads.iter().position(|&r| r == x) {
        Some(p) => p,
        None => k + own.binary_search(&x).expect("a lambda's local is read or its own"),
    };
    let mut lambda = l.clone();
    remap(&mut lambda.body, &map);
    lambda.params = lambda.params.iter().map(|&p| map(p)).collect();
    let mine: Vec<Local> = reads.iter().chain(&own).map(|&x| locals[x].clone()).collect();
    let key = crate::hir_text::lambda_key(&lambda, &mine);
    (Bound { lambda, locals: mine, reads: k, key }, reads)
}

fn pat_binds(p: &HPat, out: &mut Vec<LocalId>) {
    match p {
        HPat::Bind(id) => out.push(*id),
        HPat::Variant { fields, .. } => fields.iter().for_each(|(_, q)| pat_binds(q, out)),
        HPat::Or(ps) => ps.iter().for_each(|q| pat_binds(q, out)),
        HPat::Some(q) | HPat::Member(_, q) => pat_binds(q, out),
        HPat::Wild | HPat::Int(_) | HPat::Range { .. } | HPat::Bool(_) | HPat::Str(_) | HPat::None => {}
    }
}

/// Renumbers every local `e` mentions.
pub(crate) fn remap(e: &mut HExpr, map: &dyn Fn(LocalId) -> LocalId) {
    walk_expr(e, &mut |n| match n {
        NodeMut::Expr(x) => match &mut x.kind {
            HExprKind::Local(id) | HExprKind::CallParam(id, _) => *id = map(*id),
            HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _) | HExprKind::Remove(p, _)
            | HExprKind::WriteBytes { place: p, .. } => p.local = map(p.local),
            HExprKind::Catch { bind: Some(b), .. } => *b = map(*b),
            HExprKind::Match { arms, .. } => arms.iter_mut().for_each(|a| remap_pat(&mut a.pat, map)),
            HExprKind::Inline { binds, .. } => binds.iter_mut().for_each(|(id, _)| *id = map(*id)),
            HExprKind::Lambda(l) | HExprKind::MakeFn(l, _) | HExprKind::Each { lambda: l, .. } => l.params.iter_mut().for_each(|p| *p = map(*p)),
            _ => {}
        },
        NodeMut::Stmt(s) => match &mut s.kind {
            HStmtKind::Let { local, .. } | HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. } | HStmtKind::IfLet { local, .. } => *local = map(*local),
            HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } => place.local = map(place.local),
            HStmtKind::ForRange { var: Some(v), .. } | HStmtKind::ForArray { var: Some(v), .. } => *v = map(*v),
            _ => {}
        },
    });
}

fn remap_pat(p: &mut HPat, map: &dyn Fn(LocalId) -> LocalId) {
    match p {
        HPat::Bind(id) => *id = map(*id),
        HPat::Variant { fields, .. } => fields.iter_mut().for_each(|(_, q)| remap_pat(q, map)),
        HPat::Or(ps) => ps.iter_mut().for_each(|q| remap_pat(q, map)),
        HPat::Some(q) | HPat::Member(_, q) => remap_pat(q, map),
        HPat::Wild | HPat::Int(_) | HPat::Range { .. } | HPat::Bool(_) | HPat::Str(_) | HPat::None => {}
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn the_copies_text_is_bounded() {
        let mut s = Spec { fns: Vec::new(), copies: HashMap::new(), count: HashMap::new(), depth: 0, text: 0, texts: HashMap::new(),
            tasks: HashMap::new(), prefix: String::new() };
        assert_eq!(s.count_text(COPY_TEXT), Ok(()));
        assert_eq!(s.count_text(1), Err(()));
        // A call that shares a copy counts what it passes.
        s.text = 0;
        s.copies.insert((0, "key".into()), 5);
        let body = HExpr { kind: HExprKind::None, ty: Ty::Unit };
        let bound = Bound { lambda: HLambda { params: Vec::new(), body, at: At::NONE }, locals: Vec::new(), reads: 0, key: "key".into() };
        assert_eq!(s.copy(0, &[(bound, Vec::new())]), Ok(5));
        assert_eq!(s.text, 3);
        assert!(Refused::TooLarge(0).says("f").0.contains("too large together"));
    }

    #[test]
    fn collision_resolution_wraps_and_is_template_local() {
        let mut used = std::collections::HashSet::new();
        let max = u32::MAX as usize;
        assert_eq!(reserve_label(&mut used, 0, max), max);
        assert_eq!(reserve_label(&mut used, 0, max), 1);
        assert_eq!(reserve_label(&mut used, 0, max), 2);
        assert_eq!(reserve_label(&mut used, 1, max), max);
    }

    #[test]
    fn noncolliding_insertion_preserves_labels() {
        let mut used = std::collections::HashSet::new();
        let a = instance_label("a");
        let b = instance_label("b");
        assert_ne!(a, b);
        assert_eq!(reserve_label(&mut used, 0, b), b);
        assert_eq!(reserve_label(&mut used, 0, a), a);
    }
}
