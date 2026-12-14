//! Typed UI intermediate representation: views after name resolution
//! against the file's views and the versioned web schema. Rendering
//! (lower.rs), agent facts (facts.rs) and the page enhancement script
//! (client.rs) are all derived from this one representation.
//!
//! A `view` (or `server view`) renders natively on the server. One with
//! `state` is interactive: its state travels in the page's URL query, each
//! event is a form submission naming a handler, and the server decodes the
//! state, runs the handler and renders again. A `client view` is rendered
//! by the server first and then runs in the browser: the same compiled code,
//! built for WebAssembly, renders it again after each event from state the
//! page keeps locally (docs/ui-grammar.md, ADR 0076).

use std::collections::{BTreeMap, BTreeSet};

use super::ast::*;
use super::schema::{self, AttrKind, Property};
use crate::ast::*;
use crate::diag::{Diagnostic, Span};

/// What the compiler knows about a value's type before checking. Values of
/// `Other` kinds are still fully type checked once lowered.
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

/// Most state variables one view may hold: each is a URL query field.
pub const MAX_STATES: usize = 64;
/// Most event handlers one view may hold.
pub const MAX_HANDLERS: usize = 256;
/// Longest name of an interactive view: it names the view's form fields.
pub const MAX_INTERACTIVE_NAME: usize = 64;
/// The hidden parameter through which views receive the page request.
pub const REQUEST_PARAM: &str = "request";
/// Names a reserved prefix keeps free for generated code.
pub const RESERVED_PREFIX: &str = "ui__";
/// The hidden parameter through which a client view receives its local
/// state and event: empty on the server, the page's copy in the browser.
pub const LOCAL_PARAM: &str = "ui__local";
/// Prefix of the generated function holding a client view's body. The
/// checker requires these to need nothing the browser lacks
/// (fastc_check::effects::ui_client_violations).
pub const CLIENT_PREFIX: &str = "ui__client_";
/// Prefix of a client view's generated handler functions.
pub const LOCAL_HANDLER_PREFIX: &str = "ui__local_handler_";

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
    /// Where the view's code runs after the first rendering: `Server` for
    /// `view` and `server view`, `Client` for `client view`. It is never
    /// inferred.
    pub execution: Execution,
    pub states: Vec<StateIr>,
    pub derives: Vec<DeriveIr>,
    pub body: Vec<Node>,
    pub handlers: Vec<HandlerIr>,
    pub binds: Vec<BindIr>,
    pub classes: BTreeSet<String>,
    pub elements: BTreeSet<String>,
    pub components: BTreeSet<String>,
    /// Takes the page request: holds state, or renders a view that does.
    pub request: bool,
}

impl ViewIr {
    pub fn interactive(&self) -> bool {
        !self.states.is_empty()
    }
    /// The query field that carries a state variable.
    pub fn field(&self, state: &str) -> String {
        format!("{}.{state}", self.name)
    }
    /// The value a handler's submit button sends as `fc-event`.
    pub fn event_value(&self, handler: usize) -> String {
        format!("{}.h{handler}", self.name)
    }
    pub fn client(&self) -> bool {
        self.execution == Execution::Client
    }
    /// The generated function that runs one of this view's handlers.
    pub fn handler_function(&self, id: usize) -> String {
        if self.client() { format!("{LOCAL_HANDLER_PREFIX}{}_{id}", self.name) } else { handler_function(&self.name, id) }
    }
    /// The parameter the view's state and event are decoded from.
    pub fn request_param(&self) -> &'static str {
        if self.client() { LOCAL_PARAM } else { REQUEST_PARAM }
    }
}

#[derive(Clone, Debug)]
pub struct StateIr {
    pub name: String,
    pub kind: Kind,
    pub init: Expr,
    /// Assigned by a handler.
    pub written: bool,
    /// Edited directly by a bound form field.
    pub bound: bool,
    /// Its bound field is rendered whenever the view is, so no hidden
    /// copy of the value is needed.
    pub always_rendered: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct DeriveIr {
    pub name: String,
    pub value: Expr,
    /// View-level names it reads: parameters, state and derived values.
    pub reads: BTreeSet<String>,
    /// Reads state, directly or through another derived value.
    pub reactive: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct HandlerIr {
    pub id: usize,
    pub path: String,
    pub event: &'static str,
    pub body: Block,
    /// State variables it assigns.
    pub writes: BTreeSet<String>,
    /// Names the body and the guards read.
    pub reads: BTreeSet<String>,
    /// Conditions under which the button is rendered and enabled: the
    /// enclosing `if` conditions and `not disabled`. A request naming the
    /// handler runs it only when they all hold, so a crafted URL can't
    /// fire a button the user could not press.
    pub guards: Vec<Expr>,
    pub span: Span,
}

/// `bind state` on a form field: the field is named after the state, so
/// submitting the form sends the edited value.
#[derive(Clone, Debug)]
pub struct BindIr {
    pub state: String,
    /// `value` or `checked`.
    pub prop: &'static str,
    pub path: String,
    /// Inside an `if` or a view's children, or possibly disabled, so it may
    /// not be submitted.
    pub conditional: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Node {
    Element(ElementIr),
    Component(ComponentIr),
    Value { expr: Expr, span: Span },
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
    /// The handler this submit button fires.
    pub handler: Option<usize>,
    /// The bind this form field carries.
    pub bind: Option<usize>,
    pub children: Vec<Node>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct AttrIr {
    pub name: String,
    pub kind: AttrKind,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ComponentIr {
    pub view: String,
    pub path: String,
    pub args: Vec<(String, Span, Expr)>,
    pub children: Option<Vec<Node>>,
    /// The used view takes the page request, so it is passed on.
    pub request: bool,
    pub span: Span,
}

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
            ExprKind::Int(_) | ExprKind::Byte(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::None | ExprKind::Error => {}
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
            // A handler that assigns state inside a region is refused by the
            // region check when the value escapes; the names still count.
            StmtKind::Region { body, .. } => block_effects(body, reads_out, writes),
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

/// A view's signature, for resolving uses of it.
struct Sig<'a> {
    params: &'a [Param],
    /// Takes the page request.
    request: bool,
    /// Declared `client view`.
    client: bool,
}

/// Names of views and elements a block uses, at any depth.
fn uses(b: &UiBlock, out: &mut BTreeSet<String>) {
    for item in &b.items {
        match item {
            UiItem::Node(n) => {
                out.insert(n.name.clone());
                if let Some(b) = &n.block {
                    uses(b, out);
                }
            }
            UiItem::If { then, els, .. } => {
                uses(then, out);
                if let Some(b) = els {
                    uses(b, out);
                }
            }
            UiItem::For { body, empty, .. } => {
                uses(body, out);
                if let Some(b) = empty {
                    uses(b, out);
                }
            }
            UiItem::Match { arms, .. } => {
                for a in arms {
                    uses(&a.body, out);
                }
            }
            UiItem::State { .. } | UiItem::Derive { .. } | UiItem::Expr(_) => {}
        }
    }
}

fn holds_state(v: &ViewDecl) -> bool {
    v.body.items.iter().any(|i| matches!(i, UiItem::State { .. }))
}

fn is_client(v: &ViewDecl) -> bool {
    matches!(v.declared, Some((Execution::Client, _)))
}

struct Cx<'a> {
    sigs: &'a BTreeMap<String, Sig<'a>>,
    diags: &'a mut Vec<Diagnostic>,
    view: ViewIr,
    /// Every view-level name: parameters, state and derived values.
    view_names: BTreeSet<String>,
    kinds: BTreeMap<String, Kind>,
    /// Inside `for` or `match`, whose local names don't exist when the
    /// next request runs a handler.
    local_depth: usize,
    /// Request-taking views used so far.
    request_views: BTreeSet<String>,
    /// Conditions of the enclosing `if` branches.
    guards: Vec<Expr>,
    /// Inside a used view's children, which it may not render.
    children_depth: usize,
}

impl Cx<'_> {
    fn err(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        if self.diags.len() < 128 {
            let help = help.into();
            let d = Diagnostic::new(span, msg);
            self.diags.push(if help.is_empty() { d } else { d.help(help) });
        }
    }

    fn interactive(&self) -> bool {
        !self.view.states.is_empty()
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

    /// Conditionals and loops may read state: the server renders them
    /// again on every interaction.
    fn item(&mut self, item: &UiItem, path: &str) -> Option<Node> {
        match item {
            UiItem::State { .. } | UiItem::Derive { .. } => None,
            UiItem::Expr(e) => Some(Node::Value { expr: e.clone(), span: e.span }),
            UiItem::Node(n) => self.node(n, path),
            UiItem::If { cond, then, els, span } => {
                self.guards.push(cond.clone());
                let then = self.block(then, &format!("{path}.then"));
                self.guards.pop();
                let not = Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(cond.clone())), span: cond.span };
                self.guards.push(not);
                let els = els.as_ref().map(|b| self.block(b, &format!("{path}.else")));
                self.guards.pop();
                Some(Node::If { cond: cond.clone(), then, els, span: *span })
            }
            UiItem::For { name, name_span, iter, key, body, empty, span } => {
                self.bind_local(name, *name_span);
                self.local_depth += 1;
                let body = self.block(body, &format!("{path}.each"));
                self.local_depth -= 1;
                let empty = empty.as_ref().map(|b| self.block(b, &format!("{path}.empty")));
                Some(Node::For { name: name.clone(), iter: iter.clone(), key: key.clone(), body, empty, span: *span })
            }
            UiItem::Match { scrut, arms, span } => {
                self.local_depth += 1;
                let mut out = Vec::new();
                for (i, a) in arms.iter().enumerate() {
                    self.pat_binds(&a.pat);
                    out.push((a.pat.clone(), a.guard.clone(), self.block(&a.body, &format!("{path}.arm{i}"))));
                }
                self.local_depth -= 1;
                Some(Node::Match { scrut: scrut.clone(), arms: out, span: *span })
            }
        }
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
            let e = Expr { kind: ExprKind::Call { name: n.name.clone(), name_span: n.name_span, targs: Vec::new(), args: call_args }, span: n.span };
            return Some(Node::Value { span: e.span, expr: e });
        }
        self.err(n.name_span, format!("`{}` is not a view in this file or an element of {}", n.name, schema::SCHEMA_VERSION),
            "declare `view` with that name, or use a listed HTML element such as `div` or `section`");
        None
    }

    fn component(&mut self, n: &UiNode, path: &str) -> Option<Node> {
        let params = self.sigs[&n.name].params;
        let request = self.sigs[&n.name].request;
        let mut given: Vec<(String, Span, Expr)> = Vec::new();
        let mut position = 0usize;
        let mut ok = true;
        if self.view.client() && (request || self.sigs[&n.name].client) {
            // The browser renders a client view from its local state alone:
            // it has neither the page request nor another view's state.
            let what = if self.sigs[&n.name].client { "is a client view itself" } else { "keeps state on the server (directly or in a view it uses)" };
            self.err(n.name_span, format!("client view `{}` can't render view `{}`, which {what}", self.view.name, n.name),
                "render the two views side by side in a server view");
            return None;
        }
        if request {
            // Each interactive view owns one set of query fields named
            // after it.
            let why = if self.local_depth > 0 {
                Some("inside `for` or `match` every copy would share the same state fields".to_string())
            } else if !self.request_views.insert(n.name.clone()) {
                Some("it is already used in this view, and both copies would share the same state fields".to_string())
            } else {
                None
            };
            if let Some(why) = why {
                self.err(n.name_span, format!("view `{}` keeps state (directly or in a view it uses): {why}", n.name),
                    "render each view with state at most once per page, outside loops");
                ok = false;
            }
        }
        for a in n.args.iter().flatten() {
            let (name, value) = match (&a.path, &a.value) {
                (_, UiValue::Handler(b)) => {
                    self.err(b.span, "handler properties on views are not supported yet", "put the handler on a button inside the view");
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
                        let help = if p[0].0 == REQUEST_PARAM && request {
                            "the page request is passed on automatically".to_string()
                        } else if names.is_empty() {
                            "it takes no parameters".to_string()
                        } else {
                            format!("it takes: {}", names.join(", "))
                        };
                        self.err(p[0].1, format!("view `{}` has no parameter `{}`", n.name, p[0].0), help);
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
                    self.children_depth += 1;
                    children = Some(self.block(b, &format!("{path}.children")));
                    self.children_depth -= 1;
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
        Some(Node::Component(ComponentIr { view: n.name.clone(), path: path.into(), args: given, children, request, span: n.span }))
    }

    fn element(&mut self, el: &'static schema::Element, n: &UiNode, path: &str) -> Option<Node> {
        self.view.elements.insert(el.tag.into());
        let mut attrs: Vec<AttrIr> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut handler: Option<(Block, BTreeSet<String>, BTreeSet<String>, Span)> = None;
        let mut bind: Option<(String, &'static str, Span)> = None;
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
                    if ev != "click" || el.tag != "button" {
                        if self.view.client() {
                            self.err(path_span, format!("`{}.on.{ev}` is not supported: views handle `on.click` on buttons", el.tag),
                                "use `bind` to keep a field's value in state");
                        } else {
                            self.err(path_span, format!("`{}.on.{ev}` would need code running in the browser", el.tag),
                                "interactive views handle `on.click` on buttons on the server; use `bind` to keep a field's value in state");
                        }
                        continue;
                    }
                    if self.local_depth > 0 {
                        self.err(b.span, "a handler inside `for` or `match` can't be run by the next request: the loop's or arm's names won't exist then",
                            "move the button out of the loop, or keep the selection in state and act on it from a handler outside");
                        continue;
                    }
                    let mut r = BTreeSet::new();
                    let mut w = BTreeSet::new();
                    block_effects(b, &mut r, &mut w);
                    w.retain(|n| self.view.states.iter().any(|s| &s.name == n));
                    handler = Some((b.clone(), r, w, b.span));
                }
                (Property::Event(ev), _) => {
                    self.err(a.span, format!("`on.{ev}` takes a handler block"), format!("write `on.{ev}: {{ … }}`"));
                }
                (Property::Attr(name, _), UiValue::Handler(b)) => {
                    self.err(b.span, format!("a handler block is only allowed for `on.` properties, not `{name}`"), "");
                }
                (Property::Attr(name, kind), UiValue::Bind(state, s)) => {
                    let Some(needed) = schema::bindable(el.tag, &name) else {
                        self.err(*s, format!("`{}.{name}` can't be bound", el.tag), "bind `value` of input or textarea, or `checked` of a checkbox input");
                        continue;
                    };
                    if el.tag == "select" {
                        self.err(*s, "binding a `select` is not supported yet: its options would have to mark the selected one", "bind an `input` instead, or give each `option` its own `selected:`");
                        continue;
                    }
                    let Some(st) = self.view.states.iter().find(|x| &x.name == state) else {
                        self.err(*s, format!("`bind` needs a state variable; `{state}` is not one"), format!("declare `state {state} = …`"));
                        continue;
                    };
                    if st.kind.name() != needed {
                        self.err(*s, format!("`{}.{name}` binds a {needed}, but state `{state}` is {}", el.tag, st.kind.name()), "");
                        continue;
                    }
                    if self.local_depth > 0 {
                        self.err(*s, "a binding inside `for` or `match` would give every copy the same field", "bind a field outside the loop");
                        continue;
                    }
                    if self.view.binds.iter().any(|b| &b.state == state) {
                        self.err(*s, format!("state `{state}` is already bound to another field"), "bind each state variable to one field");
                        continue;
                    }
                    let prop: &'static str = if name == "checked" { "checked" } else { "value" };
                    if el.tag != "textarea" {
                        let value = Expr { kind: ExprKind::Name(state.clone()), span: *s };
                        attrs.push(AttrIr { name: name.clone(), kind, value, span: a.span });
                    }
                    bind = Some((state.clone(), prop, *s));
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
                    attrs.push(AttrIr { name, kind, value: e.clone(), span: a.span });
                }
            }
        }
        let literal = |a: &AttrIr| match &a.value.kind {
            ExprKind::Str(parts) => match parts.as_slice() {
                [StrPart::Lit(s)] => Some(s.clone()),
                _ => None,
            },
            _ => None,
        };
        if handler.is_some() {
            // The compiler sets these to make the button submit its event.
            if let Some(a) = attrs.iter().find(|a| matches!(a.name.as_str(), "type" | "name" | "value")) {
                self.err(a.span, format!("a button with `on.click` can't set `{}`: the compiler uses it to submit the event", a.name), "remove it");
                return None;
            }
        }
        if let Some((state, prop, span)) = &bind {
            if attrs.iter().any(|a| a.name == "name") {
                self.err(*span, "a bound field can't also set `name`: the compiler names it after the state", "remove `name:`");
                return None;
            }
            let ty = attrs.iter().find(|a| a.name == "type").and_then(literal);
            if *prop == "checked" && ty.as_deref() != Some("checkbox") {
                self.err(*span, format!("`bind {state}` on `checked` needs `type: \"checkbox\"`"), "radio buttons and other inputs bind `value`");
                return None;
            }
            if *prop == "checked" && attrs.iter().any(|a| a.name == "value") {
                self.err(*span, "a bound checkbox can't also set `value`: the compiler sends `true` when it is checked", "remove `value:`");
                return None;
            }
            if *prop == "value" && matches!(ty.as_deref(), Some("checkbox" | "radio" | "submit" | "button" | "reset" | "hidden")) {
                self.err(*span, format!("an input of type `{}` can't bind `value`", ty.unwrap_or_default()), "bind a text-like input, or `checked` of a checkbox");
                return None;
            }
        }
        let children = match &n.block {
            Some(b) if el.void => {
                self.err(b.span, format!("`{}` is a void element and can't have children", el.tag), format!("write `{}(…)` without a block", el.tag));
                return None;
            }
            Some(b) if bind.is_some() && el.tag == "textarea" => {
                self.err(b.span, "a bound `textarea` shows its state, so it can't have children", "remove the block");
                return None;
            }
            Some(b) => self.block(b, path),
            None => Vec::new(),
        };
        let handler = handler.map(|(body, mut reads, writes, span)| {
            let mut guards = self.guards.clone();
            if let Some(d) = attrs.iter().find(|a| a.name == "disabled") {
                guards.push(Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(d.value.clone())), span: d.value.span });
            }
            for g in &guards {
                super::ir::reads(g, &mut reads);
            }
            let id = self.view.handlers.len();
            self.view.handlers.push(HandlerIr { id, path: path.into(), event: "click", body, writes, reads, guards, span });
            id
        });
        let bind = bind.map(|(state, prop, span)| {
            // A disabled field is not submitted.
            let conditional = !self.guards.is_empty() || self.children_depth > 0 || attrs.iter().any(|a| a.name == "disabled");
            self.view.binds.push(BindIr { state, prop, path: path.into(), conditional, span });
            self.view.binds.len() - 1
        });
        Some(Node::Element(ElementIr { tag: el.tag, void: el.void, path: path.into(), attrs, handler, bind, children, span: n.span }))
    }
}

/// Resolve every view of a file. `taken` holds the file's function and
/// type names, which views can't reuse.
pub fn resolve(views: &[ViewDecl], taken: &BTreeSet<String>, diags: &mut Vec<Diagnostic>) -> Module {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut ok_views: Vec<&ViewDecl> = Vec::new();
    for v in views {
        if taken.contains(&v.name) {
            diags.push(Diagnostic::new(v.name_span, format!("`{}` is declared as a view and as a function or type", v.name)).help("rename one of them"));
            continue;
        }
        if schema::element(&v.name).is_some() {
            diags.push(Diagnostic::new(v.name_span, format!("view `{}` would hide the HTML element of that name", v.name)).help("pick another name, such as a capitalized one"));
            continue;
        }
        if !names.insert(&v.name) {
            diags.push(Diagnostic::new(v.name_span, format!("there is already a view named `{}`", v.name)).help("give each view its own name"));
            continue;
        }
        ok_views.push(v);
    }
    // Views that take the page request: those holding state, and those
    // rendering such a view, to any depth.
    let used: BTreeMap<&str, BTreeSet<String>> = ok_views
        .iter()
        .map(|v| {
            let mut u = BTreeSet::new();
            uses(&v.body, &mut u);
            (v.name.as_str(), u)
        })
        .collect();
    // A client view keeps its state in the page, never in the request.
    let client: BTreeSet<&str> = ok_views.iter().filter(|v| is_client(v)).map(|v| v.name.as_str()).collect();
    let mut request: BTreeSet<&str> = ok_views.iter().filter(|v| holds_state(v) && !is_client(v)).map(|v| v.name.as_str()).collect();
    loop {
        let more: Vec<&str> = ok_views.iter().map(|v| v.name.as_str()).filter(|n| !request.contains(n) && !client.contains(n) && used[n].iter().any(|u| request.contains(u.as_str()))).collect();
        if more.is_empty() {
            break;
        }
        request.extend(more);
    }
    let sigs: BTreeMap<String, Sig> = ok_views.iter().map(|v| (v.name.clone(), Sig { params: &v.params, request: request.contains(v.name.as_str()), client: client.contains(v.name.as_str()) })).collect();
    let mut out = Vec::new();
    for v in ok_views {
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
        execution: if is_client(v) { Execution::Client } else { Execution::Server },
        states: Vec::new(),
        derives: Vec::new(),
        body: Vec::new(),
        handlers: Vec::new(),
        binds: Vec::new(),
        classes: BTreeSet::new(),
        elements: BTreeSet::new(),
        components: BTreeSet::new(),
        request: sigs[&v.name].request,
    };
    let start = diags.len();
    let mut cx = Cx { sigs, diags, view, view_names: BTreeSet::new(), kinds: BTreeMap::new(), local_depth: 0, request_views: BTreeSet::new(), guards: Vec::new(), children_depth: 0 };
    for p in &v.params {
        if p.name.starts_with(RESERVED_PREFIX) {
            cx.err(p.span, format!("names starting with `{RESERVED_PREFIX}` are reserved for generated code"), "pick another name");
        }
        if p.name == REQUEST_PARAM && cx.view.request {
            cx.err(p.span, format!("`{REQUEST_PARAM}` names the page request that view `{}` receives for its state", v.name), "rename the parameter");
        }
        // The server writes a client view's parameters into the page, where
        // the browser reads them back: plain values only, and public.
        if cx.view.client() && !type_kind(&p.ty).scalar() {
            cx.err(p.ty.span(), format!("parameter `{}` of client view `{}` must be an int, bool or str", p.name, v.name),
                "a client view's parameters are written into the page for the browser to read back, so they are plain public values");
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
                    cx.err(*name_span, format!("state `{name}` must be an int, bool or str"), "state travels in the page's URL; write `state n: int = 0`");
                    continue;
                }
                // The initial value applies when the request doesn't carry
                // the state, so it reads only parameters and earlier state.
                let mut r = BTreeSet::new();
                reads(init, &mut r);
                if let Some(n) = r.iter().find(|n| cx.view.derives.iter().any(|d| &d.name == *n)) {
                    cx.err(init.span, format!("the initial value of `{name}` can't read derived value `{n}`"), "initial values read parameters and earlier state");
                }
                cx.kinds.insert(name.clone(), kind);
                cx.view.states.push(StateIr { name: name.clone(), kind, init: init.clone(), written: false, bound: false, always_rendered: false, span: *span });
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
                let reactive = r.iter().any(|n| cx.view.states.iter().any(|s| &s.name == n) || cx.view.derives.iter().any(|d| &d.name == n && d.reactive));
                cx.kinds.insert(name.clone(), expr_kind(value, &cx.kinds));
                r.retain(|n| cx.view_names.contains(n));
                cx.view.derives.push(DeriveIr { name: name.clone(), value: value.clone(), reads: r, reactive, span: *span });
            }
            _ => seen_child = true,
        }
    }
    if cx.view.states.len() > MAX_STATES {
        let span = cx.view.states[MAX_STATES].span;
        cx.err(span, format!("a view holds at most {MAX_STATES} state variables"), "split the view");
    }
    let interactive = cx.interactive();
    if interactive && v.name.len() > MAX_INTERACTIVE_NAME {
        cx.err(v.name_span, format!("an interactive view's name is at most {MAX_INTERACTIVE_NAME} characters: it names the view's form fields"), "shorten it");
    }
    let children: Vec<&UiItem> = v.body.items.iter().filter(|i| !matches!(i, UiItem::State { .. } | UiItem::Derive { .. })).collect();
    let mut body = Vec::new();
    for (i, item) in children.iter().enumerate() {
        if let Some(n) = cx.item(item, &format!("{}/{i}", v.name)) {
            body.push(n);
        }
    }
    if cx.view.handlers.len() > MAX_HANDLERS {
        let span = cx.view.handlers[MAX_HANDLERS].span;
        cx.err(span, format!("a view holds at most {MAX_HANDLERS} event handlers"), "split the view");
    }
    let written: BTreeSet<String> = cx.view.handlers.iter().flat_map(|h| h.writes.iter().cloned()).collect();
    let bound: BTreeSet<String> = cx.view.binds.iter().map(|b| b.state.clone()).collect();
    // A field that is always rendered and enabled always sends its value
    // (a checkbox's hidden `false` is rendered with it).
    let always: BTreeSet<String> = cx.view.binds.iter().filter(|b| !b.conditional).map(|b| b.state.clone()).collect();
    for s in cx.view.states.iter_mut() {
        s.written = written.contains(&s.name);
        s.bound = bound.contains(&s.name);
        s.always_rendered = always.contains(&s.name);
    }
    if let (Some((Execution::Client, span)), false) = (v.declared, interactive) {
        cx.err(span, format!("`client view {}` has no state, so nothing of it would run in the browser", v.name),
            "remove `client`, or declare the state the browser keeps");
    }
    if !interactive && !cx.view.handlers.is_empty() {
        let span = cx.view.handlers[0].span;
        cx.err(span, "event handlers need state to change", "declare `state` in this view");
    }
    cx.view.body = body;
    let failed = cx.diags.len() > start;
    if failed { None } else { Some(cx.view) }
}

/// The derived values `reads` names, with the derived values those read, in
/// declaration order.
pub fn derives_for<'a>(v: &'a ViewIr, reads: &BTreeSet<String>) -> Vec<&'a DeriveIr> {
    let mut need: BTreeSet<&str> = reads.iter().map(String::as_str).collect();
    let mut out = Vec::new();
    for d in v.derives.iter().rev() {
        if need.contains(d.name.as_str()) {
            need.extend(d.reads.iter().map(String::as_str));
            out.push(d);
        }
    }
    out.reverse();
    out
}

/// The derived values a handler and its guards read, with the derived
/// values those read: the handler sees them computed from the state before
/// the event.
pub fn handler_derives<'a>(v: &'a ViewIr, h: &HandlerIr) -> Vec<&'a DeriveIr> {
    derives_for(v, &h.reads)
}

/// The generated function that runs handler `id` of view `view`. The
/// checker requires these to have no effect beyond computing new state
/// (fastc_check::effects::ui_handler_violations).
pub fn handler_function(view: &str, id: usize) -> String {
    format!("{HANDLER_PREFIX}{view}_{id}")
}

/// Prefix of generated handler functions.
pub const HANDLER_PREFIX: &str = "ui__handler_";
