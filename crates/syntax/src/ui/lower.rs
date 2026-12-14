//! Lowering: each view becomes an ordinary Fastc function returning
//! `html.View`, built through std.html's balanced UI builder. The existing
//! checker then type checks every property value, child and handler, and
//! the existing backend renders it natively on the server.
//!
//! An interactive view decodes its state from the page request, runs the
//! handler the request names, computes its derived values and renders,
//! writing its state as hidden fields of the page's state form, which
//! carries it to the next request.
//!
//! A client view is lowered the same way, except that its state and event
//! come from its local request (empty on the server; in the browser, the
//! fields its root holds) and its markup marks a local root: buttons name
//! events without submitting anything, and fields stay out of the page's
//! state form and URL.

use std::collections::BTreeSet;

use super::ir::*;
use super::schema::AttrKind;
use crate::ast::*;
use crate::diag::Span;

/// The id of the page's state form (std.html `ui_state_form`).
const STATE_FORM: &str = "fc-state";

struct Lower {
    next: usize,
}

fn expr(kind: ExprKind, span: Span) -> Expr {
    Expr { kind, span }
}

fn name(n: &str, span: Span) -> Expr {
    expr(ExprKind::Name(n.into()), span)
}

fn lit(s: &str, span: Span) -> Expr {
    expr(ExprKind::Str(vec![StrPart::Lit(s.into())]), span)
}

/// `"{e}"`: the value through the language's display contract.
fn shown(e: Expr) -> Expr {
    let span = e.span;
    expr(ExprKind::Str(vec![StrPart::Hole(Box::new(e), None)]), span)
}

fn html(f: &str, args: Vec<Expr>, span: Span) -> Expr {
    expr(ExprKind::Method { recv: Box::new(name("html", span)), name: f.into(), name_span: span, targs: Vec::new(), args, named: Box::new([]) }, span)
}

fn stmt(kind: StmtKind, span: Span) -> Stmt {
    Stmt { kind, span }
}

fn set(target: &str, value: Expr, span: Span) -> Stmt {
    stmt(StmtKind::Set { name: target.into(), name_span: span, value }, span)
}

fn attr_call(a: &AttrIr) -> Expr {
    let f = match a.kind {
        AttrKind::Text | AttrKind::Enum(_) => "ui_attr",
        AttrKind::Flag => "ui_flag",
        AttrKind::Int => "ui_int",
        AttrKind::Url => "ui_url",
    };
    html(f, vec![lit(&a.name, a.span), a.value.clone()], a.span)
}

/// Rewrite `View` to std.html's type inside parameter types.
fn view_type(t: &TypeExpr) -> TypeExpr {
    match t {
        TypeExpr::Name(n, s) if n == "View" => TypeExpr::Name("html.View".into(), *s),
        TypeExpr::Opt(inner, s) => TypeExpr::Opt(Box::new(view_type(inner)), *s),
        TypeExpr::Array(inner, s) => TypeExpr::Array(Box::new(view_type(inner)), *s),
        other => other.clone(),
    }
}

impl Lower {
    fn fresh(&mut self, what: &str) -> String {
        self.next += 1;
        format!("{RESERVED_PREFIX}{what}{}", self.next)
    }

    fn nodes(&mut self, v: &ViewIr, nodes: &[Node], b: &str, out: &mut Vec<Stmt>) {
        for n in nodes {
            self.node(v, n, b, out);
        }
    }

    fn node(&mut self, v: &ViewIr, n: &Node, b: &str, out: &mut Vec<Stmt>) {
        match n {
            Node::Element(el) => {
                let span = el.span;
                let attr = |n: &str, value: Expr| html("ui_attr", vec![lit(n, span), value], span);
                let mut attrs: Vec<Expr> = el.attrs.iter().map(attr_call).collect();
                // Buttons and fields belong to the page's state form, or in
                // a client view to the view's local root.
                if let (Some(h), true) = (el.handler, v.client()) {
                    attrs.push(attr("type", lit("button", span)));
                    attrs.push(attr("data-fc-event", lit(&v.event_value(h), span)));
                } else if let Some(h) = el.handler {
                    attrs.push(attr("type", lit("submit", span)));
                    attrs.push(attr("form", lit(STATE_FORM, span)));
                    attrs.push(attr("name", lit("fc-event", span)));
                    attrs.push(attr("value", lit(&v.event_value(h), span)));
                    attrs.push(html("ui_return_to", vec![lit(&v.name, span)], span));
                }
                let bind = el.bind.map(|i| &v.binds[i]);
                if let (Some(bd), true) = (bind, v.client()) {
                    // The page reads a local field's live value (`checked`
                    // for a checkbox) when the next event runs.
                    attrs.push(attr("data-fc-field", lit(&v.field(&bd.state), span)));
                } else if let Some(bd) = bind {
                    let field = v.field(&bd.state);
                    attrs.push(attr("form", lit(STATE_FORM, span)));
                    attrs.push(attr("name", lit(&field, span)));
                    if bd.prop == "checked" {
                        // An unchecked box sends nothing; this hidden `false`
                        // precedes it, and the last value given wins.
                        let hidden = expr(ExprKind::Array(vec![attr("type", lit("hidden", span)), attr("form", lit(STATE_FORM, span)), attr("name", lit(&field, span)), attr("value", lit("false", span))]), span);
                        out.push(set(b, html("ui_void", vec![name(b, span), lit("input", span), hidden], span), span));
                        attrs.push(attr("value", lit("true", span)));
                    }
                }
                let list = expr(ExprKind::Array(attrs), span);
                let open = if el.void { "ui_void" } else { "ui_open" };
                out.push(set(b, html(open, vec![name(b, span), lit(el.tag, span), list], span), span));
                if !el.void {
                    if let (Some(bd), "textarea") = (bind, el.tag) {
                        out.push(set(b, html("ui_put", vec![name(&bd.state, bd.span), name(b, span)], span), span));
                    }
                    self.nodes(v, &el.children, b, out);
                    out.push(set(b, html("ui_close", vec![name(b, span)], span), span));
                }
            }
            Node::Value { expr: e, span } => {
                out.push(set(b, html("ui_put", vec![e.clone(), name(b, *span)], *span), *span));
            }
            Node::Component(c) => {
                let span = c.span;
                let mut args: Vec<Arg> = c.args.iter().map(|(n, s, e)| Arg { label: Some((n.clone(), *s)), spread: false, value: e.clone() }).collect();
                if c.request {
                    args.push(Arg { label: Some((REQUEST_PARAM.into(), span)), spread: false, value: name(REQUEST_PARAM, span) });
                }
                if let Some(children) = &c.children {
                    let cb = self.fresh("c");
                    out.push(stmt(StmtKind::Let { name: cb.clone(), name_span: span, mutable: true, ty: None, value: html("ui_builder", vec![], span) }, span));
                    self.nodes(v, children, &cb, out);
                    args.push(Arg { label: Some(("children".into(), span)), spread: false, value: html("ui_finish", vec![name(&cb, span)], span) });
                }
                let call = expr(ExprKind::Call { name: c.view.clone(), name_span: span, targs: Vec::new(), args }, span);
                out.push(set(b, html("ui_put", vec![call, name(b, span)], span), span));
            }
            Node::If { cond, then, els, span } => {
                let mut t = Vec::new();
                self.nodes(v, then, b, &mut t);
                let els = els.as_ref().map(|e| {
                    let mut x = Vec::new();
                    self.nodes(v, e, b, &mut x);
                    Box::new(Else::Block(Block { stmts: x, span: *span }))
                });
                out.push(stmt(StmtKind::If { cond: cond.clone(), then: Block { stmts: t, span: *span }, els }, *span));
            }
            Node::For { name: var, iter, key, body, empty, span } => {
                let span = *span;
                let items = self.fresh("items");
                let keys = self.fresh("keys");
                let key_text = self.fresh("key");
                out.push(set(&items, iter.clone(), iter.span));
                let map_ty = TypeExpr::Map(Box::new(TypeExpr::Name("str".into(), span)), Box::new(TypeExpr::Name("bool".into(), span)), span);
                out.push(stmt(StmtKind::Let { name: keys.clone(), name_span: span, mutable: true, ty: Some(map_ty), value: expr(ExprKind::Map(vec![]), span) }, span));
                let count = empty.as_ref().map(|_| self.fresh("count"));
                if let Some(c) = &count {
                    out.push(stmt(StmtKind::Let { name: c.clone(), name_span: span, mutable: true, ty: None, value: expr(ExprKind::Int(0), span) }, span));
                }
                let mut each = vec![set(&key_text, shown(key.clone()), key.span)];
                let contains = expr(ExprKind::Method { recv: Box::new(name(&keys, span)), name: "contains".into(), name_span: span, targs: Vec::new(), args: vec![name(&key_text, span)], named: Box::new([]) }, span);
                let panic = expr(ExprKind::Call { name: "panic".into(), name_span: key.span, targs: Vec::new(), args: vec![Arg { label: None, spread: false, value: lit("duplicate key in a keyed UI loop", key.span) }] }, key.span);
                each.push(stmt(StmtKind::If { cond: contains, then: Block { stmts: vec![stmt(StmtKind::Expr(panic), key.span)], span }, els: None }, span));
                let index = expr(ExprKind::Index(Box::new(name(&keys, span)), Box::new(name(&key_text, span))), span);
                each.push(stmt(StmtKind::Assign { target: index, op: None, value: expr(ExprKind::Bool(true), span) }, span));
                if let Some(c) = &count {
                    each.push(stmt(StmtKind::Assign { target: name(c, span), op: Some(BinOp::Add), value: expr(ExprKind::Int(1), span) }, span));
                }
                self.nodes(v, body, b, &mut each);
                let pat = Pat { kind: PatKind::Bind(var.clone()), span };
                out.push(stmt(StmtKind::For { pat, iter: name(&items, span), body: Block { stmts: each, span } }, span));
                if let (Some(c), Some(empty)) = (&count, empty) {
                    let mut e = Vec::new();
                    self.nodes(v, empty, b, &mut e);
                    let cond = expr(ExprKind::Binary(BinOp::Eq, Box::new(name(c, span)), Box::new(expr(ExprKind::Int(0), span))), span);
                    out.push(stmt(StmtKind::If { cond, then: Block { stmts: e, span }, els: None }, span));
                }
            }
            Node::Match { scrut, arms, span } => {
                let arms = arms
                    .iter()
                    .map(|(pat, guard, body)| {
                        let mut x = Vec::new();
                        self.nodes(v, body, b, &mut x);
                        Arm { pat: pat.clone(), guard: guard.clone(), body: ArmBody::Block(Block { stmts: x, span: *span }), span: *span }
                    })
                    .collect();
                out.push(stmt(StmtKind::Expr(expr(ExprKind::Match { scrut: Box::new(scrut.clone()), arms }, *span)), *span));
            }
        }
    }
}

/// What a handler function needs: the parameters and state its body and
/// derived values read, and the state it writes, in declaration order.
struct HandlerShape<'a> {
    params: Vec<&'a crate::ast::Param>,
    states: Vec<&'a StateIr>,
    derives: Vec<&'a DeriveIr>,
    written: Vec<&'a StateIr>,
}

fn handler_shape<'a>(v: &'a ViewIr, h: &HandlerIr) -> HandlerShape<'a> {
    let mut body_reads = BTreeSet::new();
    let mut writes = BTreeSet::new();
    block_effects(&h.body, &mut body_reads, &mut writes);
    let derives = derives_for(v, &body_reads);
    let mut needed = body_reads;
    for d in &derives {
        needed.extend(d.reads.iter().cloned());
    }
    HandlerShape {
        params: v.params.iter().filter(|p| needed.contains(&p.name)).collect(),
        states: v.states.iter().filter(|s| needed.contains(&s.name) || h.writes.contains(&s.name)).collect(),
        derives,
        written: v.states.iter().filter(|s| h.writes.contains(&s.name)).collect(),
    }
}

fn input_name(s: &StateIr, written: bool) -> String {
    if written { format!("{RESERVED_PREFIX}in_{}", s.name) } else { s.name.clone() }
}

/// The view's call of a handler function, assigning the state it returns.
fn handler_call(v: &ViewIr, h: &HandlerIr) -> Vec<Stmt> {
    let span = h.span;
    let shape = handler_shape(v, h);
    let mut args: Vec<Arg> = shape.params.iter().map(|p| Arg { label: None, spread: false, value: name(&p.name, span) }).collect();
    args.extend(shape.states.iter().map(|s| Arg { label: None, spread: false, value: name(&s.name, span) }));
    let call = expr(ExprKind::Call { name: v.handler_function(h.id), name_span: span, targs: Vec::new(), args }, span);
    let assign = |target: &str, value: Expr| stmt(StmtKind::Assign { target: name(target, span), op: None, value }, span);
    match shape.written.as_slice() {
        [] => vec![stmt(StmtKind::Expr(call), span)],
        [one] => vec![assign(&one.name, call)],
        many => {
            let result = format!("{RESERVED_PREFIX}result");
            let mut out = vec![set(&result, call, span)];
            for (i, s) in many.iter().enumerate() {
                let field = expr(ExprKind::Field { base: Box::new(name(&result, span)), name: i.to_string(), name_span: span }, span);
                out.push(assign(&s.name, field));
            }
            out
        }
    }
}

/// Each handler becomes a function from the state it reads to the state it
/// writes. It runs on a GET request, so the checker requires it to have no
/// effect but computing that state: no output, no C calls (files, network,
/// databases, processes) and no calls it can't follow.
pub fn lower_handlers(v: &ViewIr) -> Vec<FnDecl> {
    v.handlers
        .iter()
        .map(|h| {
            let span = h.body.span;
            let shape = handler_shape(v, h);
            let mut params: Vec<Param> = shape.params.iter().map(|p| Param { name: p.name.clone(), span: p.span, ty: view_type(&p.ty), default: None, borrow: None, mutable: None }).collect();
            let mut body = Vec::new();
            for s in &shape.states {
                let written = h.writes.contains(&s.name);
                let ty = TypeExpr::Name(s.kind.name().into(), s.span);
                params.push(Param { name: input_name(s, written), span: s.span, ty: ty.clone(), default: None, borrow: None, mutable: None });
                if written {
                    body.push(stmt(StmtKind::Let { name: s.name.clone(), name_span: s.span, mutable: true, ty: Some(ty), value: name(&input_name(s, true), s.span) }, s.span));
                }
            }
            for d in &shape.derives {
                body.push(set(&d.name, d.value.clone(), d.span));
            }
            body.extend(h.body.stmts.iter().cloned());
            let ret = match shape.written.as_slice() {
                [] => None,
                [one] => {
                    body.push(stmt(StmtKind::Expr(name(&one.name, span)), span));
                    Some(TypeExpr::Name(one.kind.name().into(), span))
                }
                many => {
                    body.push(stmt(StmtKind::Expr(expr(ExprKind::Tuple(many.iter().map(|s| name(&s.name, span)).collect()), span)), span));
                    Some(TypeExpr::Tuple(many.iter().map(|s| TypeExpr::Name(s.kind.name().into(), span)).collect(), span))
                }
            };
            FnDecl {
                synchronous: false,
                asynchronous: false,
                name: v.handler_function(h.id),
                name_span: h.span,
                generics: Vec::new(),
                params,
                ret,
                fails: None,
                body: FnBody::Block(Block { stmts: body, span }),
                builtin: None,
                span: h.span,
            }
        })
        .collect()
}

fn state_decoder(kind: Kind) -> &'static str {
    match kind {
        Kind::Int => "ui_int_state",
        Kind::Bool => "ui_bool_state",
        _ => "ui_str_state",
    }
}

fn function(name: String, name_span: Span, params: Vec<Param>, body: Vec<Stmt>, span: Span) -> FnDecl {
    FnDecl {
        synchronous: false,
        asynchronous: false,
        name,
        name_span,
        generics: Vec::new(),
        params,
        ret: Some(TypeExpr::Name("html.View".into(), name_span)),
        fails: None,
        body: FnBody::Block(Block { stmts: body, span }),
        builtin: None,
        span,
    }
}

/// The view's functions: one, or for a client view its body function and
/// the function of the view's name that calls it with an empty local
/// request, as the server's first rendering does.
pub fn lower_view(v: &ViewIr) -> Vec<FnDecl> {
    let span = v.span;
    let mut l = Lower { next: 0 };
    let mut body = Vec::new();
    let request = || name(v.request_param(), span);
    for s in &v.states {
        let ty = TypeExpr::Name(s.kind.name().into(), s.span);
        let value = html(state_decoder(s.kind), vec![request(), lit(&v.field(&s.name), s.span), s.init.clone()], s.span);
        body.push(stmt(StmtKind::Let { name: s.name.clone(), name_span: s.span, mutable: s.written, ty: Some(ty), value }, s.span));
    }
    // The request names at most one handler; it runs on the state the
    // request carried, before derived values are computed for rendering,
    // and only when its button would have been rendered and enabled.
    if !v.handlers.is_empty() {
        let event = format!("{RESERVED_PREFIX}event");
        body.push(set(&event, html("ui_event", vec![request()], span), span));
        let mut chain: Option<Stmt> = None;
        for h in v.handlers.iter().rev() {
            let mut guard_reads = BTreeSet::new();
            for g in &h.guards {
                reads(g, &mut guard_reads);
            }
            let mut stmts: Vec<Stmt> = derives_for(v, &guard_reads).into_iter().map(|d| set(&d.name, d.value.clone(), d.span)).collect();
            let run = handler_call(v, h);
            let guard = h.guards.iter().cloned().reduce(|a, g| {
                let span = a.span.to(g.span);
                expr(ExprKind::Binary(BinOp::And, Box::new(a), Box::new(g)), span)
            });
            match guard {
                Some(cond) => stmts.push(stmt(StmtKind::If { cond, then: Block { stmts: run, span: h.body.span }, els: None }, h.span)),
                None => stmts.extend(run),
            }
            let cond = expr(ExprKind::Binary(BinOp::Eq, Box::new(name(&event, h.span)), Box::new(lit(&v.event_value(h.id), h.span))), h.span);
            let els = chain.take().map(|s| Box::new(Else::If(Box::new(s))));
            chain = Some(stmt(StmtKind::If { cond, then: Block { stmts, span: h.body.span }, els }, h.span));
        }
        body.extend(chain);
    }
    for d in &v.derives {
        body.push(set(&d.name, d.value.clone(), d.span));
    }
    let b = format!("{RESERVED_PREFIX}b");
    body.push(stmt(StmtKind::Let { name: b.clone(), name_span: span, mutable: true, ty: None, value: html("ui_builder", vec![], span) }, span));
    if v.client() {
        // The root carries the parameters the browser renders it with.
        let pairs = v.params.iter().flat_map(|p| [lit(&p.name, p.span), shown(name(&p.name, p.span))]).collect();
        body.push(set(&b, html("ui_local_open", vec![name(&b, span), lit(&v.name, span), expr(ExprKind::Array(pairs), span)], span), span));
    } else if v.interactive() {
        body.push(set(&b, html("ui_view_open", vec![name(&b, span), lit(&v.name, span)], span), span));
    }
    if v.interactive() {
        let record = if v.client() { "ui_local_state" } else { "ui_state" };
        for s in &v.states {
            let hidden = expr(ExprKind::Bool(!s.always_rendered), s.span);
            body.push(set(&b, html(record, vec![name(&b, span), lit(&v.field(&s.name), s.span), shown(name(&s.name, s.span)), hidden], s.span), s.span));
        }
    }
    l.nodes(v, &v.body, &b, &mut body);
    if v.interactive() {
        body.push(set(&b, html("ui_close", vec![name(&b, span)], span), span));
    }
    body.push(stmt(StmtKind::Expr(html("ui_finish", vec![name(&b, span)], span)), span));
    let mut params: Vec<Param> = v.params.iter().map(|p| Param { name: p.name.clone(), span: p.span, ty: view_type(&p.ty), default: p.default.clone(), borrow: p.borrow, mutable: None }).collect();
    let request_ty = TypeExpr::Name("html.UiRequest".into(), v.name_span);
    let empty_request = html("ui_request", vec![lit("", v.name_span)], v.name_span);
    if v.request {
        params.push(Param { name: REQUEST_PARAM.into(), span: v.name_span, ty: request_ty.clone(), default: Some(empty_request.clone()), borrow: None, mutable: None });
    }
    if !v.client() {
        return vec![function(v.name.clone(), v.name_span, params, body, span)];
    }
    let inner = format!("{CLIENT_PREFIX}{}", v.name);
    let mut inner_params: Vec<Param> = params.iter().map(|p| Param { default: None, ..p.clone() }).collect();
    inner_params.push(Param { name: LOCAL_PARAM.into(), span: v.name_span, ty: request_ty.clone(), default: None, borrow: None, mutable: None });
    let mut args: Vec<Arg> = params.iter().map(|p| Arg { label: None, spread: false, value: name(&p.name, v.name_span) }).collect();
    args.push(Arg { label: None, spread: false, value: name(LOCAL_PARAM, v.name_span) });
    let call = expr(ExprKind::Call { name: inner.clone(), name_span: v.name_span, targs: Vec::new(), args }, v.name_span);
    params.push(Param { name: LOCAL_PARAM.into(), span: v.name_span, ty: request_ty, default: Some(empty_request), borrow: None, mutable: None });
    vec![
        function(inner, v.name_span, inner_params, body, span),
        function(v.name.clone(), v.name_span, params, vec![stmt(StmtKind::Expr(call), span)], span),
    ]
}
