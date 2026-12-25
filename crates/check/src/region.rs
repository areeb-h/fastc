//! Regions (ADR 0067 O5): `.copy()`, the one way a value leaves a region,
//! and the escape check, which refuses every other way when compiling.
use crate::hir::*;
use crate::visit::by_ref::{walk_block, Node};
use crate::*;

impl Checker<'_> {
    /// `value.copy()`: a deep copy of any value but a handle or a function
    /// value, which have no storage of their own to copy.
    pub(crate) fn copy_method(&mut self, cx: &mut FnCx, r: HExpr, args: &[ast::Expr], span: Span) -> (HExprKind, Ty) {
        for a in args {
            self.expr(cx, a, None);
        }
        if !args.is_empty() {
            self.err(span, "`.copy()` takes no arguments", "write `x.copy()`");
            return (HExprKind::Int(0), Ty::Error);
        }
        if let Some(what) = self.uncopyable(&r.ty, &mut Vec::new()) {
            self.err(span, format!("a {} can't be copied: it holds {what}", r.ty.name()), "copy the parts that hold data instead");
            return (HExprKind::Int(0), Ty::Error);
        }
        let ty = r.ty.clone();
        (HExprKind::Builtin(Builtin::Copy, vec![r]), ty)
    }

    fn uncopyable(&self, t: &Ty, seen: &mut Vec<usize>) -> Option<String> {
        match t {
            Ty::Handle(h) => Some(format!("a handle (`{}`)", h.name)),
            Ty::Fn(..) => Some("a function value".into()),
            Ty::Block(_) => Some("an owned block, which has one owner: copy its elements with `memory.to_array(b)`".into()),
            Ty::Array(e) | Ty::Opt(e) => self.uncopyable(e, seen),
            Ty::Map(k, v) => self.uncopyable(k, seen).or_else(|| self.uncopyable(v, seen)),
            Ty::Errs(ts) | Ty::Tuple(ts) => ts.iter().find_map(|t| self.uncopyable(t, seen)),
            Ty::Record(r) | Ty::Sum(r) => {
                // Check generic type arguments (e.g. `Secret[Handle]` or
                // `Secret[fn() -> int]`) before `seen` deduplicates the
                // template type id `r.id`.
                if let Some(why) = r.args.iter().find_map(|a| self.uncopyable(a, seen)) {
                    return Some(why);
                }
                if seen.contains(&r.id) {
                    return None;
                }
                seen.push(r.id);
                let ty = self.types.get(r.id)?;
                // The function values `defunc.rs` makes, not a type
                // declared `opaque`, whose values copy as any record's.
                if ty.function {
                    return Some("a function value".into());
                }
                ty.variants.iter().flat_map(|v| &v.fields).find_map(|(_, t)| self.uncopyable(t, seen))
            }
            _ => None,
        }
    }
}

/// Every way a value made in a region could outlive it, refused where it
/// happens (ADR 0067 O5). An escape crossing nested regions is reported
/// once, for the innermost, which the walk reaches first.
pub(crate) fn refusals(prog: &HProgram) -> Vec<ownership::Refusal> {
    // Research builds only: the sabotage test shows debug builds catch an
    // escape this check would refuse.
    if cfg!(feature = "research-controls") && std::env::var("FASTC_REGION_CHECK").as_deref() == Ok("off") {
        return Vec::new();
    }
    let has_region = |f: &HFn| {
        let mut found = false;
        walk_block(&f.body, &mut |n| found |= matches!(n, Node::Stmt(HStmt { kind: HStmtKind::Region { .. }, .. })));
        found
    };
    if !prog.fns.iter().any(has_region) {
        return Vec::new();
    }
    // Seeded with what each function does itself (a call to std.time's
    // `sleep` suspends), so a region in a function reaching one is refused.
    checked(prog, &crate::suspension::seeds(prog))
}

/// The refusals, given what each function is known to do when called.
fn checked(prog: &HProgram, seeds: &[crate::effects::ExecutionEffects]) -> Vec<ownership::Refusal> {
    let facts = ownership::analyze(prog);
    let effects = crate::effects::execution_effects(prog, seeds).unwrap_or_default();
    let suspends: Vec<bool> = (0..prog.fns.len()).map(|g| effects.get(g).is_none_or(|e| e.may_suspend)).collect();
    let mut out: Vec<(String, ownership::Refusal)> = Vec::new();
    for (index, f) in prog.fns.iter().enumerate() {
        if f.is_generic() {
            continue;
        }
        walk_block(&f.body, &mut |n| {
            let Node::Stmt(HStmt { kind: HStmtKind::Region { name, site, body }, .. }) = n else { return };
            let mut check = Escapes { prog, f, facts: &facts, suspends: &suspends, region: name, inner: declared(body), contained: contained_failures(body), found: Vec::new() };
            if suspends[index] {
                let shown = ownership::dump::function_name(f);
                let message = format!("region `{name}` is in `{shown}`, which may suspend; a region can't be in such a function yet");
                check.found.push((format!("{index} suspends"), message, "move the region's work into a function that doesn't suspend".into()));
            }
            check.body(body);
            for (key, message, help) in check.found {
                if !out.iter().any(|(k, _)| *k == key) {
                    out.push((key, ownership::Refusal { site: *site, message, help }));
                }
            }
        });
    }
    out.into_iter().map(|(_, r)| r).collect()
}

/// The locals a region's body declares.
fn declared(body: &HBlock) -> Vec<LocalId> {
    let mut inner = Vec::new();
    walk_block(body, &mut |n| match n {
        Node::Stmt(HStmt { kind: HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. }, .. }) => inner.push(*local),
        Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(v), .. } | HStmtKind::ForArray { var: Some(v), .. }, .. }) => inner.push(*v),
        _ => {}
    });
    inner
}

/// How a value would outlive the region; formatted with its line.
#[derive(Debug)]
enum Found {
    Changed(LocalId, &'static str),
    Returned,
    Raised,
    PassedOn,
    ToC,
    ToFunctionValue,
    Suspends(String),
    KeptBy(String),
}

struct Escapes<'a> {
    prog: &'a HProgram,
    f: &'a HFn,
    facts: &'a ownership::Facts,
    suspends: &'a [bool],
    region: &'a str,
    inner: Vec<LocalId>,
    /// The `?`s and `fail`s inside a fallible block (a `transaction`) in
    /// the region: their errors go to the block's end, still in the
    /// region, not out of it.
    contained: Vec<*const ()>,
    /// (what escaped and where, message, help)
    found: Vec<(String, String, String)>,
}

/// The `?` expressions and `fail` statements inside fallible blocks in
/// `body`.
fn contained_failures(body: &HBlock) -> Vec<*const ()> {
    let mut out = Vec::new();
    walk_block(body, &mut |n| {
        let Node::Expr(HExpr { kind: HExprKind::Fallible { body, value, .. }, .. }) = n else { return };
        let mut mark = |n: Node<'_>| match n {
            Node::Expr(e @ HExpr { kind: HExprKind::Try(_), .. }) => out.push(e as *const HExpr as *const ()),
            Node::Stmt(s @ HStmt { kind: HStmtKind::Raise(_), .. }) => out.push(s as *const HStmt as *const ()),
            _ => {}
        };
        walk_block(body, &mut mark);
        if let Some(v) = value {
            crate::visit::by_ref::walk_expr(v, &mut mark);
        }
    });
    out
}

fn is_copy(e: &HExpr) -> bool {
    matches!(e.kind, HExprKind::Builtin(Builtin::Copy, _))
}

impl Escapes<'_> {
    /// Expressions are visited before the statement holding them, so
    /// theirs wait for its line.
    fn body(&mut self, body: &HBlock) {
        let mut pending = Vec::new();
        walk_block(body, &mut |n| match n {
            Node::Expr(e) => pending.extend(self.expr(e)),
            Node::Stmt(s) => {
                for found in pending.drain(..) {
                    self.report(s.line, found);
                }
                if let Some(found) = self.stmt(s) {
                    self.report(s.line, found);
                }
            }
        });
    }

    fn older(&self, local: LocalId) -> bool {
        !self.inner.contains(&local) && self.f.locals[local].ty.needs_drop()
    }

    fn stmt(&self, s: &HStmt) -> Option<Found> {
        match &s.kind {
            HStmtKind::Assign { local, value } if !is_copy(value) && self.older(*local) => Some(Found::Changed(*local, "value")),
            HStmtKind::Compound { local, .. } if self.older(*local) => Some(Found::Changed(*local, "value")),
            HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. }
                if self.older(place.local)
                    && (value.ty.needs_drop() || place.path.iter().any(|p| matches!(p, Step::Index { .. } | Step::Key(_)))) =>
                Some(Found::Changed(place.local, "storage")),
            HStmtKind::Return(Some(e)) if e.ty.needs_drop() && !is_copy(e) => Some(Found::Returned),
            HStmtKind::Raise(e) if e.ty.needs_drop() && !self.contained.contains(&(s as *const HStmt as *const ())) => Some(Found::Raised),
            _ => None,
        }
    }

    fn expr(&self, e: &HExpr) -> Vec<Found> {
        let named = |g: usize| ownership::dump::function_name(&self.prog.fns[g]);
        match &e.kind {
            HExprKind::Push(place, _) | HExprKind::Append(place, _) | HExprKind::Pop(place) | HExprKind::Truncate(place, _) | HExprKind::Sort(place, _) | HExprKind::Remove(place, _)
            | HExprKind::WriteBytes { place, .. }
                if self.older(place.local) => vec![Found::Changed(place.local, "storage")],
            HExprKind::Try(inner) if matches!(&inner.ty, Ty::Fail(_, errs) if errs.iter().any(Ty::needs_drop))
                && !self.contained.contains(&(e as *const HExpr as *const ())) => vec![Found::PassedOn],
            HExprKind::ExternCall(_, args) if args.iter().any(|a| a.ty.needs_drop()) => vec![Found::ToC],
            HExprKind::CallFn(_, args) | HExprKind::CallParam(_, args) if args.iter().any(|a| a.ty.needs_drop()) => vec![Found::ToFunctionValue],
            HExprKind::Call(g, args) => {
                // A `mut` parameter changes the caller's variable. A
                // specialized copy reads what its lambda captured by
                // reference too, through a parameter it can't change.
                let callee = &self.prog.fns[*g];
                let changes = |i: usize| callee.params.get(i).is_none_or(|&p| callee.locals[p].mutable);
                let mut found: Vec<Found> = crate::hir::mut_args(self.prog, *g, args)
                    .filter(|&(i, id)| changes(i) && self.older(id)).map(|(_, id)| Found::Changed(id, "storage")).collect();
                if self.suspends[*g] {
                    found.push(Found::Suspends(named(*g)));
                }
                let keeps = |i: usize| self.facts.fns[*g].as_ref().is_none_or(|ff| ff.params.get(i).is_none_or(|p| p.kept));
                if args.iter().enumerate().any(|(i, a)| a.ty.needs_drop() && keeps(i)) {
                    found.push(Found::KeptBy(named(*g)));
                }
                found
            }
            _ => Vec::new(),
        }
    }

    fn report(&mut self, line: usize, found: Found) {
        let region = self.region;
        let key = format!("{line} {found:?}");
        let (message, help) = match found {
            Found::Changed(local, what) => (
                format!("`{}` is older than region `{region}` and is changed at line {line}: its new {what} would be freed with the region",
                    self.f.locals[local].name),
                "build the value inside the region and assign a copy: `x = value.copy()`"),
            Found::Returned => (format!("the value returned at line {line} would be freed with region `{region}`"),
                "return a copy, `value.copy()`, or a value that needs no freeing"),
            Found::Raised => (format!("the error raised at line {line} would be freed with region `{region}`"),
                "catch the error inside the region"),
            Found::PassedOn => (format!("the error `?` passes on at line {line} would be freed with region `{region}`"),
                "catch the error inside the region: `f() catch …`"),
            Found::ToC => (format!("a value passed to C at line {line} may outlive region `{region}`: C may keep it"),
                "call C outside the region"),
            Found::ToFunctionValue => (format!("a value passed at line {line} to a function value may outlive region `{region}`"),
                "call it outside the region"),
            Found::Suspends(callee) => (
                format!("the call to `{callee}` at line {line} may suspend, and another task would allocate in region `{region}`"),
                "move the call outside the region"),
            Found::KeptBy(callee) => (format!("a value passed at line {line} to `{callee}`, which keeps it, may outlive region `{region}`"),
                "call it outside the region"),
        };
        self.found.push((key, message, help.to_string()));
    }
}

#[test]
fn a_region_refuses_suspending_calls_and_suspending_functions() {
    let src = "fn wait() {}\nfn work() -> int {\n    region r {\n        wait()\n        return 1\n    }\n}\nfn later() -> int {\n    wait()\n    region q {\n        return 2\n    }\n}\nfn main() { print(work() + later()) }\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let program = crate::check(&ast, &fastc_syntax::SourceFile::new("suspend.fc", src.to_owned())).unwrap();
    let mut seeds = vec![crate::effects::ExecutionEffects::default(); program.fns.len()];
    assert!(checked(&program, &seeds).is_empty());
    seeds[program.fns.iter().position(|f| f.name == "wait").unwrap()].may_suspend = true;
    let messages: Vec<String> = checked(&program, &seeds).into_iter().map(|r| r.message).collect();
    assert_eq!(messages, [
        "region `r` is in `work`, which may suspend; a region can't be in such a function yet",
        "the call to `wait` at line 4 may suspend, and another task would allocate in region `r`",
        "region `q` is in `later`, which may suspend; a region can't be in such a function yet",
    ]);
}
