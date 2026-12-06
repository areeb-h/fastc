//! Typed, resolved program: what the checker hands to code generation.
//! Every name is resolved, every operator is specialized to its operand type,
//! and every statement knows its source line.

use fastc_syntax::ast::FmtSpec;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Int,
    /// An integer of an exact width other than `int`'s 64 bits.
    Fixed(Fixed),
    Float,
    Bool,
    Str,
    Unit,
    Array(Box<Ty>),
    Record(TyRef),
    Sum(TyRef),
    /// `T?`: a T, or `none`.
    Opt(Box<Ty>),
    /// `(A, B)`: two or more values.
    Tuple(Vec<Ty>),
    /// What `catch e` names when a call can fail in more than one way: a
    /// value of one of these types (records and sum types, sorted by id).
    Errs(Vec<Ty>),
    /// The result of a call that can fail: an ok value or one of the
    /// errors. Only `?` and `catch` accept it, so it is never stored.
    Fail(Box<Ty>, Vec<Ty>),
    /// `fn(A) -> R`: only ever a parameter's type (ADR 0007). Calls that
    /// pass one are specialized, so it never reaches code generation.
    Fn(Vec<Ty>, Box<Ty>),
    /// Produced after an error was already reported; suppresses cascades.
    /// Never reaches code generation and has no surface syntax.
    Error,
}

/// The exact-width integer types (ADR 0006). `int` is the 64-bit one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fixed {
    I8,
    I16,
    I32,
    Byte,
    U16,
    U32,
    U64,
}

impl Fixed {
    pub const ALL: [Fixed; 7] = [Fixed::I8, Fixed::I16, Fixed::I32, Fixed::Byte, Fixed::U16, Fixed::U32, Fixed::U64];

    pub fn name(self) -> &'static str {
        match self {
            Fixed::I8 => "i8",
            Fixed::I16 => "i16",
            Fixed::I32 => "i32",
            Fixed::Byte => "byte",
            Fixed::U16 => "u16",
            Fixed::U32 => "u32",
            Fixed::U64 => "u64",
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, Fixed::I8 | Fixed::I16 | Fixed::I32)
    }
    pub fn bits(self) -> u32 {
        match self {
            Fixed::I8 | Fixed::Byte => 8,
            Fixed::I16 | Fixed::U16 => 16,
            Fixed::I32 | Fixed::U32 => 32,
            Fixed::U64 => 64,
        }
    }
    /// Does `v` fit?
    pub fn holds(self, v: i128) -> bool {
        let bits = self.bits();
        if self.signed() {
            (-(1i128 << (bits - 1))..(1i128 << (bits - 1))).contains(&v)
        } else {
            (0..(1i128 << bits)).contains(&v)
        }
    }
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
            Ty::Errs(ts) | Ty::Tuple(ts) => ts.iter().any(|t| t.needs_drop()),
            _ => false,
        }
    }
    pub fn name(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Fixed(f) => f.name().into(),
            Ty::Float => "float".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Unit => "nothing".into(),
            Ty::Array(t) => format!("[{}]", t.name()),
            Ty::Record(r) | Ty::Sum(r) => r.name.clone(),
            Ty::Opt(t) => format!("{}?", t.name()),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ")),
            Ty::Errs(ts) => ts.iter().map(|t| t.name()).collect::<Vec<_>>().join(" | "),
            Ty::Fail(ok, errs) => format!("{} ! {}", ok.name(), Ty::Errs(errs.clone()).name()),
            Ty::Fn(ps, r) if **r == Ty::Unit => format!("fn({})", ps.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ")),
            Ty::Fn(ps, r) => format!("fn({}) -> {}", ps.iter().map(|t| t.name()).collect::<Vec<_>>().join(", "), r.name()),
            Ty::Error => "?".into(),
        }
    }
    /// Has an order, for `<` and sorting: numbers, strings, and tuples of
    /// ordered types (compared element by element).
    pub fn ordered(&self) -> bool {
        match self {
            Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Str => true,
            Ty::Tuple(ts) => ts.iter().all(|t| t.ordered()),
            _ => false,
        }
    }
    /// `int` or one of the exact-width integers.
    pub fn is_integer(&self) -> bool {
        matches!(self, Ty::Int | Ty::Fixed(_))
    }
    pub fn has_error(&self) -> bool {
        match self {
            Ty::Error => true,
            Ty::Array(t) | Ty::Opt(t) => t.has_error(),
            Ty::Tuple(ts) => ts.iter().any(|t| t.has_error()),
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
    /// 0, or which copy this is of a function specialized for the
    /// functions passed to it.
    pub instance: usize,
    pub params: Vec<LocalId>,
    /// The ok value; with `errs`, the function can fail with one of them.
    pub ret: Ty,
    pub errs: Option<Vec<Ty>>,
    pub locals: Vec<Local>,
    pub body: HBlock,
    pub line: usize,
}

impl HFn {
    /// Takes a function, so only its specialized copies are compiled.
    pub fn is_generic(&self) -> bool {
        self.params.iter().any(|&p| matches!(self.locals[p].ty, Ty::Fn(..)))
    }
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
    /// Statements in the enclosing scope, as if written one after another
    /// (what `(a, b) = pair` becomes).
    Seq(Vec<HStmt>),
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
    /// `&`, `|`, `^` on two integers of one type (ADR 0011).
    BitAnd,
    BitOr,
    BitXor,
    /// `<<` and `>>`: the amount is any integer type; the result has the
    /// left operand's type.
    Shl,
    Shr,
}

impl Arith {
    /// Gives a value of its left operand's type, not a float.
    pub fn keeps_type(self) -> bool {
        !matches!(self, Arith::IntDivFloat | Arith::FloatAdd | Arith::FloatSub | Arith::FloatMul | Arith::FloatDiv)
    }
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
    /// `x.to(T)` between integer types: panics if the value doesn't fit.
    IntTo,
    /// `x.wrap(T)` between integer types: keeps the low bits.
    IntWrap,
    /// `panic(message)`: stops the program.
    Panic,
    /// `xs.enumerate()`: `[(int, T)]`.
    Enumerate,
}

/// A builtin that runs a lambda on each element of an array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Each {
    Map,
    Filter,
    /// `xs.reduce(init, (acc, x) => …)`
    Reduce,
    Any,
    All,
    Find,
    SortBy,
}

/// `x => body`, or a named function passed as one.
#[derive(Clone, Debug)]
pub struct HLambda {
    pub params: Vec<LocalId>,
    pub body: HExpr,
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
    Tuple(Vec<HExpr>),
    IntNeg(Box<HExpr>),
    FloatNeg(Box<HExpr>),
    /// `~x` on an integer.
    BitNot(Box<HExpr>),
    Not(Box<HExpr>),
    Arith(Arith, Box<HExpr>, Box<HExpr>),
    /// Comparison; the operand type is `lhs.ty`.
    Cmp(Cmp, Box<HExpr>, Box<HExpr>),
    And(Box<HExpr>, Box<HExpr>),
    Or(Box<HExpr>, Box<HExpr>),
    Call(usize, Vec<HExpr>),
    /// A function argument: only in a call to a function that takes one.
    Lambda(Box<HLambda>),
    /// Calling a parameter of function type.
    CallParam(LocalId, Vec<HExpr>),
    /// A lambda's body in place of a call: each local is bound to its
    /// argument, which it borrows, and then the body gives the value.
    Inline { binds: Vec<(LocalId, HExpr)>, body: Box<HExpr> },
    /// A loop over `arr` running `lambda` on each element; `init` is
    /// `reduce`'s starting value.
    Each { op: Each, arr: Box<HExpr>, init: Option<Box<HExpr>>, lambda: Box<HLambda> },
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
