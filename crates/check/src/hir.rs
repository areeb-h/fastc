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
    Record(TyRef),
    Sum(TyRef),
    /// `T?`: a T, or `none`.
    Opt(Box<Ty>),
    /// What `catch e` names when a call can fail in more than one way: a
    /// value of one of these types (records and sum types, sorted by id).
    Errs(Vec<Ty>),
    /// The result of a call that can fail: an ok value or one of the
    /// errors. Only `?` and `catch` accept it, so it is never stored.
    Fail(Box<Ty>, Vec<Ty>),
    /// Produced after an error was already reported; suppresses cascades.
    /// Never reaches code generation and has no surface syntax.
    Error,
}

/// A user type (record or sum): an index into `HProgram::types`, with the
/// facts code generation needs carried along.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TyRef {
    pub id: usize,
    pub name: String,
    /// Has reference-counted parts (a `str`, an array, or such a record).
    pub drop: bool,
}

impl Ty {
    /// Holds references that must be retained on copy and released at the
    /// end of its life.
    pub fn needs_drop(&self) -> bool {
        match self {
            Ty::Str | Ty::Array(_) => true,
            Ty::Record(r) | Ty::Sum(r) => r.drop,
            Ty::Opt(t) => t.needs_drop(),
            Ty::Errs(ts) => ts.iter().any(|t| t.needs_drop()),
            _ => false,
        }
    }
    pub fn name(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Float => "float".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Unit => "nothing".into(),
            Ty::Array(t) => format!("[{}]", t.name()),
            Ty::Record(r) | Ty::Sum(r) => r.name.clone(),
            Ty::Opt(t) => format!("{}?", t.name()),
            Ty::Errs(ts) => ts.iter().map(|t| t.name()).collect::<Vec<_>>().join(" | "),
            Ty::Fail(ok, errs) => format!("{} ! {}", ok.name(), Ty::Errs(errs.clone()).name()),
            Ty::Error => "?".into(),
        }
    }
    pub fn has_error(&self) -> bool {
        match self {
            Ty::Error => true,
            Ty::Array(t) | Ty::Opt(t) => t.has_error(),
            _ => false,
        }
    }
}

/// The value carried by a failure with one of `errs`: the type itself if
/// there is one, otherwise a union of them.
pub fn error_of(errs: &[Ty]) -> Ty {
    if errs.len() == 1 {
        errs[0].clone()
    } else {
        Ty::Errs(errs.to_vec())
    }
}

pub type LocalId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    Param,
    Var,
    LoopVar,
    /// Named by a `match` pattern or `if let`.
    Pattern,
    /// The error named by `catch e =>`.
    Caught,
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
    pub types: Vec<HType>,
    pub main: usize,
}

/// A record is a type with one variant, named like the type; a sum type
/// has one or more. The variant index is the tag.
#[derive(Clone, Debug)]
pub struct HType {
    pub name: String,
    pub sum: bool,
    pub variants: Vec<HVariant>,
    pub drop: bool,
}

#[derive(Clone, Debug)]
pub struct HVariant {
    pub name: String,
    pub fields: Vec<(String, Ty)>,
}

impl HType {
    /// A record's fields.
    pub fn fields(&self) -> &[(String, Ty)] {
        &self.variants[0].fields
    }
}

#[derive(Clone, Debug)]
pub struct HFn {
    pub name: String,
    pub params: Vec<LocalId>,
    /// The ok value; with `errs`, the function can fail with one of them.
    pub ret: Ty,
    pub errs: Option<Vec<Ty>>,
    pub locals: Vec<Local>,
    pub body: HBlock,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct HBlock {
    pub stmts: Vec<HStmt>,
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
    /// `p.x = v`, `xs[i] = v`, `p.xs[i].y = v`: a place with a non-empty path.
    PlaceSet { place: Place, value: HExpr },
    PlaceCompound { place: Place, op: Arith, value: HExpr },
    Expr(HExpr),
    If { cond: HExpr, then: HBlock, els: Option<HBlock> },
    While { cond: HExpr, body: HBlock },
    ForRange { var: Option<LocalId>, start: HExpr, end: HExpr, inclusive: bool, body: HBlock },
    ForArray { var: Option<LocalId>, arr: HExpr, body: HBlock },
    Return(Option<HExpr>),
    /// Return an error (a value of one of the function's error types).
    Raise(HExpr),
    /// `if let x = optional { … } else { … }`
    IfLet { local: LocalId, value: HExpr, then: HBlock, els: Option<HBlock> },
    Break,
    Continue,
}

/// Something that can be changed: a local, then field and index steps.
#[derive(Clone, Debug)]
pub struct Place {
    pub local: LocalId,
    pub path: Vec<Step>,
}

#[derive(Clone, Debug)]
pub enum Step {
    Field(usize),
    Index { index: HExpr, from_end: bool },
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
    /// `s.to_int()`: an `int?`.
    StrToInt,
    /// `panic(message)`: stops the program.
    Panic,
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
    Push(Place, Box<HExpr>),
    Pop(Place),
    /// A record value. `fields` are (field index, value) in source order;
    /// fields not listed are copied from `spread`.
    Record { spread: Option<Box<HExpr>>, fields: Vec<(usize, HExpr)> },
    /// A sum type value: variant `tag` with every field, in source order.
    Variant { tag: usize, fields: Vec<(usize, HExpr)> },
    Match { scrut: Box<HExpr>, arms: Vec<HArm> },
    /// `none`, of type `T?`.
    None,
    /// A T used where a `T?` is expected.
    Some(Box<HExpr>),
    /// `x?`, on a `T?` or a call that can fail.
    Try(Box<HExpr>),
    /// `x catch fallback`, on a `T?` or a call that can fail.
    Catch { value: Box<HExpr>, bind: Option<LocalId>, handler: Box<HHandler> },
    Field(Box<HExpr>, usize),
    Index { arr: Box<HExpr>, index: Box<HExpr>, from_end: bool },
    IfElse(Box<HExpr>, Box<HExpr>, Box<HExpr>),
}

#[derive(Clone, Debug)]
pub enum HHandler {
    Value(HExpr),
    /// `return`, `break`, `continue` or `panic(…)`: doesn't give a value.
    Jump(HStmt),
}

#[derive(Clone, Debug)]
pub struct HArm {
    pub pat: HPat,
    pub guard: Option<HExpr>,
    pub body: HArmBody,
}

#[derive(Clone, Debug)]
pub enum HArmBody {
    Expr(HExpr),
    Block(HBlock),
}

/// A pattern, checked against the scrutinee's type.
#[derive(Clone, Debug)]
pub enum HPat {
    Wild,
    Bind(LocalId),
    Int(i64),
    /// `lo <= x < hi`, or `lo <= x <= hi` when inclusive.
    Range { lo: i64, hi: i64, inclusive: bool },
    Bool(bool),
    Str(String),
    /// Variant `tag` (0 for a record), with patterns for the listed fields.
    Variant { tag: usize, fields: Vec<(usize, HPat)> },
    Or(Vec<HPat>),
    /// Matches an absent `T?`.
    None,
    /// Matches a present `T?` whose value matches the inner pattern.
    Some(Box<HPat>),
    /// Matches an error union holding member `k`, matched by the inner pattern.
    Member(usize, Box<HPat>),
}

#[derive(Clone, Debug)]
pub enum HPiece {
    Lit(String),
    Hole(HExpr, Option<FmtSpec>),
}
