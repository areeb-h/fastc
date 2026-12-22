//! std.par's work functions (ADR 0117, P0 and P1), after specialization:
//! each lambda a `par` call runs becomes a function of its own (its
//! parameters, then the values it captures), which the emitter calls from
//! the chunk function it writes for the call; and every function a worker
//! can reach is checked to be worker-safe (section 4).
//!
//! Through P3, a worker is worker-safe when, transitively, it
//! - only handles plain values: its parameters, results, errors and
//!   variables are integers, floats, booleans, bytes and records, tuples,
//!   optionals and sum types of them, except that a parameter (a captured
//!   value, or an argument passed down) may be an array of plain values,
//!   which it reads without touching its count;
//! - allocates nothing and changes no array;
//! - has no effects: no output, no std.log, no C call (std.math's
//!   functions excepted: libm is reentrant, `errno` per thread), no
//!   function value, no request task, no std.memory block;
//! - makes no nested `par` call, which would allocate.
//!
//! Panics, checked arithmetic and bounds checks are allowed: they are
//! failures, ordered by index (section 5).

use std::collections::HashMap;

use crate::hir::*;
use crate::specialize::bind;
use crate::visit::{by_mut, by_ref};

/// A program a worker can't run, at the `par` call.
pub(crate) struct Refused {
    pub site: FnSite,
    pub message: String,
    pub help: String,
}

/// Where a work function was lifted from.
struct Root {
    func: usize,
    site: FnSite,
    op: ParOp,
    /// The `par` call, numbered, and how many values the work function
    /// captures: its first locals.
    call: usize,
    reads: usize,
}

/// Lifts every work function and checks what workers reach.
pub(crate) fn run(prog: &mut HProgram) -> Result<(), Vec<Refused>> {
    let mut prefix = String::from("fcpar");
    while prog.fns.iter().any(|f| f.name.starts_with(&prefix)) {
        prefix.push('x');
    }
    let mut roots = Vec::new();
    let mut i = 0;
    // Lifted functions are visited too: a nested call is lifted, then refused.
    while i < prog.fns.len() {
        if !prog.fns[i].is_generic() {
            lift_in(prog, i, &prefix, &mut roots);
        }
        i += 1;
    }
    if roots.is_empty() {
        return Ok(());
    }
    // A call's environment holds its work functions' captures in place.
    let mut calls: Vec<Vec<(FnSite, Vec<Ty>)>> = Vec::new();
    for r in &roots {
        if calls.len() <= r.call {
            calls.resize(r.call + 1, Vec::new());
        }
        calls[r.call].push((r.site, prog.fns[r.func].locals[..r.reads].iter().map(|l| l.ty.clone()).collect()));
    }
    let large = crate::slots::par_captured_too_much(prog, &calls);
    if !large.is_empty() {
        return Err(large.into_iter().map(|site| Refused {
            site,
            message: format!("this function value captures too much: {}", crate::slots::CAPTURES_TOO_LARGE),
            help: "capture an array of the values instead, or pass them as parameters".into(),
        }).collect());
    }
    let mut memo: HashMap<usize, Option<Unsafe>> = HashMap::new();
    let mut refused = Vec::new();
    for r in &roots {
        let mut visiting = Vec::new();
        if let Some(u) = unsafe_in(prog, r.func, true, &mut memo, &mut visiting) {
            let through: Vec<String> = u.chain.iter().map(|&f| format!("`{}`", declared_name(&prog.fns[f].name))).collect();
            let through = if through.is_empty() { String::new() } else { format!(", through {}", through.join(" and ")) };
            refused.push(Refused {
                site: r.site,
                message: format!("{} can't run in a `par` worker (`{}`{through}): {}", u.what, r.op.name(), u.why),
                help: u.help,
            });
        }
    }
    if refused.is_empty() { Ok(()) } else { Err(refused) }
}

/// Lifts the work functions of the `par` calls in function `i`.
fn lift_in(prog: &mut HProgram, i: usize, prefix: &str, roots: &mut Vec<Root>) {
    let mut body = std::mem::take(&mut prog.fns[i].body);
    // Each `par` call's statement line: the line its worker's checks name,
    // as an inlined `xs.map(f)` would.
    let mut lines: HashMap<usize, usize> = HashMap::new();
    let mut pending: Vec<usize> = Vec::new();
    by_ref::walk_block(&body, &mut |n| match n {
        by_ref::Node::Expr(e) if matches!(e.kind, HExprKind::Builtin(Builtin::Par(_), _)) => pending.push(e as *const HExpr as usize),
        by_ref::Node::Stmt(s) => pending.drain(..).for_each(|a| { lines.insert(a, s.line); }),
        _ => {}
    });
    let mut lifted = Vec::new();
    by_mut::walk_block(&mut body, &mut |n| {
        let by_mut::NodeMut::Expr(e) = n else { return };
        let at = &*e as *const HExpr as usize;
        let HExprKind::Builtin(Builtin::Par(op), args) = &mut e.kind else { return };
        let line = lines.get(&at).copied().unwrap_or(prog.fns[i].line);
        let call = roots.last().map_or(0, |r: &Root| r.call + 1);
        for a in args.iter_mut() {
            let HExprKind::MakeFn(l, site) = &a.kind else { continue };
            let (b, reads) = bind(l, &prog.fns[i].locals);
            let Ty::Fn(_, ret) = &a.ty else { continue };
            let (ok, errs) = match &**ret {
                Ty::Fail(ok, errs) => ((**ok).clone(), Some(errs.clone())),
                r => (r.clone(), None),
            };
            let mut locals = b.locals.clone();
            let params: Vec<LocalId> = b.lambda.params.iter().copied().chain(0..b.reads).collect();
            for &p in &params {
                locals[p].kind = LocalKind::Param;
            }
            // A worker reads a copy of each captured value; a `mut`
            // parameter it reads is the value, not the caller's variable.
            for l in &mut locals[..b.reads] {
                l.mutable = false;
                l.by_ref = false;
            }
            let func = prog.fns.len() + lifted.len();
            lifted.push(HFn { site: None, name: format!("{prefix}{func}"), instance: 0, params, ret: ok.clone(), errs, locals,
                body: HBlock { stmts: vec![HStmt { kind: HStmtKind::Return(Some(b.lambda.body.clone())), line }], end_line: line }, line });
            roots.push(Root { func, site: *site, op: *op, call, reads: b.reads });
            let captures = reads.iter().map(|&r| HExpr { kind: HExprKind::Local(r), ty: prog.fns[i].locals[r].ty.clone() }).collect();
            *a = HExpr { kind: HExprKind::Call(func, captures), ty: ok };
        }
    });
    prog.fns[i].body = body;
    prog.fns.extend(lifted);
}

/// The functions a worker can run: each work function and every function
/// it can call. Empty when the program makes no `par` call.
pub fn worker_functions(prog: &HProgram) -> Vec<bool> {
    let mut on = vec![false; prog.fns.len()];
    let mut stack = Vec::new();
    for f in &prog.fns {
        by_ref::walk_block(&f.body, &mut |n| {
            if let by_ref::Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Par(_), args), .. }) = n {
                stack.extend(args.iter().filter_map(|a| match a.kind { HExprKind::Call(g, _) => Some(g), _ => None }));
            }
        });
    }
    while let Some(g) = stack.pop() {
        if g >= on.len() || on[g] {
            continue;
        }
        on[g] = true;
        by_ref::walk_block(&prog.fns[g].body, &mut |n| {
            if let by_ref::Node::Expr(HExpr { kind: HExprKind::Call(h, _), .. }) = n {
                stack.push(*h);
            }
        });
    }
    on
}

/// Why a function isn't worker-safe: the operation, why it can't run on
/// other threads, what to do, and the functions the worker calls to reach
/// it (empty when the worker does it itself).
#[derive(Clone)]
struct Unsafe {
    what: String,
    why: String,
    help: String,
    chain: Vec<usize>,
}

fn refusal(what: impl Into<String>, why: &str, help: &str) -> Option<Unsafe> {
    Some(Unsafe { what: what.into(), why: why.into(), help: help.into(), chain: Vec::new() })
}

const COUNTED: &str = "workers allocate nothing and touch no reference count until a later slice (ADR 0117 P4)";
const COUNTED_HELP: &str = "compute plain values (numbers, booleans, records of them) in the worker; build strings and arrays after the call";

/// Whether a value of type `t` can be read and written by a worker.
fn plain(t: &Ty) -> bool {
    !t.needs_drop() && !matches!(t, Ty::Block(_) | Ty::Fn(..) | Ty::Error | Ty::Param(_))
}

/// Whether `t` holds a C handle (a database connection, a socket…).
fn holds_handle(prog: &HProgram, t: &Ty, seen: &mut Vec<usize>) -> bool {
    match t {
        Ty::Handle(_) => true,
        Ty::Array(e) | Ty::Opt(e) | Ty::Block(e) => holds_handle(prog, e, seen),
        Ty::Map(k, v) => holds_handle(prog, k, seen) || holds_handle(prog, v, seen),
        Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(|t| holds_handle(prog, t, seen)),
        Ty::Record(r) | Ty::Sum(r) => {
            if seen.contains(&r.id) || r.id >= prog.types.len() {
                return false;
            }
            seen.push(r.id);
            prog.types[r.id].variants.iter().any(|v| v.fields.iter().any(|(_, ft)| holds_handle(prog, ft, seen)))
        }
        _ => false,
    }
}

/// The first reason function `f` isn't worker-safe, if any. `root`: `f`
/// is a work function, whose parameters after its own are its captures.
fn unsafe_in(prog: &HProgram, f: usize, root: bool, memo: &mut HashMap<usize, Option<Unsafe>>, visiting: &mut Vec<usize>) -> Option<Unsafe> {
    if let Some(m) = memo.get(&f) {
        return m.clone();
    }
    if visiting.contains(&f) {
        return None;
    }
    visiting.push(f);
    let found = own_unsafe(prog, f, root).or_else(|| {
        let mut callees = Vec::new();
        by_ref::walk_block(&prog.fns[f].body, &mut |n| {
            if let by_ref::Node::Expr(HExpr { kind: HExprKind::Call(g, _), .. }) = n {
                if !callees.contains(g) {
                    callees.push(*g);
                }
            }
        });
        callees.into_iter().filter(|&g| g < prog.fns.len()).find_map(|g| {
            unsafe_in(prog, g, false, memo, visiting).map(|mut u| {
                u.chain.insert(0, g);
                u
            })
        })
    });
    visiting.pop();
    memo.insert(f, found.clone());
    found
}

/// What function `f` itself does that a worker can't.
fn own_unsafe(prog: &HProgram, f: usize, root: bool) -> Option<Unsafe> {
    let func = &prog.fns[f];
    let name = declared_name(&func.name);
    let whose = if root { "the worker".to_string() } else { format!("`{name}`") };
    if !plain(&func.ret) {
        return refusal(format!("{whose}'s result, {},", func.ret.name()), COUNTED, COUNTED_HELP);
    }
    if let Some(e) = func.errs.iter().flatten().find(|e| !plain(e)) {
        return refusal(format!("{whose}'s error {}", e.name()), COUNTED, "use an error type of plain fields");
    }
    for &p in &func.params {
        let l = &func.locals[p];
        // `bind` numbers a lambda's captures before its own locals.
        let captured = root && p < func.params[0];
        if holds_handle(prog, &l.ty, &mut Vec::new()) {
            return refusal(format!("`{}`, which holds a handle (a database connection, a socket or another C resource),", l.name),
                "a handle belongs to its thread", "read what you need from it before the `par` call");
        }
        if matches!(l.ty, Ty::Fn(..)) {
            return refusal(format!("`{}`, a function value,", l.name), "the checker can't see what it does on other threads", "call a function declared with `fn` by its name");
        }
        let ok = plain(&l.ty) || matches!(&l.ty, Ty::Array(e) if plain(e));
        if !ok {
            let how = if captured { "captured" } else { "a parameter" };
            return refusal(format!("`{}` ({how}, {})", l.name, l.ty.name()), COUNTED, COUNTED_HELP);
        }
    }
    let params: Vec<LocalId> = func.params.clone();
    for (id, l) in func.locals.iter().enumerate() {
        if matches!(l.ty, Ty::Fn(..)) {
            return refusal(format!("`{}`, a function value,", l.name), "the checker can't see what it does on other threads", "call a function declared with `fn` by its name");
        }
        if !params.contains(&id) && !plain(&l.ty) && l.ty != Ty::Error {
            return refusal(format!("the variable `{}` ({})", l.name, l.ty.name()), COUNTED, COUNTED_HELP);
        }
    }
    // A string literal is allowed as a panic's message, which is printed
    // as it is; the parameters' arrays are read in place.
    let mut literal = Vec::new();
    by_ref::walk_block(&func.body, &mut |n| {
        if let by_ref::Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Panic, args), .. }) = n {
            literal.extend(args.iter().filter(|a| matches!(a.kind, HExprKind::Str(_))).map(|a| a as *const HExpr as usize));
        }
    });
    // Effects first, so that `print("{x}")` is refused for printing, not
    // for the string it builds.
    let mut found: Option<Unsafe> = None;
    for effects in [true, false] {
        by_ref::walk_block(&func.body, &mut |n| {
            if found.is_some() {
                return;
            }
            found = match n {
                by_ref::Node::Expr(e) => expr_unsafe(prog, func, e, &params, &literal, effects),
                // Entering a region switches the program's allocator.
                by_ref::Node::Stmt(HStmt { kind: HStmtKind::Region { name, .. }, .. }) =>
                    refusal(format!("`region {name}`"), COUNTED, "allocate in the region before or after the `par` call"),
                by_ref::Node::Stmt(s) if !effects => match &s.kind {
                    HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } if !plain(&func.locals[place.local].ty) =>
                        refusal(format!("changing `{}`", func.locals[place.local].name), COUNTED, COUNTED_HELP),
                    _ => None,
                },
                by_ref::Node::Stmt(_) => None,
            };
        });
    }
    found
}

/// `effects`: only what `e` does (output, C calls, function values, nested
/// calls, changes), not the values it makes.
fn expr_unsafe(prog: &HProgram, func: &HFn, e: &HExpr, params: &[LocalId], literal: &[usize], effects: bool) -> Option<Unsafe> {
    const EFFECT_HELP: &str = "do it before or after the `par` call, with the values the workers return";
    match &e.kind {
        HExprKind::Builtin(Builtin::Print(_), _) => return refusal("`print`", "workers run at once and their lines would interleave, so output order would depend on timing",
            "return what you want to print and print it after the call"),
        HExprKind::LogWrite(w) => return refusal(format!("`log.{}`", ["debug", "info", "warn", "error"].get(w.level as usize).copied().unwrap_or("info")),
            "workers run at once and their lines would interleave", "return what you want to log and log it after the call"),
        HExprKind::ExternCall(x, _) => {
            let ext = &prog.externs[*x];
            if ext.path == "<std>/math.fc" {
                return None;
            }
            let module = ext.path.strip_prefix("<std>/").and_then(|p| p.strip_suffix(".fc"));
            let what = match module {
                Some(m) => format!("std.{m}'s C function `{}`", ext.name),
                None => format!("the C function `{}`", ext.name),
            };
            return refusal(what, "workers can't do I/O, read clocks or random sources, suspend, or call C, whose state they would share (std.math's functions excepted)", EFFECT_HELP);
        }
        HExprKind::CallFn(..) | HExprKind::MakeFn(..) | HExprKind::CallParam(..) | HExprKind::Lambda(..) =>
            return refusal("a function value", "the checker can't see what it does on other threads", "call a function declared with `fn` by its name"),
        HExprKind::Builtin(Builtin::Par(op), _) => return refusal(format!("a nested `{}` call", op.name()),
            "it allocates its result, and workers allocate nothing until a later slice (ADR 0117 P4)", "call `par` from the caller, before or after this call"),
        HExprKind::Builtin(b @ (Builtin::TaskCall | Builtin::TaskLast | Builtin::TaskResume | Builtin::TaskCancel | Builtin::TaskDue
            | Builtin::TaskExpired | Builtin::TaskWait | Builtin::TaskCount | Builtin::ScratchMark | Builtin::ScratchPush | Builtin::ScratchTake
            | Builtin::BlockAlloc | Builtin::BlockFree | Builtin::BlockToArray | Builtin::BlockCount), _) => {
            return refusal(format!("{b:?}"), "a worker has no scheduler, request or std.memory block of its own", EFFECT_HELP);
        }
        HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _)
        | HExprKind::Remove(p, _) | HExprKind::WriteBytes { place: p, .. } =>
            return refusal(format!("changing `{}`", func.locals[p.local].name), COUNTED, COUNTED_HELP),
        _ => {}
    }
    // A failing value's type counts as plain whatever it holds
    // (`needs_drop` has no arm for it): its ok type is checked below.
    if effects || (plain(&e.ty) && !matches!(e.ty, Ty::Fail(..))) || e.ty == Ty::Error {
        return None;
    }
    match &e.kind {
        HExprKind::Local(id) if params.contains(id) && matches!(&func.locals[*id].ty, Ty::Array(t) if plain(t)) => None,
        HExprKind::Str(_) if literal.contains(&(e as *const HExpr as usize)) => None,
        // A failing call's result type isn't stored; its ok type is checked.
        HExprKind::Call(..) | HExprKind::Try(..) | HExprKind::Catch { .. } if matches!(&e.ty, Ty::Fail(ok, errs) if plain(ok) && errs.iter().all(plain)) => None,
        HExprKind::Interp(_) => refusal("string interpolation", COUNTED, "use a literal message in `panic`, and build text after the call"),
        HExprKind::Str(_) => refusal("a string", COUNTED, COUNTED_HELP),
        HExprKind::Array(_) => refusal("an array literal", COUNTED, COUNTED_HELP),
        HExprKind::Map(_) => refusal("a map", COUNTED, COUNTED_HELP),
        HExprKind::Call(g, _) => refusal(format!("calling `{}`, which gives {}", declared_name(&prog.fns[*g].name), e.ty.name()), COUNTED, COUNTED_HELP),
        _ => refusal(format!("a value of type {}", e.ty.name()), COUNTED, COUNTED_HELP),
    }
}

/// A function's declared name, without the module prefix module checking
/// adds (`fcmod_<hex>_`).
fn declared_name(name: &str) -> &str {
    name.strip_prefix("fcmod_").and_then(|rest| rest.split_once('_')).map_or(name, |(_, n)| n)
}
