//! Lowering: each view becomes an ordinary Fastc function returning
//! `html.View`, built through std.html's balanced UI builder. The existing
//! checker then type checks every property value, child and handler, and
//! the existing backend renders it natively on the server.

use super::ast::Execution;
use super::ir::*;
use super::schema::AttrKind;
use crate::ast::*;
use crate::diag::Span;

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
    expr(ExprKind::Method { recv: Box::new(name("html", span)), name: f.into(), name_span: span, args, named: Box::new([]) }, span)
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
                let mut attrs: Vec<Expr> = el.attrs.iter().map(attr_call).collect();
                if el.root && v.execution == Execution::Client {
                    attrs.push(html("ui_attr", vec![lit("data-fc-view", span), lit(&v.name, span)], span));
                    for (i, s) in v.states.iter().enumerate() {
                        attrs.push(html("ui_attr", vec![lit(&format!("data-fc-s{i}"), span), shown(name(&s.name, s.span))], span));
                    }
                    for (i, c) in v.consts.iter().enumerate() {
                        attrs.push(html("ui_attr", vec![lit(&format!("data-fc-c{i}"), span), shown(name(&c.name, span))], span));
                    }
                }
                if let Some(m) = el.marker {
                    attrs.push(html("ui_attr", vec![lit("data-fc-x", span), lit(&m.to_string(), span)], span));
                }
                let list = expr(ExprKind::Array(attrs), span);
                let open = if el.void { "ui_void" } else { "ui_open" };
                out.push(set(b, html(open, vec![name(b, span), lit(el.tag, span), list], span), span));
                if !el.void {
                    self.nodes(v, &el.children, b, out);
                    out.push(set(b, html("ui_close", vec![name(b, span)], span), span));
                }
            }
            Node::Value { expr: e, marker, span, .. } => {
                let span = *span;
                if let Some(m) = marker {
                    let attrs = expr(ExprKind::Array(vec![html("ui_attr", vec![lit("data-fc-x", span), lit(&m.to_string(), span)], span)]), span);
                    out.push(set(b, html("ui_open", vec![name(b, span), lit("span", span), attrs], span), span));
                    out.push(set(b, html("ui_put", vec![e.clone(), name(b, span)], span), span));
                    out.push(set(b, html("ui_close", vec![name(b, span)], span), span));
                } else {
                    out.push(set(b, html("ui_put", vec![e.clone(), name(b, span)], span), span));
                }
            }
            Node::Component(c) => {
                let span = c.span;
                let mut args: Vec<Arg> = c.args.iter().map(|(n, s, e)| Arg { label: Some((n.clone(), *s)), spread: false, value: e.clone() }).collect();
                if let Some(children) = &c.children {
                    let cb = self.fresh("c");
                    out.push(stmt(StmtKind::Let { name: cb.clone(), name_span: span, mutable: true, ty: None, value: html("ui_builder", vec![], span) }, span));
                    self.nodes(v, children, &cb, out);
                    args.push(Arg { label: Some(("children".into(), span)), spread: false, value: html("ui_finish", vec![name(&cb, span)], span) });
                }
                let call = expr(ExprKind::Call { name: c.view.clone(), name_span: span, args }, span);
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
                let contains = expr(ExprKind::Method { recv: Box::new(name(&keys, span)), name: "contains".into(), name_span: span, args: vec![name(&key_text, span)], named: Box::new([]) }, span);
                let panic = expr(ExprKind::Call { name: "panic".into(), name_span: key.span, args: vec![Arg { label: None, spread: false, value: lit("duplicate key in a keyed UI loop", key.span) }] }, key.span);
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

pub fn lower_view(v: &ViewIr) -> FnDecl {
    let span = v.span;
    let mut l = Lower { next: 0 };
    let mut body = Vec::new();
    for s in &v.states {
        let ty = TypeExpr::Name(s.kind.name().into(), s.span);
        body.push(stmt(StmtKind::Let { name: s.name.clone(), name_span: s.span, mutable: s.written, ty: Some(ty), value: s.init.clone() }, s.span));
    }
    for d in &v.derives {
        body.push(set(&d.name, d.value.clone(), d.span));
    }
    let b = format!("{RESERVED_PREFIX}b");
    body.push(stmt(StmtKind::Let { name: b.clone(), name_span: span, mutable: true, ty: None, value: html("ui_builder", vec![], span) }, span));
    l.nodes(v, &v.body, &b, &mut body);
    // Handlers run in the browser; their statements are type checked here,
    // in code the C compiler removes.
    for h in &v.handlers {
        if let HandlerBody::Stmts(block) = &h.body {
            body.push(stmt(StmtKind::If { cond: expr(ExprKind::Bool(false), h.span), then: block.clone(), els: None }, h.span));
        }
    }
    body.push(stmt(StmtKind::Expr(html("ui_finish", vec![name(&b, span)], span)), span));
    let params = v.params.iter().map(|p| Param { name: p.name.clone(), span: p.span, ty: view_type(&p.ty), default: p.default.clone() }).collect();
    FnDecl {
        synchronous: false,
        asynchronous: false,
        name: v.name.clone(),
        name_span: v.name_span,
        generics: Vec::new(),
        params,
        ret: Some(TypeExpr::Name("html.View".into(), v.name_span)),
        fails: None,
        body: FnBody::Block(Block { stmts: body, span }),
        builtin: None,
        span,
    }
}
