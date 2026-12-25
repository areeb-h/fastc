//! Walking every statement and expression in a function body, innermost
//! first. `by_ref` reads; `by_mut` can rewrite each node after its parts.

macro_rules! walker {
    ($node:ident $(, $m:tt)?) => {
        use crate::hir::*;

        pub enum $node<'a> {
            Stmt(&'a $($m)? HStmt),
            Expr(&'a $($m)? HExpr),
        }

        /// Calls `f` on every statement and expression inside `b`, each
        /// after the ones inside it.
        pub fn walk_block(b: & $($m)? HBlock, f: &mut dyn FnMut($node<'_>)) {
            for s in & $($m)? b.stmts {
                walk_stmt(s, f);
            }
        }

        fn walk_place(p: & $($m)? Place, f: &mut dyn FnMut($node<'_>)) {
            for step in & $($m)? p.path {
                if let Step::Index { index, .. } | Step::Key(index) = step {
                    walk_expr(index, f);
                }
            }
        }

        pub fn walk_stmt(s: & $($m)? HStmt, f: &mut dyn FnMut($node<'_>)) {
            match & $($m)? s.kind {
                HStmtKind::Let { value, .. } | HStmtKind::Assign { value, .. } | HStmtKind::Compound { value, .. } => walk_expr(value, f),
                HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
                    walk_place(place, f);
                    walk_expr(value, f);
                }
                HStmtKind::Expr(e) | HStmtKind::Raise(e) | HStmtKind::Return(Some(e)) => walk_expr(e, f),
                HStmtKind::If { cond, then, els } => {
                    walk_expr(cond, f);
                    walk_block(then, f);
                    if let Some(b) = els {
                        walk_block(b, f);
                    }
                }
                HStmtKind::While { cond, body } => {
                    walk_expr(cond, f);
                    walk_block(body, f);
                }
                HStmtKind::ForRange { start, end, body, .. } => {
                    walk_expr(start, f);
                    walk_expr(end, f);
                    walk_block(body, f);
                }
                HStmtKind::ForArray { arr, body, .. } => {
                    walk_expr(arr, f);
                    walk_block(body, f);
                }
                HStmtKind::IfLet { value, then, els, .. } => {
                    walk_expr(value, f);
                    walk_block(then, f);
                    if let Some(b) = els {
                        walk_block(b, f);
                    }
                }
                HStmtKind::Seq(ss) => {
                    for s in ss {
                        walk_stmt(s, f);
                    }
                }
                HStmtKind::Region { body, .. } => walk_block(body, f),
                HStmtKind::Return(None) | HStmtKind::Break | HStmtKind::Continue => {}
            }
            f($node::Stmt(s));
        }

        pub fn walk_expr(e: & $($m)? HExpr, f: &mut dyn FnMut($node<'_>)) {
            match & $($m)? e.kind {
                HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_) | HExprKind::ApiDoc(_) | HExprKind::Local(_) | HExprKind::None => {}
                HExprKind::Interp(pieces) => {
                    for p in pieces {
                        if let HPiece::Hole(h, _) = p {
                            walk_expr(h, f);
                        }
                    }
                }
                HExprKind::LogWrite(w) => {
                    for p in & $($m)? w.message {
                        if let HPiece::Hole(h, _) = p {
                            walk_expr(h, f);
                        }
                    }
                    for (_, x) in & $($m)? w.fields {
                        walk_expr(x, f);
                    }
                }
                HExprKind::Array(xs) | HExprKind::Tuple(xs) | HExprKind::Call(_, xs) | HExprKind::ExternCall(_, xs) | HExprKind::CallParam(_, xs) | HExprKind::Builtin(_, xs) => {
                    for x in xs {
                        walk_expr(x, f);
                    }
                }
                HExprKind::IntNeg(x) | HExprKind::FloatNeg(x) | HExprKind::BitNot(x) | HExprKind::Not(x) | HExprKind::Some(x) | HExprKind::Try(x) | HExprKind::Field(x, _) => walk_expr(x, f),
                HExprKind::Arith(_, a, b) | HExprKind::Cmp(_, a, b) | HExprKind::And(a, b) | HExprKind::Or(a, b) => {
                    walk_expr(a, f);
                    walk_expr(b, f);
                }
                HExprKind::Index { arr: a, index: b, .. } | HExprKind::Key { map: a, key: b } => {
                    walk_expr(a, f);
                    walk_expr(b, f);
                }
                HExprKind::Map(entries) => {
                    for (k, v) in entries {
                        walk_expr(k, f);
                        walk_expr(v, f);
                    }
                }
                HExprKind::Remove(p, k) => {
                    walk_place(p, f);
                    walk_expr(k, f);
                }
                HExprKind::IfElse(c, a, b) => {
                    walk_expr(c, f);
                    walk_expr(a, f);
                    walk_expr(b, f);
                }
                HExprKind::Push(p, x) | HExprKind::Append(p, x) | HExprKind::Truncate(p, x) => {
                    walk_place(p, f);
                    walk_expr(x, f);
                }
                HExprKind::Pop(p) => walk_place(p, f),
                HExprKind::Sort(p, range) => {
                    walk_place(p, f);
                    if let Some(r) = range {
                        for n in & $($m)? r[..] {
                            walk_expr(n, f);
                        }
                    }
                }
                HExprKind::WriteBytes { place, at, value, .. } => {
                    walk_place(place, f);
                    if let Some(at) = at {
                        walk_expr(at, f);
                    }
                    walk_expr(value, f);
                }
                HExprKind::Record { spread, fields } => {
                    if let Some(s) = spread {
                        walk_expr(s, f);
                    }
                    for (_, x) in fields {
                        walk_expr(x, f);
                    }
                }
                HExprKind::Variant { fields, .. } => {
                    for (_, x) in fields {
                        walk_expr(x, f);
                    }
                }
                HExprKind::Match { scrut, arms } => {
                    walk_expr(scrut, f);
                    for arm in arms {
                        if let Some(g) = & $($m)? arm.guard {
                            walk_expr(g, f);
                        }
                        match & $($m)? arm.body {
                            HArmBody::Expr(x) => walk_expr(x, f),
                            HArmBody::Block(b) => walk_block(b, f),
                            HArmBody::Valued(b, x) => {
                                walk_block(b, f);
                                walk_expr(x, f);
                            }
                        }
                    }
                }
                HExprKind::Catch { value, handler, .. } => {
                    walk_expr(value, f);
                    match & $($m)? **handler {
                        HHandler::Value(x) => walk_expr(x, f),
                        HHandler::Jump(s) => walk_stmt(s, f),
                        HHandler::Block(b, x) => {
                            walk_block(b, f);
                            if let Some(x) = x {
                                walk_expr(x, f);
                            }
                        }
                    }
                }
                HExprKind::Fallible { body, value, .. } => {
                    walk_block(body, f);
                    if let Some(x) = value {
                        walk_expr(x, f);
                    }
                }
                HExprKind::Lambda(l) | HExprKind::MakeFn(l, _) => walk_expr(& $($m)? l.body, f),
                HExprKind::CallFn(callee, xs) => {
                    walk_expr(callee, f);
                    for x in xs {
                        walk_expr(x, f);
                    }
                }
                HExprKind::Inline { binds, body, .. } => {
                    for (_, x) in binds {
                        walk_expr(x, f);
                    }
                    walk_expr(body, f);
                }
                HExprKind::Each { arr, init, lambda, .. } => {
                    walk_expr(arr, f);
                    if let Some(i) = init {
                        walk_expr(i, f);
                    }
                    walk_expr(& $($m)? lambda.body, f);
                }
            }
            f($node::Expr(e));
        }
    };
}

pub mod by_ref {
    walker!(Node);
}

pub mod by_mut {
    walker!(NodeMut, mut);
}
