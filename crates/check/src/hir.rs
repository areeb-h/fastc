//! Typed, resolved program: what the checker hands to code generation.
//! Every name is resolved, every operator is specialized to its operand type,
//! and every statement knows its source line.

use fastc_syntax::ast::FmtSpec;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Int,
    Float,
    Bool,
    Str,
    Unit,
    Array(Box<Ty>),
    /// Produced after an error was already reported; suppresses cascades.
    /// Never reaches code generation and has no surface syntax.
    Error,
}

impl Ty {
    pub fn is_heap(&self) -> bool {
        matches!(self, Ty::Str | Ty::Array(_))
    }
    pub fn name(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Float => "float".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Unit => "nothing".into(),
            Ty::Array(t) => format!("[{}]", t.name()),
            Ty::Error => "?".into(),
        }
    }
    pub fn has_error(&self) -> bool {
        match self {
            Ty::Error => true,
            Ty::Array(t) => t.has_error(),
            _ => false,
        }
    }
}

pub type LocalId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    Param,
    Var,
    LoopVar,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Ty,
    pub kind: LocalKind,
    pub mutable: bool,
}

#[derive(Clone, Debug)]
pub struct HProgram {
    pub fns: Vec<HFn>,
    pub main: usize,
}

#[derive(Clone, Debug)]
pub struct HFn {
    pub name: String,
    pub params: Vec<LocalId>,
    pub ret: Ty,
    pub locals: Vec<Local>,
    pub body: HBlock,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct HBlock {
    pub stmts: Vec<HStmt>,
    /// The block's value (function bodies only).
    pub tail: Option<HExpr>,
    pub end_line: usize,
}

#[derive(Clone, Debug)]
pub struct HStmt {
    pub kind: HStmtKind,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub enum HStmtKind {
    Let { local: LocalId, value: HExpr },
    Assign { local: LocalId, value: HExpr },
    Compound { local: LocalId, op: Arith, value: HExpr },
    IndexSet { local: LocalId, index: HExpr, from_end: bool, value: HExpr },
    IndexCompound { local: LocalId, index: HExpr, from_end: bool, op: Arith, value: HExpr },
    Expr(HExpr),
    If { cond: HExpr, then: HBlock, els: Option<HBlock> },
    While { cond: HExpr, body: HBlock },
    ForRange { var: Option<LocalId>, start: HExpr, end: HExpr, inclusive: bool, body: HBlock },
    ForArray { var: Option<LocalId>, arr: HExpr, body: HBlock },
    Return(Option<HExpr>),
    Break,
    Continue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arith {
    IntAdd,
    IntSub,
    IntMul,
    /// `/` on two ints: always a float.
    IntDivFloat,
    /// `//`: euclidean integer division.
    IntDiv,
    /// `%`: euclidean remainder.
    IntMod,
    FloatAdd,
    FloatSub,
    FloatMul,
    FloatDiv,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Print,
    ArrCount,
    StrCount,
    SumInt,
    SumFloat,
    IntToFloat,
    FloatToInt,
    IntAbs,
    FloatAbs,
    Sqrt,
}

#[derive(Clone, Debug)]
pub struct HExpr {
    pub kind: HExprKind,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub enum HExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Interp(Vec<HPiece>),
    Local(LocalId),
    Array(Vec<HExpr>),
    IntNeg(Box<HExpr>),
    FloatNeg(Box<HExpr>),
    Not(Box<HExpr>),
    Arith(Arith, Box<HExpr>, Box<HExpr>),
    /// Comparison; the operand type is `lhs.ty`.
    Cmp(Cmp, Box<HExpr>, Box<HExpr>),
    And(Box<HExpr>, Box<HExpr>),
    Or(Box<HExpr>, Box<HExpr>),
    Call(usize, Vec<HExpr>),
    Builtin(Builtin, Vec<HExpr>),
    Push(LocalId, Box<HExpr>),
    Pop(LocalId),
    Index { arr: Box<HExpr>, index: Box<HExpr>, from_end: bool },
    IfElse(Box<HExpr>, Box<HExpr>, Box<HExpr>),
}

#[derive(Clone, Debug)]
pub enum HPiece {
    Lit(String),
    Hole(HExpr, Option<FmtSpec>),
}
