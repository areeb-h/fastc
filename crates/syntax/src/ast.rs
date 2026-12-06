//! Untyped syntax tree, straight from the parser.

use crate::diag::Span;

#[derive(Clone, Debug)]
pub struct Program {
    pub fns: Vec<FnDecl>,
    pub types: Vec<TypeDecl>,
}

/// `type Point(x: float, y: float)`
#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub name: String,
    pub name_span: Span,
    pub fields: Vec<Param>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: FnBody,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum FnBody {
    Block(Block),
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub span: Span,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug)]
pub enum TypeExpr {
    Name(String, Span),
    Array(Box<TypeExpr>, Span),
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Name(_, s) | TypeExpr::Array(_, s) => *s,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    /// `name = value`: declares, or assigns to a `mut` binding (decided by the checker).
    Set { name: String, name_span: Span, value: Expr },
    /// `mut name = value` or `name: T = value` — always declares.
    Let { name: String, name_span: Span, mutable: bool, ty: Option<TypeExpr>, value: Expr },
    /// `target op= value` and `target[i] = value`.
    Assign { target: Expr, op: Option<BinOp>, value: Expr },
    Expr(Expr),
    If { cond: Expr, then: Block, els: Option<Box<Else>> },
    While { cond: Expr, body: Block },
    For { var: String, var_span: Span, iter: Expr, body: Block },
    Return(Option<Expr>),
    Break,
    Continue,
}

#[derive(Clone, Debug)]
pub enum Else {
    If(Stmt),
    Block(Block),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(Vec<StrPart>),
    Name(String),
    Array(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Range { start: Box<Expr>, end: Box<Expr>, inclusive: bool },
    Call { name: String, name_span: Span, args: Vec<Arg> },
    Method { recv: Box<Expr>, name: String, name_span: Span, args: Vec<Expr> },
    Index(Box<Expr>, Box<Expr>),
    Field { base: Box<Expr>, name: String, name_span: Span },
    IfElse(Box<Expr>, Box<Expr>, Box<Expr>),
    Error,
}

/// A call argument: `value`, `label: value`, or `...value` (spread).
#[derive(Clone, Debug)]
pub struct Arg {
    pub label: Option<(String, Span)>,
    pub spread: bool,
    pub value: Expr,
}

#[derive(Clone, Debug)]
pub enum StrPart {
    Lit(String),
    Hole(Box<Expr>, Option<FmtSpec>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FmtSpec {
    pub align: Option<char>,
    pub width: Option<u32>,
    pub prec: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul, Div, IntDiv, Mod,
    Eq, Ne, Lt, Le, Gt, Ge,
    And, Or,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+", Sub => "-", Mul => "*", Div => "/", IntDiv => "//", Mod => "%",
            Eq => "==", Ne => "!=", Lt => "<", Le => "<=", Gt => ">", Ge => ">=",
            And => "and", Or => "or",
        }
    }
}
