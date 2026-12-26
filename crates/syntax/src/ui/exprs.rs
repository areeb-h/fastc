//! What the UI IR needs to know about ordinary Fastc expressions before
//! they are type checked: the names they read and write, their likely
//! kinds, the finite class inventory, and string URLs checked at compile
//! time. The checker still validates every expression after lowering.

use std::collections::{BTreeMap, BTreeSet};

use super::ir::Kind;
use crate::ast::*;
use crate::diag::Span;

pub fn type_kind(t: &TypeExpr) -> Kind {
    match t {
        TypeExpr::Name(n, _) => match n.as_str() {
            "int" => Kind::Int,
            "bool" => Kind::Bool,
            "str" => Kind::Str,
            "View" | "html.View" => Kind::View,
            _ => Kind::Other,
        },
        TypeExpr::Opt(inner, _) if type_kind(inner) == Kind::View => Kind::View,
        _ => Kind::Other,
    }
}

/// Every name an expression reads, including inside string holes and
/// lambda bodies (minus the lambda's parameters).
pub fn reads(e: &Expr, out: &mut BTreeSet<String>) {
    let mut work = vec![e];
    let mut budget = 100_000usize;
    while let Some(e) = work.pop() {
        budget = budget.saturating_sub(1);
        if budget == 0 {
            return;
        }
        match &e.kind {
            ExprKind::Name(n) => {
                out.insert(n.clone());
            }
            ExprKind::Str(parts) => {
                for p in parts {
                    if let StrPart::Hole(h, _) = p {
                        work.push(h);
                    }
                }
            }
            ExprKind::Sql { parts, .. } => {
                for p in parts {
                    if let SqlPart::Value(v) = p {
                        work.push(v);
                    }
                }
            }
            ExprKind::Array(xs) | ExprKind::Tuple(xs) | ExprKind::CaseRow { rows: xs, .. } => work.extend(xs),
            ExprKind::Map(kv) => {
                for (k, v) in kv {
                    work.push(k);
                    work.push(v);
                }
            }
            ExprKind::Lambda { params, body, .. } => {
                let mut inner = BTreeSet::new();
                reads(body, &mut inner);
                for (p, _) in params {
                    inner.remove(p);
                }
                out.extend(inner);
            }
            ExprKind::Unary(_, x) | ExprKind::Try(x) | ExprKind::Shown { value: x, .. } => work.push(x),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                work.push(a);
                work.push(b);
            }
            ExprKind::Range { start, end, .. } => {
                work.push(start);
                work.push(end);
            }
            ExprKind::Call { args, .. } => work.extend(args.iter().map(|a| &a.value)),
            ExprKind::CallValue(f, args) => {
                work.push(f);
                work.extend(args.iter().map(|a| &a.value));
            }
            ExprKind::Method { recv, args, named, .. } => {
                work.push(recv);
                work.extend(args);
                work.extend(named.iter().map(|(_, _, e)| e));
            }
            ExprKind::Slice { base, start, end } => {
                work.push(base);
                work.extend(start.iter().map(|b| &**b));
                work.extend(end.iter().map(|b| &**b));
            }
            ExprKind::Field { base, .. } => work.push(base),
            ExprKind::With { base, fields } => {
                work.push(base);
                work.extend(fields.iter().map(|(_, _, e)| e));
            }
            ExprKind::IfElse(a, b, c) => {
                work.push(a);
                work.push(b);
                work.push(c);
            }
            ExprKind::Match { scrut, arms } => {
                work.push(scrut);
                for a in arms {
                    if let Some(g) = &a.guard {
                        work.push(g);
                    }
                    if let ArmBody::Expr(x) = &a.body {
                        work.push(x);
                    }
                }
            }
            ExprKind::Catch { value, handler, .. } => {
                work.push(value);
                if let Handler::Value(x) = &**handler {
                    work.push(x);
                }
            }
            // Like a `catch` block's, its body's statements are no view's.
            ExprKind::Transaction { handle, .. } => work.push(handle),
            ExprKind::Int(_) | ExprKind::Byte(_) | ExprKind::Float(..) | ExprKind::Bool(_) | ExprKind::None | ExprKind::Error => {}
        }
    }
}

fn pat_writes(p: &Pat, writes: &mut BTreeSet<String>) {
    match &p.kind {
        PatKind::Bind(n) => {
            writes.insert(n.clone());
        }
        PatKind::Tuple(items) => items.iter().for_each(|i| pat_writes(i, writes)),
        _ => {}
    }
}

/// A tuple's names are written; its places read their roots and
/// operands, as `Assign` does.
fn tuple_writes(e: &Expr, reads_out: &mut BTreeSet<String>, writes: &mut BTreeSet<String>) {
    match &e.kind {
        ExprKind::Name(n) if n == "_" => {}
        ExprKind::Name(n) => {
            writes.insert(n.clone());
        }
        ExprKind::Tuple(items) => items.iter().for_each(|i| tuple_writes(i, reads_out, writes)),
        _ => reads(e, reads_out),
    }
}

/// Names a handler's statements read and the names they assign.
pub fn block_effects(b: &Block, reads_out: &mut BTreeSet<String>, writes: &mut BTreeSet<String>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Set { name, value, .. } => {
                writes.insert(name.clone());
                reads(value, reads_out);
            }
            StmtKind::Let { value, .. } | StmtKind::Expr(value) | StmtKind::Fail(value) => reads(value, reads_out),
            StmtKind::Assign { target, value, op } => {
                if let ExprKind::Name(n) = &target.kind {
                    writes.insert(n.clone());
                    if op.is_some() {
                        reads_out.insert(n.clone());
                    }
                } else {
                    reads(target, reads_out);
                }
                reads(value, reads_out);
            }
            StmtKind::If { cond, then, els } => {
                reads(cond, reads_out);
                block_effects(then, reads_out, writes);
                match els.as_deref() {
                    Some(Else::Block(b)) => block_effects(b, reads_out, writes),
                    Some(Else::If(s)) => block_effects(&Block { stmts: vec![(**s).clone()], span: s.span }, reads_out, writes),
                    None => {}
                }
            }
            StmtKind::While { cond, body } => {
                reads(cond, reads_out);
                block_effects(body, reads_out, writes);
            }
            StmtKind::For { iter, body, .. } => {
                reads(iter, reads_out);
                block_effects(body, reads_out, writes);
            }
            // A handler that assigns state inside a region is refused by the
            // region check when the value escapes; the names still count.
            StmtKind::Region { body, .. } => block_effects(body, reads_out, writes),
            // As `Set`: a name may be new or existing (ADR 0102).
            StmtKind::Destructure { pat, value, .. } => {
                pat_writes(pat, writes);
                reads(value, reads_out);
            }
            StmtKind::TupleAssign { target, value } => {
                tuple_writes(target, reads_out, writes);
                reads(value, reads_out);
            }
            StmtKind::Return(v) => {
                if let Some(v) = v {
                    reads(v, reads_out);
                }
            }
            StmtKind::IfLet { value, then, els, .. } => {
                reads(value, reads_out);
                block_effects(then, reads_out, writes);
                if let Some(b) = els {
                    block_effects(b, reads_out, writes);
                }
            }
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

/// The classes a `class:` value can produce, when finitely many: string
/// literals and `if … then … else …` choices between them.
/// A string literal given to a URL attribute (`href: "/todos/{id}"`),
/// as `html.ui_checked_url("…")` with each hole percent-encoded by
/// `html.ui_url_part`. The literal text is checked here, at compile time,
/// against std.html's `local_url` rules: it starts with one `/` and holds
/// no space, control character or backslash. Encoded holes can't break
/// those rules, so the run-time check never fails for compiler output.
pub(super) fn string_url(parts: &[StrPart], span: Span) -> Result<Expr, (String, String)> {
    let help = "write a local path such as `\"/todos/{id}\"`, or pass an `html.LocalUrl`";
    let first = match parts.first() {
        Some(StrPart::Lit(s)) => s.as_str(),
        _ => return Err(("a URL written as a string must start with `/`".into(), help.into())),
    };
    if !first.starts_with('/') || first.starts_with("//") {
        return Err((format!("`{first}` is not a local URL: it must start with one `/`"), help.into()));
    }
    for p in parts {
        if let StrPart::Lit(s) = p {
            if let Some(c) = s.chars().find(|&c| (c as u32) <= 32 || c == '\u{7f}' || c == '\\') {
                return Err((format!("a URL can't contain {c:?}"), "percent-encode it, such as `%20` for a space".into()));
            }
        }
    }
    let call = |f: &str, arg: Expr| Expr {
        kind: ExprKind::Method {
            recv: Box::new(Expr { kind: ExprKind::Name("html".into()), span }),
            name: f.into(),
            name_span: span,
            targs: Vec::new(),
            args: vec![arg],
            named: Box::new([]),
        },
        span,
    };
    let encoded = parts
        .iter()
        .map(|p| match p {
            StrPart::Hole(h, spec) => {
                let shown = Expr { kind: ExprKind::Str(vec![StrPart::Hole(h.clone(), *spec)]), span: h.span };
                StrPart::Hole(Box::new(call("ui_url_part", shown)), None)
            }
            lit => lit.clone(),
        })
        .collect();
    Ok(call("ui_checked_url", Expr { kind: ExprKind::Str(encoded), span }))
}

pub fn finite_classes(e: &Expr, out: &mut BTreeSet<String>) -> bool {
    match &e.kind {
        ExprKind::Str(parts) if parts.iter().all(|p| matches!(p, StrPart::Lit(_))) => {
            for p in parts {
                if let StrPart::Lit(s) = p {
                    out.extend(s.split_ascii_whitespace().map(str::to_owned));
                }
            }
            true
        }
        ExprKind::IfElse(_, a, b) => finite_classes(a, out) && finite_classes(b, out),
        _ => false,
    }
}


/// Literal and operator kinds, without checking: enough to infer a state's
/// type; the checker validates the same expression independently.
pub fn expr_kind(e: &Expr, kinds: &BTreeMap<String, Kind>) -> Kind {
    match &e.kind {
        ExprKind::Int(_) => Kind::Int,
        ExprKind::Bool(_) => Kind::Bool,
        ExprKind::Str(_) => Kind::Str,
        ExprKind::Name(n) => kinds.get(n).copied().unwrap_or(Kind::Other),
        ExprKind::Unary(UnOp::Not, _) => Kind::Bool,
        ExprKind::Unary(UnOp::Neg, x) => match expr_kind(x, kinds) {
            Kind::Int => Kind::Int,
            _ => Kind::Other,
        },
        ExprKind::Binary(op, a, b) => {
            use BinOp::*;
            match op {
                Eq | Ne | Lt | Le | Gt | Ge | And | Or => Kind::Bool,
                Add | Sub | Mul | IntDiv | Mod if expr_kind(a, kinds) == Kind::Int && expr_kind(b, kinds) == Kind::Int => Kind::Int,
                _ => Kind::Other,
            }
        }
        ExprKind::IfElse(_, a, b) => {
            let (x, y) = (expr_kind(a, kinds), expr_kind(b, kinds));
            if x == y { x } else { Kind::Other }
        }
        _ => Kind::Other,
    }
}
