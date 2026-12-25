//! `transaction [read|serializable|snapshot|read serializable] db as tx
//! { … }` blocks (ADR 0083 section 8, ADR 0084 Revision 2). A block is a
//! fallible expression: the engine's (std.sqlite's or std.postgres's) `tx_begin`,
//! the handle bound to `tx_handle`, the body, then `tx_commit`. An error
//! raised inside, by `fail`, `?` or the commit, goes to the block's end,
//! where the guard's drop rolls the transaction back, and on to the
//! block's result. Refused when compiling: leaving the block by `return`,
//! `break`, `continue` or `?` on an optional; the outer handle used inside;
//! the handle escaping; a statement's error caught inside; a write in a
//! `read` block.
use crate::builtins::Known;
use crate::hir::*;
use crate::*;
use fastc_data::engine::TransactionKind;
use fastc_syntax::ast::{Expr, ExprKind, StmtKind, TxLimits, TxMode};

/// An open `transaction` block, while its body is checked.
pub(crate) struct TxScope {
    /// How many lambdas enclosed the block: a jump inside a lambda made in
    /// the body leaves the lambda, not the block.
    pub lambdas: usize,
    /// The local the outer handle is read from, when it is a name or a
    /// field path, which the body may not use.
    pub outer: Option<LocalId>,
    /// The handle as written, `app.db` as `["app", "db"]`, when it is a
    /// name or a field path: a use of another field of `app` is no use of
    /// the connection.
    pub path: Vec<String>,
    pub kind: TransactionKind,
    /// How many blocks on the same connection enclose it: 0 begins a
    /// transaction, more a savepoint in it.
    pub depth: u32,
    /// The block's own handle, `tx` in `transaction db as tx`.
    pub handle: LocalId,
    /// Its `lock_timeout` and `statement_timeout` (ADR 0084 PG3c).
    pub limits: TxLimits,
}

impl FnCx {
    /// The transaction block a jump here would leave: one made at this
    /// lambda depth.
    pub(crate) fn open_transaction(&self) -> Option<&TxScope> {
        self.transactions.last().filter(|t| t.lambdas == self.lambdas.len())
    }

    /// The kind of the innermost transaction block, lambdas included.
    pub(crate) fn transaction_kind(&self) -> Option<TransactionKind> {
        self.transactions.last().map(|t| t.kind)
    }

    /// The innermost transaction block's depth, 0 outside one.
    pub(crate) fn transaction_depth(&self) -> u32 {
        self.transactions.last().map_or(0, |t| t.depth)
    }

    /// The `lock_timeout` and `statement_timeout`, in milliseconds, a
    /// statement here runs with as written: the innermost block's own, or
    /// an enclosing one's.
    pub(crate) fn transaction_limits(&self) -> (Option<u32>, Option<u32>) {
        let lock = self.transactions.iter().rev().find_map(|t| t.limits.lock).map(|l| l.ms);
        let statement = self.transactions.iter().rev().find_map(|t| t.limits.statement).map(|l| l.ms);
        (lock, statement)
    }
}

impl Checker<'_> {
    /// `e`, a `transaction` block.
    pub(crate) fn transaction_expr(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let ExprKind::Transaction { mode, handle, name, name_span, limits, body } = &e.kind else { unreachable!("a transaction block") };
        let (mode, name_span, span, limits) = (*mode, *name_span, e.span, *limits);
        let h = self.expr(cx, handle, None);
        // The engine is the handle's: std.postgres's `Db` begins on
        // PostgreSQL, anything else on std.sqlite (whose message names a
        // wrong handle).
        let engine = if self.is_engine_handle(&h.ty, "postgres") { "postgres" } else { "sqlite" };
        let (Some(begin), Some(bind), Some(commit)) = (self.known_for(Known::TxBegin, engine), self.known_for(Known::TxHandle, engine), self.known_for(Known::TxCommit, engine)) else {
            self.err(span, "a `transaction` block needs std.sqlite", "import it: `import std.sqlite.{Db, open}`");
            return (HExprKind::Int(0), Ty::Error);
        };
        let db_ty = self.sigs[bind].ret.clone();
        let tx_ty = self.sigs[begin].ret.clone();
        let begin_errs = self.sigs[begin].errs.clone().unwrap_or_default();
        if !h.ty.has_error() && h.ty != db_ty {
            self.err(handle.span, format!("a `transaction` block begins on a {}; this is {}", db_ty.name(), h.ty.name()),
                "write `transaction db as tx { … }`, where `db` is std.sqlite's or std.postgres's `Db`");
        }
        let kind = match mode {
            TxMode::Write => TransactionKind::Write,
            TxMode::Read => TransactionKind::Read,
            TxMode::Serializable => TransactionKind::Serializable,
            TxMode::Snapshot => TransactionKind::Snapshot,
            TxMode::ReadSerializable => TransactionKind::ReadSerializable,
        };
        let code = kind.code();
        // A block begun on an enclosing block's handle is a savepoint in
        // that transaction. PostgreSQL sets the isolation once, at BEGIN,
        // so a savepoint can't be stronger or read-only: refused rather
        // than run weaker than written.
        let enclosing = root_local(&h).and_then(|l| cx.transactions.iter().rev().find(|t| t.handle == l)).map(|t| (t.kind, t.depth));
        let depth = enclosing.map_or(0, |(_, d)| d + 1);
        let enclosing = enclosing.map(|(k, _)| k);
        if let Some(outer) = enclosing.filter(|o| engine == "postgres" && kind != TransactionKind::Write && kind != *o) {
            self.err(e.span, format!("`transaction {}` is nested in a `transaction{}{}` block on the same connection, so it would be a savepoint at the outer block's isolation",
                kind.words(), if outer.words().is_empty() { "" } else { " " }, outer.words()),
                "write the outer block with this isolation, or nest a plain `transaction` block, a savepoint (transaction.nested_isolation)");
        }
        // SQLite stops no statement: a limit it would ignore is refused.
        if let Some(l) = limits.statement.filter(|_| engine == "sqlite") {
            self.err(l.span, "SQLite has no `statement_timeout`: a statement there runs until it ends",
                "leave it out; `lock_timeout` sets how long SQLite waits for the database's lock (transaction.statement_timeout)");
        }
        let guard = self.hidden(cx, "_tx", tx_ty.clone());
        let first = cx.locals.len();
        cx.scopes.push(Vec::new());
        let handle_local = self.declare(cx, name, name_span, db_ty.clone(), LocalKind::Var, false);
        cx.transactions.push(TxScope { lambdas: cx.lambdas.len(), outer: root_local(&h), path: ast_path(handle).unwrap_or_default(), kind, depth, handle: handle_local, limits });
        cx.lambda_errs.push(Some(LambdaErrs { errs: begin_errs.clone(), open: true }));
        let loops = std::mem::replace(&mut cx.loops, 0);

        let local = |id: LocalId, ty: &Ty| HExpr { kind: HExprKind::Local(id), ty: ty.clone() };
        let int = |n: i64| HExpr { kind: HExprKind::Int(n), ty: Ty::Int };
        let call = |f: usize, args: Vec<HExpr>, ty: Ty| HExpr { kind: HExprKind::Call(f, args), ty };
        let line = self.line(span);
        let mut stmts = vec![
            HStmt { kind: HStmtKind::Let { local: guard, value: try_of(call(begin, vec![h, int(code), int(limits.lock.map_or(0, |l| l.ms.into())), int(limits.statement.map_or(0, |l| l.ms.into()))], Ty::Fail(Box::new(tx_ty.clone()), begin_errs.clone()))) }, line },
            HStmt { kind: HStmtKind::Let { local: handle_local, value: call(bind, vec![local(guard, &tx_ty)], db_ty.clone()) }, line },
        ];
        // The last line is the block's value unless the block is a
        // statement, gives nothing, or ends otherwise.
        let statement = cx.statement_at == Some(span) || expected == Some(&Ty::Unit);
        let n = body.stmts.len();
        let valued = match body.stmts.last().map(|s| &s.kind) {
            Some(StmtKind::Expr(e)) if !statement && !crate::fail::leaves(e) => Some(e),
            _ => None,
        };
        let upto = if valued.is_some() { n - 1 } else { n };
        stmts.extend(body.stmts[..upto].iter().filter_map(|s| self.stmt(cx, s)));
        let mut value = None;
        if let Some(e) = valued {
            let v = self.expr(cx, e, expected);
            let v = match expected {
                Some(t) if v.ty != Ty::Unit => self.fit(v, t, e.span, || "the `transaction` block's value".into()),
                _ => v,
            };
            if v.ty == Ty::Unit {
                stmts.push(HStmt { kind: HStmtKind::Expr(v), line: self.line(e.span) });
            } else if self.bindable(&v, e.span).is_some() {
                let keep = self.hidden(cx, "_tx_value", v.ty.clone());
                let ty = v.ty.clone();
                stmts.push(HStmt { kind: HStmtKind::Let { local: keep, value: v }, line: self.line(e.span) });
                value = Some(Box::new(local(keep, &ty)));
            }
        }
        let end_line = self.line(Span::new(body.span.end as usize - 1, body.span.end as usize));
        stmts.push(HStmt { kind: HStmtKind::Expr(try_of(call(commit, vec![local(guard, &tx_ty)], Ty::Fail(Box::new(Ty::Unit), begin_errs)))), line: end_line });

        cx.loops = loops;
        let errs = cx.lambda_errs.pop().flatten().map(|l| l.errs).unwrap_or_default();
        cx.transactions.pop();
        self.pop_scope(cx);

        let block = HBlock { stmts, end_line };
        for (at, what) in self.escapes(cx, &block, value.as_deref(), handle_local, first, &db_ty) {
            self.err(name_span, format!("the transaction's handle `{name}` escapes the block at line {at}: {what}"),
                "use the handle only inside the block: it is closed when the block ends (transaction.escape)");
        }
        let ok = value.as_ref().map_or(Ty::Unit, |v| v.ty.clone());
        let mut errs = errs;
        generic::canonical_errors(&mut errs);
        (HExprKind::Fallible { body: block, value, site: FnSite { span, module: self.current_module } }, Ty::Fail(Box::new(ok), errs))
    }

    /// A `transaction` block where its value is used: its errors pass on,
    /// as if it were written with `?`.
    pub(crate) fn passed_on_transaction(&mut self, cx: &mut FnCx, v: HExpr, span: Span) -> HExpr {
        let Ty::Fail(ok, errs) = &v.ty else { return v };
        let (ok, errs) = ((**ok).clone(), errs.clone());
        for e in &errs {
            if !self.allow_error(cx, e, span) {
                break;
            }
        }
        HExpr { kind: HExprKind::Try(Box::new(v)), ty: ok }
    }

    /// A `catch` inside a transaction block on what fails with std.sqlite's
    /// `SqlError`: refused, since the failed statement aborted the
    /// transaction, unless it is a nested block, a savepoint the failure
    /// rolled back to.
    pub(crate) fn check_caught_statement(&mut self, cx: &FnCx, value: &Expr, ty: &Ty) {
        if cx.transactions.is_empty() || matches!(value.kind, ExprKind::Transaction { .. }) {
            return;
        }
        let Some(begin) = self.known(Known::TxBegin) else { return };
        let sql_errs = self.sigs[begin].errs.clone().unwrap_or_default();
        let Ty::Fail(_, errs) = ty else { return };
        if errs.iter().any(|e| sql_errs.contains(e)) {
            self.err(value.span, "a statement's error can't be caught inside a `transaction` block: the failure aborted the transaction",
                "let it pass on, or put the statement in a nested block: `transaction tx as inner { … } catch e => …`, a savepoint its failure rolls back to (transaction.caught_statement)");
        }
    }
}

/// A name or a field path as written: `app.db` is `["app", "db"]`.
fn ast_path(e: &Expr) -> Option<Vec<String>> {
    match &e.kind {
        ExprKind::Name(n) => Some(vec![n.clone()]),
        ExprKind::Field { base, name, .. } => {
            let mut p = ast_path(base)?;
            p.push(name.clone());
            Some(p)
        }
        _ => None,
    }
}

/// The root of a field path `e` that reads another field than a
/// transaction's handle, such as `app.name` in a block begun on `app.db`.
pub(crate) fn unrelated_field(cx: &FnCx, e: &Expr) -> Option<Span> {
    if cx.transactions.is_empty() || !matches!(e.kind, ExprKind::Field { .. }) {
        return None;
    }
    let p = ast_path(e)?;
    let diverges = |t: &TxScope| t.path.len() > 1 && t.path[0] == p[0] && t.path.iter().zip(&p).any(|(a, b)| a != b);
    if !cx.transactions.iter().any(diverges) {
        return None;
    }
    let mut root = e;
    while let ExprKind::Field { base, .. } = &root.kind {
        root = base;
    }
    Some(root.span)
}

fn try_of(e: HExpr) -> HExpr {
    let ok = match &e.ty {
        Ty::Fail(ok, _) => (**ok).clone(),
        t => t.clone(),
    };
    HExpr { kind: HExprKind::Try(Box::new(e)), ty: ok }
}

/// The local a handle is read from: `db`, or `app.db`'s `app`.
fn root_local(h: &HExpr) -> Option<LocalId> {
    match &h.kind {
        HExprKind::Local(id) => Some(*id),
        HExprKind::Field(inner, _) => root_local(inner),
        _ => None,
    }
}

impl Checker<'_> {
    /// Every way the handle leaves the block: assigned to or stored in a local
    /// declared before it, given to a function's `mut` parameter that is
    /// such a local, captured by a function value, raised, or the block's
    /// value. Every local declared inside the block whose type can hold a
    /// `Db` (a `let`, a pattern, a loop variable, a `catch` binding, a
    /// lambda's parameter) may hold the handle, and a value read from one
    /// whose type can hold a `Db` carries it.
    fn escapes(&self, cx: &FnCx, body: &HBlock, value: Option<&HExpr>, handle: LocalId, first: LocalId, db: &Ty) -> Vec<(usize, String)> {
        use crate::visit::by_ref::{walk_block, walk_expr, Node};
        let holds = |t: &Ty| self.holds(t, &|t| t == db, &mut Vec::new());
        let mut carriers = vec![handle];
        carriers.extend((first..cx.locals.len()).filter(|&l| l != handle && holds(&cx.locals[l].ty)));
        let mentions = |e: &HExpr, carriers: &[LocalId]| {
            let mut m = false;
            walk_expr(e, &mut |n| {
                if let Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) = n {
                    m |= carriers.contains(id);
                }
            });
            m
        };
        let carries = |e: &HExpr| holds(&e.ty) && mentions(e, &carriers);
        let mut out: Vec<(usize, String)> = Vec::new();
        let mut line = 0;
        walk_block(body, &mut |n| match n {
            Node::Stmt(s) => {
                line = s.line;
                match &s.kind {
                    HStmtKind::Assign { local, value } | HStmtKind::Compound { local, value, .. } if *local < first && carries(value) => {
                        out.push((s.line, "assigned to a variable declared before the block".into()));
                    }
                    HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } if place.local < first && carries(value) => {
                        out.push((s.line, "stored in a variable declared before the block".into()));
                    }
                    HStmtKind::Raise(e) if carries(e) => out.push((s.line, "raised in an error".into())),
                    _ => {}
                }
            }
            Node::Expr(e) => match &e.kind {
                HExprKind::Push(place, v) | HExprKind::Append(place, v) if place.local < first && carries(v) => {
                    out.push((line, "stored in a variable declared before the block".into()));
                }
                HExprKind::MakeFn(l, _) if ownership::free_locals(l).iter().any(|id| carriers.contains(id)) => {
                    out.push((line, "captured by a function value".into()));
                }
                HExprKind::Call(g, args) if args.iter().any(carries) => {
                    let muts = self.call_muts(*g);
                    let outer = args.iter().enumerate().any(|(i, a)| matches!(a.kind, HExprKind::Local(id) if id < first && holds(&cx.locals[id].ty))
                        && muts.as_ref().is_none_or(|m| m.get(i).copied().unwrap_or(false)));
                    if outer {
                        out.push((line, "given to a `mut` parameter that is a variable declared before the block".into()));
                    }
                }
                _ => {}
            },
        });
        if let Some(v) = value {
            if carries(v) {
                out.push((body.end_line, "it is the block's value".into()));
            }
        }
        out.dedup();
        out
    }

    /// Which of call target `g`'s parameters are `mut`: a generic
    /// instance's are its template's. None when unknown: any may be.
    fn call_muts(&self, g: usize) -> Option<Vec<bool>> {
        let template = match g.checked_sub(self.sigs.len()) {
            None => Some(g),
            Some(k) => match self.instances.keys.get(k) {
                Some((generic::Target::Fn(f), _)) => Some(*f),
                _ => None,
            },
        };
        template.and_then(|f| self.sigs.get(f)).map(|s| s.muts.clone())
    }
}

/// Every call inside a `transaction` block that may suspend (ADR 0107):
/// while the task waits, the transaction holds the connection, and every
/// other task using it fails. Refused where the block is written; the
/// help names the call and its line.
pub(crate) fn suspension_refusals(prog: &HProgram) -> Vec<ownership::Refusal> {
    use crate::visit::by_ref::{walk_block, walk_expr, Node};
    let has_block = |f: &HFn| {
        let mut found = false;
        walk_block(&f.body, &mut |n| found |= matches!(n, Node::Expr(HExpr { kind: HExprKind::Fallible { .. }, .. })));
        found
    };
    if !prog.fns.iter().any(has_block) {
        return Vec::new();
    }
    let reasons = crate::suspension::lowering(prog, false);
    let sleep = prog.externs.iter().position(|e| e.name == crate::suspension::SLEEP_SHIM && !e.konst);
    let mut out: Vec<ownership::Refusal> = Vec::new();
    for f in prog.fns.iter().filter(|f| !f.is_generic()) {
        walk_block(&f.body, &mut |n| {
            let Node::Expr(HExpr { kind: HExprKind::Fallible { body, value, site }, .. }) = n else { return };
            // (line, the function called), each once, in order.
            let mut calls: Vec<(usize, String)> = Vec::new();
            let mut line = 0;
            let mut pending: Vec<String> = Vec::new();
            let mut visit = |n: Node<'_>| match n {
                Node::Expr(HExpr { kind: HExprKind::Call(g, _), .. }) if reasons.get(*g).is_some_and(Option::is_some) => {
                    pending.push(ownership::dump::function_name(&prog.fns[*g]));
                }
                Node::Expr(HExpr { kind: HExprKind::ExternCall(x, _), .. }) if Some(*x) == sleep => pending.push("sleep".into()),
                Node::Expr(_) => {}
                Node::Stmt(s) => {
                    line = s.line;
                    for name in pending.drain(..) {
                        if !calls.iter().any(|(l, n)| *l == line && *n == name) {
                            calls.push((line, name));
                        }
                    }
                }
            };
            walk_block(body, &mut visit);
            if let Some(v) = value {
                walk_expr(v, &mut visit);
            }
            let end = body.end_line;
            for name in pending.drain(..) {
                calls.push((end, name));
            }
            if let Some((at, callee)) = calls.first() {
                if out.iter().any(|r| r.site.span == site.span && r.site.module == site.module) {
                    return;
                }
                out.push(ownership::Refusal {
                    site: *site,
                    message: format!("the call to `{callee}` at line {at} may suspend inside a `transaction` block: while it waits, the transaction holds the connection and every other task using it fails"),
                    help: "finish the transaction before the call, or make the call before the block begins (transaction.suspends)".into(),
                });
            }
        });
    }
    out
}
