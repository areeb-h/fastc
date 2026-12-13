//! Untyped syntax of `view` declarations (docs/ui-grammar.md). Ordinary
//! Fastc expressions, statements, patterns and types are reused unchanged.

use crate::ast::{Block, Expr, Param, Pat};
use crate::diag::Span;

/// Where a view's code runs. `view` and `server view` run on the server:
/// rendering, and for a view with `state` its handlers, are native code.
/// A `client view` is rendered by the server, then runs in the browser as
/// the same program built for WebAssembly (ADR 0068). The execution
/// boundary never changes implicitly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Execution {
    Server,
    Client,
}

impl Execution {
    pub fn name(self) -> &'static str {
        match self {
            Execution::Server => "server",
            Execution::Client => "client",
        }
    }
}

/// `view Name(params) { items }`, optionally prefixed with `client` or
/// `server`.
#[derive(Clone, Debug)]
pub struct ViewDecl {
    pub name: String,
    pub name_span: Span,
    pub declared: Option<(Execution, Span)>,
    pub params: Vec<Param>,
    pub body: UiBlock,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct UiBlock {
    pub items: Vec<UiItem>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum UiItem {
    /// `state count = 0` or `state name: str = ""`.
    State { name: String, name_span: Span, ty: Option<crate::ast::TypeExpr>, init: Expr, span: Span },
    /// `derive total = price * count`.
    Derive { name: String, name_span: Span, value: Expr, span: Span },
    /// `name(args) { children }`: an element, a view or, with no block, an
    /// ordinary call, decided after resolution.
    Node(UiNode),
    /// Any other expression: a text or view child.
    Expr(Expr),
    If { cond: Expr, then: UiBlock, els: Option<UiBlock>, span: Span },
    /// `for item in items by item.id { … } empty { … }`.
    For { name: String, name_span: Span, iter: Expr, key: Expr, body: UiBlock, empty: Option<UiBlock>, span: Span },
    Match { scrut: Expr, arms: Vec<UiArm>, span: Span },
}

#[derive(Clone, Debug)]
pub struct UiArm {
    pub pat: Pat,
    pub guard: Option<Expr>,
    pub body: UiBlock,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct UiNode {
    pub name: String,
    pub name_span: Span,
    /// `None` when no parentheses were written.
    pub args: Option<Vec<UiArg>>,
    pub block: Option<UiBlock>,
    pub span: Span,
}

/// `path: value`, or a value by position (`path` is `None`).
#[derive(Clone, Debug)]
pub struct UiArg {
    pub path: Option<Vec<(String, Span)>>,
    pub value: UiValue,
    pub span: Span,
}

impl UiArg {
    /// The property path joined with dots, as written.
    pub fn path_text(&self) -> Option<String> {
        self.path.as_ref().map(|p| p.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join("."))
    }
}

#[derive(Clone, Debug)]
pub enum UiValue {
    Expr(Expr),
    /// `{ count += 1 }`: statements run when an event fires.
    Handler(Block),
    /// `bind query`: a two-way binding to a state variable.
    Bind(String, Span),
}
