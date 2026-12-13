//! Typed UI intermediate representation: views after name resolution
//! against the file's views and the versioned web schema. Rendering
//! (lower.rs), browser code (client.rs) and agent facts (facts.rs) are all
//! derived from this one representation.

use std::collections::{BTreeMap, BTreeSet};

use super::ast::*;
use super::schema::{self, AttrKind, Property};
use crate::ast::*;
use crate::diag::{Diagnostic, Span};

/// What the compiler knows about a value's type before checking. Values of
/// `Other` kinds are still fully type checked once lowered; they just can't
/// cross into generated browser code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Int,
    Bool,
    Str,
    View,
    Other,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Int => "int",
            Kind::Bool => "bool",
            Kind::Str => "str",
            Kind::View => "View",
            Kind::Other => "unknown",
        }
    }
    pub fn scalar(self) -> bool {
        matches!(self, Kind::Int | Kind::Bool | Kind::Str)
    }
}

/// Most state variables one view may hold: change sets are bit masks.
pub const MAX_STATES: usize = 30;

#[derive(Clone, Debug)]
pub struct Module {
    pub views: Vec<ViewIr>,
}

#[derive(Clone, Debug)]
pub struct ViewIr {
    pub name: String,
    pub name_span: Span,
    pub span: Span,
    pub params: Vec<Param>,
    pub declared: Option<Execution>,
    pub execution: Execution,
    pub states: Vec<StateIr>,
    pub derives: Vec<DeriveIr>,
    /// Parameters and server-computed derived values that browser code
    /// reads; their values are serialized on the view's root element.
    pub consts: Vec<ConstIr>,
    pub body: Vec<Node>,
    pub handlers: Vec<HandlerIr>,
    pub targets: Vec<Target>,
    pub classes: BTreeSet<String>,
    pub elements: BTreeSet<String>,
    pub components: BTreeSet<String>,
    /// Number of element markers allocated for browser updates.
    pub markers: usize,
}

#[derive(Clone, Debug)]
pub struct StateIr {
    pub name: String,
    pub kind: Kind,
    pub init: Expr,
    pub written: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct DeriveIr {
    pub name: String,
    pub value: Expr,
    pub reads: BTreeSet<String>,
    /// Reads state, directly or through another derived value.
    pub reactive: bool,
    pub kind: Kind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ConstIr {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct HandlerIr {
    pub id: usize,
    pub path: String,
    pub event: &'static str,
    pub body: HandlerBody,
    pub writes: BTreeSet<String>,
    pub reads: BTreeSet<String>,
    pub marker: usize,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum HandlerBody {
    Stmts(Block),
    /// A `bind`: copy the element's `value` or `checked` into the state.
    Bind { state: String, prop: &'static str },
}

#[derive(Clone, Debug)]
pub struct Target {
    pub id: usize,
    pub marker: usize,
    pub path: String,
    pub action: TargetAction,
    pub reads: BTreeSet<String>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TargetAction {
    /// Replace the element's text with these pieces.
    Text(Vec<TextPiece>),
    Attr { name: String, kind: AttrKind, value: Expr },
    /// Keep a bound control's `value` or `checked` property in step.
    Bind { prop: &'static str, state: String },
}

#[derive(Clone, Debug)]
pub enum TextPiece {
    Lit(String),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub enum Node {
    Element(ElementIr),
    Component(ComponentIr),
    Value { expr: Expr, reactive: bool, marker: Option<usize>, span: Span },
    If { cond: Expr, then: Vec<Node>, els: Option<Vec<Node>>, span: Span },
    For { name: String, iter: Expr, key: Expr, body: Vec<Node>, empty: Option<Vec<Node>>, span: Span },
    Match { scrut: Expr, arms: Vec<(Pat, Option<Expr>, Vec<Node>)>, span: Span },
}

#[derive(Clone, Debug)]
pub struct ElementIr {
    pub tag: &'static str,
    pub void: bool,
    pub path: String,
    pub attrs: Vec<AttrIr>,
    pub events: Vec<usize>,
    pub marker: Option<usize>,
    /// The mounted root of a client view.
    pub root: bool,
    pub children: Vec<Node>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct AttrIr {
    pub name: String,
    pub kind: AttrKind,
    pub value: Expr,
    pub reactive: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ComponentIr {
    pub view: String,
    pub path: String,
    pub args: Vec<(String, Span, Expr)>,
    pub children: Option<Vec<Node>>,
    pub span: Span,
}

/// Names a reserved prefix keeps free for generated code.
pub const RESERVED_PREFIX: &str = "ui__";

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
            ExprKind::Array(xs) | ExprKind::Tuple(xs) => work.extend(xs),
            ExprKind::Map(kv) => {
                for (k, v) in kv {
                    work.push(k);
                    work.push(v);
                }
            }
            ExprKind::Lambda { params, body } => {
                let mut inner = BTreeSet::new();
                reads(body, &mut inner);
                for (p, _) in params {
                    inner.remove(p);
                }
                out.extend(inner);
            }
            ExprKind::Unary(_, x) | ExprKind::Try(x) => work.push(x),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                work.push(a);
                work.push(b);
            }
            ExprKind::Range { start, end, .. } => {
                work.push(start);
                work.push(end);
            }
            ExprKind::Call { args, .. } => work.extend(args.iter().map(|a| &a.value)),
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
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::None | ExprKind::Error => {}
        }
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
                    Some(Else::If(s)) => block_effects(&Block { stmts: vec![s.clone()], span: s.span }, reads_out, writes),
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
            StmtKind::Destructure { value, .. } => reads(value, reads_out),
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

/// A view's signature, for resolving uses of it.
struct Sig<'a> {
    params: &'a [Param],
}

struct Cx<'a> {
    sigs: &'a BTreeMap<String, Sig<'a>>,
    diags: &'a mut Vec<Diagnostic>,
    view: ViewIr,
    /// Names whose values change in the browser: state and reactive derives.
    reactive: BTreeSet<String>,
    /// Every view-level name: parameters, state and derived values.
    view_names: BTreeSet<String>,
    kinds: BTreeMap<String, Kind>,
    /// Inside a component's children, a loop or a conditional: browser
    /// updates can't reach here.
    static_depth: usize,
}

impl Cx<'_> {
    fn err(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        if self.diags.len() < 128 {
            let help = help.into();
            let d = Diagnostic::new(span, msg);
            self.diags.push(if help.is_empty() { d } else { d.help(help) });
        }
    }

    fn reads_reactive(&self, e: &Expr) -> BTreeSet<String> {
        let mut r = BTreeSet::new();
        reads(e, &mut r);
        r.retain(|n| self.reactive.contains(n));
        r
    }

    fn marker(&mut self) -> usize {
        self.view.markers += 1;
        self.view.markers - 1
    }

    fn bind_local(&mut self, name: &str, span: Span) {
        if self.view_names.contains(name) {
            self.err(span, format!("`{name}` shadows a parameter, state or derived value of this view"), "pick another name");
        }
        if name.starts_with(RESERVED_PREFIX) {
            self.err(span, format!("names starting with `{RESERVED_PREFIX}` are reserved for generated code"), "pick another name");
        }
    }

    fn pat_binds(&mut self, p: &Pat) {
        match &p.kind {
            PatKind::Bind(n) => self.bind_local(n, p.span),
            PatKind::Variant { fields, .. } => {
                for f in fields {
                    match &f.pat {
                        Some(p) => self.pat_binds(p),
                        None if !f.name.is_empty() => self.bind_local(&f.name, f.span),
                        None => {}
                    }
                }
            }
            PatKind::Or(ps) | PatKind::Tuple(ps) => {
                for p in ps {
                    self.pat_binds(p);
                }
            }
            _ => {}
        }
    }

    fn block(&mut self, b: &UiBlock, path: &str) -> Vec<Node> {
        let mut out = Vec::new();
        let mut index = 0usize;
        for item in &b.items {
            match item {
                UiItem::State { span, .. } | UiItem::Derive { span, .. } => {
                    self.err(*span, "`state` and `derive` belong at the top of a view's body", "move the declaration to the start of the view");
                }
                _ => {
                    let child_path = format!("{path}/{index}");
                    index += 1;
                    if let Some(n) = self.item(item, &child_path) {
                        out.push(n);
                    }
                }
            }
        }
        out
    }

    fn item(&mut self, item: &UiItem, path: &str) -> Option<Node> {
        match item {
            UiItem::State { .. } | UiItem::Derive { .. } => None,
            UiItem::Expr(e) => Some(self.value(e.clone())),
            UiItem::Node(n) => self.node(n, path),
            UiItem::If { cond, then, els, span } => {
                self.structural(cond, "`if`");
                self.static_depth += 1;
                let then = self.block(then, &format!("{path}.then"));
                let els = els.as_ref().map(|b| self.block(b, &format!("{path}.else")));
                self.static_depth -= 1;
                Some(Node::If { cond: cond.clone(), then, els, span: *span })
            }
            UiItem::For { name, name_span, iter, key, body, empty, span } => {
                self.structural(iter, "`for`");
                self.bind_local(name, *name_span);
                self.static_depth += 1;
                let body = self.block(body, &format!("{path}.each"));
                let empty = empty.as_ref().map(|b| self.block(b, &format!("{path}.empty")));
                self.static_depth -= 1;
                Some(Node::For { name: name.clone(), iter: iter.clone(), key: key.clone(), body, empty, span: *span })
            }
            UiItem::Match { scrut, arms, span } => {
                self.structural(scrut, "`match`");
                self.static_depth += 1;
                let mut out = Vec::new();
                for (i, a) in arms.iter().enumerate() {
                    self.pat_binds(&a.pat);
                    if let Some(g) = &a.guard {
                        self.structural(g, "`match` guard");
                    }
                    out.push((a.pat.clone(), a.guard.clone(), self.block(&a.body, &format!("{path}.arm{i}"))));
                }
                self.static_depth -= 1;
                Some(Node::Match { scrut: scrut.clone(), arms: out, span: *span })
            }
        }
    }

    /// Structure (conditionals, loops) is rendered once on the server.
    fn structural(&mut self, e: &Expr, what: &str) {
        let r = self.reads_reactive(e);
        if let Some(n) = r.iter().next() {
            self.err(e.span, format!("{what} over state `{n}` would need browser re-rendering, which is not supported yet"),
                "render both branches and toggle one with a reactive `hidden:` property");
        }
    }

    fn value(&mut self, e: Expr) -> Node {
        let reactive = !self.reads_reactive(&e).is_empty();
        if reactive && self.static_depth > 0 {
            let n = self.reads_reactive(&e).into_iter().next().unwrap_or_default();
            self.err(e.span, format!("state `{n}` can't be displayed inside a conditional, loop or view's children yet"),
                "move the value to an element directly inside the view");
        }
        let span = e.span;
        Node::Value { expr: e, reactive, marker: None, span }
    }

    fn node(&mut self, n: &UiNode, path: &str) -> Option<Node> {
        if self.sigs.contains_key(&n.name) {
            return self.component(n, path);
        }
        if let Some(el) = schema::element(&n.name) {
            return self.element(el, n, path);
        }
        // An ordinary call: parentheses, no block, plain arguments.
        if let (Some(args), None) = (&n.args, &n.block) {
            let mut call_args = Vec::new();
            for a in args {
                match (&a.path, &a.value) {
                    (None, UiValue::Expr(e)) => call_args.push(Arg { label: None, spread: false, value: e.clone() }),
                    (Some(p), UiValue::Expr(e)) if p.len() == 1 => {
                        call_args.push(Arg { label: Some(p[0].clone()), spread: false, value: e.clone() })
                    }
                    _ => {
                        self.err(a.span, format!("`{}` is not an element or view, so it can't take handlers, bindings or dotted properties", n.name),
                            "declare a view, or use an element from the web schema");
                        return None;
                    }
                }
            }
            let e = Expr { kind: ExprKind::Call { name: n.name.clone(), name_span: n.name_span, args: call_args }, span: n.span };
            return Some(self.value(e));
        }
        self.err(n.name_span, format!("`{}` is not a view in this file or an element of {}", n.name, schema::SCHEMA_VERSION),
            "declare `view` with that name, or use a listed HTML element such as `div` or `section`");
        None
    }

    fn component(&mut self, n: &UiNode, path: &str) -> Option<Node> {
        let params = self.sigs[&n.name].params;
        let mut given: Vec<(String, Span, Expr)> = Vec::new();
        let mut position = 0usize;
        let mut ok = true;
        for a in n.args.iter().flatten() {
            let (name, value) = match (&a.path, &a.value) {
                (_, UiValue::Handler(b)) => {
                    self.err(b.span, "handler properties on views are not supported yet", "put the handler on an element inside the view");
                    ok = false;
                    continue;
                }
                (_, UiValue::Bind(_, s)) => {
                    self.err(*s, "bindings to views are not supported yet", "bind an element's `value` inside the view that owns the state");
                    ok = false;
                    continue;
                }
                (Some(p), UiValue::Expr(e)) => {
                    if p.len() != 1 {
                        self.err(a.span, format!("view `{}` takes plain parameter names, not dotted properties", n.name), "");
                        ok = false;
                        continue;
                    }
                    if !params.iter().any(|q| q.name == p[0].0) {
                        let names: Vec<_> = params.iter().map(|q| q.name.as_str()).collect();
                        self.err(p[0].1, format!("view `{}` has no parameter `{}`", n.name, p[0].0),
                            if names.is_empty() { "it takes no parameters".to_string() } else { format!("it takes: {}", names.join(", ")) });
                        ok = false;
                        continue;
                    }
                    (p[0].0.clone(), e.clone())
                }
                (None, UiValue::Expr(e)) => {
                    if !given.is_empty() && given.len() != position {
                        self.err(a.span, "a value by position can't follow a named one", "put the values by position first");
                        ok = false;
                        continue;
                    }
                    // Punning: `Card(account)` gives `account: account` when a
                    // parameter has exactly that name.
                    let pun = match &e.kind {
                        ExprKind::Name(v) if params.iter().filter(|q| &q.name == v).count() == 1 => Some(v.clone()),
                        _ => None,
                    };
                    let name = match pun {
                        Some(v) => v,
                        None => match params.get(position) {
                            Some(q) => q.name.clone(),
                            None => {
                                self.err(a.span, format!("view `{}` takes {} parameter(s)", n.name, params.len()), "remove the extra value");
                                ok = false;
                                continue;
                            }
                        },
                    };
                    position += 1;
                    (name, e.clone())
                }
            };
            if given.iter().any(|(g, _, _)| *g == name) {
                self.err(a.span, format!("parameter `{name}` is given twice"), "give each parameter once");
                ok = false;
                continue;
            }
            if !self.reads_reactive(&value).is_empty() {
                self.err(value.span, "state can't be passed to a view yet: views render once on the server", "display the state in an element of this view");
                ok = false;
            }
            given.push((name, a.span, value));
        }
        let mut children = None;
        if let Some(b) = &n.block {
            match params.iter().find(|q| q.name == "children") {
                None => {
                    self.err(b.span, format!("view `{}` has no children slot", n.name), "declare a `children: View` parameter to accept a trailing block");
                    ok = false;
                }
                Some(q) if type_kind(&q.ty) != Kind::View => {
                    self.err(b.span, format!("the `children` parameter of `{}` is not a View", n.name), "declare it as `children: View`");
                    ok = false;
                }
                Some(_) if given.iter().any(|(g, _, _)| g == "children") => {
                    self.err(b.span, "the children slot is given twice: as a property and as a trailing block", "keep one of them");
                    ok = false;
                }
                Some(_) => {
                    self.static_depth += 1;
                    children = Some(self.block(b, &format!("{path}.children")));
                    self.static_depth -= 1;
                }
            }
        }
        for q in params {
            let present = given.iter().any(|(g, _, _)| *g == q.name) || (q.name == "children" && children.is_some());
            if !present && q.default.is_none() {
                self.err(n.name_span, format!("view `{}` needs parameter `{}`", n.name, q.name), format!("add `{}: …`", q.name));
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        self.view.components.insert(n.name.clone());
        Some(Node::Component(ComponentIr { view: n.name.clone(), path: path.into(), args: given, children, span: n.span }))
    }

    fn element(&mut self, el: &'static schema::Element, n: &UiNode, path: &str) -> Option<Node> {
        self.view.elements.insert(el.tag.into());
        let mut attrs: Vec<AttrIr> = Vec::new();
        let mut events: Vec<usize> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut marker: Option<usize> = None;
        let mut pending_targets: Vec<(TargetAction, BTreeSet<String>, Span)> = Vec::new();
        let mut pending_handlers: Vec<(&'static str, HandlerBody, BTreeSet<String>, BTreeSet<String>, Span)> = Vec::new();
        for a in n.args.iter().flatten() {
            let (path_words, path_span): (Vec<String>, Span) = match &a.path {
                Some(p) => (p.iter().map(|(w, _)| w.clone()).collect(), p[0].1.to(p[p.len() - 1].1)),
                None => match &a.value {
                    // Punning: `button(disabled)` means `disabled: disabled`.
                    UiValue::Expr(Expr { kind: ExprKind::Name(v), span }) if schema::property(el, &[v.as_str()]).is_some() => (vec![v.clone()], *span),
                    _ => {
                        self.err(a.span, format!("properties of `{}` are named", el.tag), "write `name: value`");
                        continue;
                    }
                },
            };
            let joined = path_words.join(".");
            let words: Vec<&str> = path_words.iter().map(String::as_str).collect();
            let Some(prop) = schema::property(el, &words) else {
                self.err(path_span, format!("`{}` has no property `{joined}` in {}", el.tag, schema::SCHEMA_VERSION),
                    "event handlers are `on.click`, accessibility labels `aria.label`, custom data `data.name`; inline styles and raw attributes are not available");
                continue;
            };
            if !seen.insert(joined.clone()) {
                self.err(path_span, format!("property `{joined}` is given twice"), "give each property once");
                continue;
            }
            match (prop, &a.value) {
                (Property::Event(ev), UiValue::Handler(b)) => {
                    let mut r = BTreeSet::new();
                    let mut w = BTreeSet::new();
                    block_effects(b, &mut r, &mut w);
                    w.retain(|n| self.view.states.iter().any(|s| &s.name == n));
                    if self.static_depth > 0 {
                        self.err(b.span, "handlers can't be inside a conditional, loop or view's children yet", "move the element directly into the view");
                        continue;
                    }
                    pending_handlers.push((ev, HandlerBody::Stmts(b.clone()), r, w, b.span));
                }
                (Property::Event(ev), _) => {
                    self.err(a.span, format!("`on.{ev}` takes a handler block"), format!("write `on.{ev}: {{ … }}`"));
                }
                (Property::Attr(name, _), UiValue::Handler(b)) => {
                    self.err(b.span, format!("a handler block is only allowed for `on.` properties, not `{name}`"), "");
                }
                (Property::Attr(name, kind), UiValue::Bind(state, s)) => {
                    let Some(needed) = schema::bindable(el.tag, &name) else {
                        self.err(*s, format!("`{}.{name}` can't be bound", el.tag), "bind `value` of input, textarea or select, or `checked` of input");
                        continue;
                    };
                    let Some(st) = self.view.states.iter().find(|x| &x.name == state) else {
                        self.err(*s, format!("`bind` needs a state variable; `{state}` is not one"), format!("declare `state {state} = …`"));
                        continue;
                    };
                    if st.kind.name() != needed {
                        self.err(*s, format!("`{}.{name}` binds a {needed}, but state `{state}` is {}", el.tag, st.kind.name()), "");
                        continue;
                    }
                    if self.static_depth > 0 {
                        self.err(*s, "bindings can't be inside a conditional, loop or view's children yet", "");
                        continue;
                    }
                    let prop: &'static str = if name == "checked" { "checked" } else { "value" };
                    let value = Expr { kind: ExprKind::Name(state.clone()), span: *s };
                    attrs.push(AttrIr { name: name.clone(), kind, value, reactive: true, span: a.span });
                    let event: &'static str = if prop == "checked" { "change" } else { "input" };
                    let mut w = BTreeSet::new();
                    w.insert(state.clone());
                    pending_handlers.push((event, HandlerBody::Bind { state: state.clone(), prop }, BTreeSet::new(), w, *s));
                    let mut r = BTreeSet::new();
                    r.insert(state.clone());
                    pending_targets.push((TargetAction::Bind { prop, state: state.clone() }, r, *s));
                }
                (Property::Attr(name, kind), UiValue::Expr(e)) => {
                    if let AttrKind::Enum(options) = kind {
                        let literal = match &e.kind {
                            ExprKind::Str(parts) => match parts.as_slice() {
                                [StrPart::Lit(s)] => Some(s.clone()),
                                [] => Some(String::new()),
                                _ => None,
                            },
                            _ => None,
                        };
                        match literal {
                            Some(v) if options.contains(&v.as_str()) => {}
                            Some(v) => {
                                self.err(e.span, format!("`{v}` is not a valid `{name}` for `{}`", el.tag), format!("use one of: {}", options.join(", ")));
                                continue;
                            }
                            None => {
                                self.err(e.span, format!("`{name}` of `{}` must be a string literal", el.tag), format!("use one of: {}", options.join(", ")));
                                continue;
                            }
                        }
                    }
                    if name == "class" && !finite_classes(e, &mut self.view.classes) {
                        self.err(e.span, "`class` must have a finite set of values known at compile time",
                            "use a string literal or `if cond then \"a b\" else \"c\"`, so the class inventory is complete");
                        continue;
                    }
                    let r = self.reads_reactive(e);
                    let reactive = !r.is_empty();
                    if reactive && self.static_depth > 0 {
                        self.err(e.span, "state can't drive a property inside a conditional, loop or view's children yet", "");
                        continue;
                    }
                    if reactive {
                        pending_targets.push((TargetAction::Attr { name: name.clone(), kind, value: e.clone() }, r, e.span));
                    }
                    attrs.push(AttrIr { name, kind, value: e.clone(), reactive, span: a.span });
                }
            }
        }
        let children = match &n.block {
            Some(b) if el.void => {
                self.err(b.span, format!("`{}` is a void element and can't have children", el.tag), format!("write `{}(…)` without a block", el.tag));
                return None;
            }
            Some(b) => self.block(b, path),
            None => Vec::new(),
        };
        let mut children = children;
        // Browser text updates: an element holding only text replaces its
        // whole text; otherwise each changing value gets its own span.
        let text_only = children.iter().all(|c| matches!(c, Node::Value { .. }));
        let any_reactive = children.iter().any(|c| matches!(c, Node::Value { reactive: true, .. }));
        if any_reactive && self.static_depth == 0 {
            if text_only {
                let mut pieces = Vec::new();
                let mut r = BTreeSet::new();
                for c in &children {
                    if let Node::Value { expr, .. } = c {
                        r.extend(self.reads_reactive(expr));
                        pieces.push(match &expr.kind {
                            ExprKind::Str(parts) if parts.iter().all(|p| matches!(p, StrPart::Lit(_))) => TextPiece::Lit(
                                parts.iter().map(|p| if let StrPart::Lit(s) = p { s.as_str() } else { "" }).collect(),
                            ),
                            _ => TextPiece::Expr(expr.clone()),
                        });
                    }
                }
                pending_targets.push((TargetAction::Text(pieces), r, n.span));
            } else {
                for c in children.iter_mut() {
                    if let Node::Value { expr, reactive: true, marker: m, .. } = c {
                        let id = self.marker();
                        *m = Some(id);
                        let r = self.reads_reactive(expr);
                        let t = Target { id: self.view.targets.len(), marker: id, path: format!("{path}#text"), action: TargetAction::Text(vec![TextPiece::Expr(expr.clone())]), reads: r, span: expr.span };
                        self.view.targets.push(t);
                    }
                }
            }
        }
        if !pending_targets.is_empty() || !pending_handlers.is_empty() {
            let id = self.marker();
            marker = Some(id);
            for (action, reads, span) in pending_targets {
                let t = Target { id: self.view.targets.len(), marker: id, path: path.into(), action, reads, span };
                self.view.targets.push(t);
            }
            for (event, body, reads, writes, span) in pending_handlers {
                let hid = self.view.handlers.len();
                self.view.handlers.push(HandlerIr { id: hid, path: path.into(), event, body, writes, reads, marker: id, span });
                events.push(hid);
            }
        }
        Some(Node::Element(ElementIr { tag: el.tag, void: el.void, path: path.into(), attrs, events, marker, root: false, children, span: n.span }))
    }
}

/// Literal and operator kinds, without checking: enough to pick browser
/// operations; the checker validates the same expression independently.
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

/// Resolve every view of a file. `taken` holds the file's function and
/// type names, which views can't reuse.
pub fn resolve(views: &[ViewDecl], taken: &BTreeSet<String>, diags: &mut Vec<Diagnostic>) -> Module {
    let mut sigs: BTreeMap<String, Sig> = BTreeMap::new();
    for v in views {
        if taken.contains(&v.name) {
            diags.push(Diagnostic::new(v.name_span, format!("`{}` is declared as a view and as a function or type", v.name)).help("rename one of them"));
            continue;
        }
        if schema::element(&v.name).is_some() {
            diags.push(Diagnostic::new(v.name_span, format!("view `{}` would hide the HTML element of that name", v.name)).help("pick another name, such as a capitalized one"));
            continue;
        }
        if sigs.insert(v.name.clone(), Sig { params: &v.params }).is_some() {
            diags.push(Diagnostic::new(v.name_span, format!("there is already a view named `{}`", v.name)).help("give each view its own name"));
        }
    }
    let mut out = Vec::new();
    for v in views {
        if let Some(ir) = resolve_view(v, &sigs, diags) {
            out.push(ir);
        }
    }
    Module { views: out }
}

fn resolve_view(v: &ViewDecl, sigs: &BTreeMap<String, Sig>, diags: &mut Vec<Diagnostic>) -> Option<ViewIr> {
    let view = ViewIr {
        name: v.name.clone(),
        name_span: v.name_span,
        span: v.span,
        params: v.params.clone(),
        declared: v.declared.map(|(e, _)| e),
        execution: Execution::Server,
        states: Vec::new(),
        derives: Vec::new(),
        consts: Vec::new(),
        body: Vec::new(),
        handlers: Vec::new(),
        targets: Vec::new(),
        classes: BTreeSet::new(),
        elements: BTreeSet::new(),
        components: BTreeSet::new(),
        markers: 0,
    };
    let start = diags.len();
    let mut cx = Cx { sigs, diags, view, reactive: BTreeSet::new(), view_names: BTreeSet::new(), kinds: BTreeMap::new(), static_depth: 0 };
    for p in &v.params {
        if p.name.starts_with(RESERVED_PREFIX) {
            cx.err(p.span, format!("names starting with `{RESERVED_PREFIX}` are reserved for generated code"), "pick another name");
        }
        cx.view_names.insert(p.name.clone());
        cx.kinds.insert(p.name.clone(), type_kind(&p.ty));
    }
    let mut seen_child = false;
    for item in &v.body.items {
        match item {
            UiItem::State { name, name_span, ty, init, span } => {
                if seen_child {
                    cx.err(*span, "`state` belongs at the top of a view's body", "move it before the view's children");
                }
                if !cx.view_names.insert(name.clone()) || name.starts_with(RESERVED_PREFIX) {
                    cx.err(*name_span, format!("`{name}` is already declared in this view, or uses a reserved name"), "pick another name");
                    continue;
                }
                let kind = match ty {
                    Some(t) => type_kind(t),
                    None => expr_kind(init, &cx.kinds),
                };
                if !kind.scalar() {
                    cx.err(*name_span, format!("state `{name}` must be an int, bool or str"), "browser state holds scalar values; write `state n: int = 0`");
                    continue;
                }
                let mut r = BTreeSet::new();
                reads(init, &mut r);
                if let Some(n) = r.iter().find(|n| cx.view_names.contains(*n) && *n != name) {
                    if cx.reactive.contains(n) {
                        cx.err(init.span, format!("the initial value of `{name}` can't read state `{n}`"), "initial values are computed once on the server from parameters");
                    }
                }
                cx.kinds.insert(name.clone(), kind);
                cx.reactive.insert(name.clone());
                cx.view.states.push(StateIr { name: name.clone(), kind, init: init.clone(), written: false, span: *span });
            }
            UiItem::Derive { name, name_span, value, span } => {
                if seen_child {
                    cx.err(*span, "`derive` belongs at the top of a view's body", "move it before the view's children");
                }
                if !cx.view_names.insert(name.clone()) || name.starts_with(RESERVED_PREFIX) {
                    cx.err(*name_span, format!("`{name}` is already declared in this view, or uses a reserved name"), "pick another name");
                    continue;
                }
                let mut r = BTreeSet::new();
                reads(value, &mut r);
                // Derived values read only earlier declarations, so the
                // dependency graph is acyclic by construction.
                if r.contains(name) {
                    cx.err(value.span, format!("`{name}` can't depend on itself"), "derived values form an acyclic graph");
                    continue;
                }
                let reactive = r.iter().any(|n| cx.reactive.contains(n));
                let kind = expr_kind(value, &cx.kinds);
                cx.kinds.insert(name.clone(), kind);
                if reactive {
                    cx.reactive.insert(name.clone());
                }
                r.retain(|n| cx.view_names.contains(n));
                cx.view.derives.push(DeriveIr { name: name.clone(), value: value.clone(), reads: r, reactive, kind, span: *span });
            }
            _ => seen_child = true,
        }
    }
    if cx.view.states.len() > MAX_STATES {
        let span = cx.view.states[MAX_STATES].span;
        cx.err(span, format!("a view holds at most {MAX_STATES} state variables"), "split the view");
    }
    let children: Vec<&UiItem> = v.body.items.iter().filter(|i| !matches!(i, UiItem::State { .. } | UiItem::Derive { .. })).collect();
    let client = !cx.view.states.is_empty();
    cx.view.execution = if client { Execution::Client } else { Execution::Server };
    let root_path = v.name.clone();
    let mut body = Vec::new();
    for (i, item) in children.iter().enumerate() {
        if let Some(n) = cx.item(item, &format!("{root_path}/{i}")) {
            body.push(n);
        }
    }
    // State is written only by handlers; record which.
    let written: BTreeSet<String> = cx.view.handlers.iter().flat_map(|h| h.writes.iter().cloned()).collect();
    for s in cx.view.states.iter_mut() {
        s.written = written.contains(&s.name);
    }
    match (v.declared, client) {
        (Some((Execution::Server, span)), true) => cx.err(span, format!("server view `{}` declares state, which lives in the browser", v.name), "remove the state, or remove `server`"),
        (Some((Execution::Client, span)), false) => cx.err(span, format!("client view `{}` has no state, so nothing runs in the browser", v.name), "remove `client`; views render on the server by default"),
        _ => {}
    }
    if !client && !cx.view.handlers.is_empty() {
        let span = cx.view.handlers[0].span;
        cx.err(span, "event handlers need state to change", "declare `state` in this view");
    }
    if client {
        match body.as_mut_slice() {
            [Node::Element(root)] => {
                root.root = true;
            }
            _ => cx.err(v.name_span, format!("client view `{}` needs exactly one root element", v.name), "wrap its children in one element, such as `div { … }`"),
        }
        // Constants read by browser code: parameters and server derives.
        let mut needed = BTreeSet::new();
        for t in &cx.view.targets {
            match &t.action {
                TargetAction::Text(ps) => {
                    for p in ps {
                        if let TextPiece::Expr(e) = p {
                            reads(e, &mut needed);
                        }
                    }
                }
                TargetAction::Attr { value, .. } => reads(value, &mut needed),
                TargetAction::Bind { .. } => {}
            }
        }
        for h in &cx.view.handlers {
            needed.extend(h.reads.iter().cloned());
        }
        for d in cx.view.derives.iter().filter(|d| d.reactive) {
            needed.extend(d.reads.iter().cloned());
        }
        let mut consts = Vec::new();
        for p in &v.params {
            if needed.contains(&p.name) {
                consts.push(ConstIr { name: p.name.clone(), kind: type_kind(&p.ty) });
            }
        }
        for d in cx.view.derives.iter().filter(|d| !d.reactive) {
            if needed.contains(&d.name) {
                consts.push(ConstIr { name: d.name.clone(), kind: d.kind });
            }
        }
        for c in &consts {
            if !c.kind.scalar() {
                cx.err(v.name_span, format!("browser code in `{}` reads `{}`, whose type is not int, bool or str", v.name, c.name),
                    "only scalar parameters and derived values can be sent to the browser");
            }
        }
        cx.view.consts = consts;
    }
    cx.view.body = body;
    let failed = cx.diags.len() > start;
    if failed { None } else { Some(cx.view) }
}
