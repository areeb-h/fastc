//! Untyped syntax tree, straight from the parser.

use crate::diag::Span;

#[derive(Clone, Debug)]
pub struct Program {
    pub fns: Vec<FnDecl>,
    pub types: Vec<TypeDecl>,
    pub externs: Vec<ExternBlock>,
    /// `test "name" { … }`: left out of programs; `fastc test` and
    /// `fastc check` turn them into functions (ADR 0052).
    pub tests: Vec<TestDecl>,
    /// `view Name(…) { … }` (docs/ui-design.md): kept for UI facts and
    /// browser code; the parser also lowers each into a function in `fns`.
    pub views: Vec<crate::ui::ast::ViewDecl>,
    /// `database ledger`: the database this module's `sql` blocks use
    /// when they don't name one (ADR 0083 section 2).
    pub database: Option<DatabaseDecl>,
    /// `predicate name(…) { … }` declarations (ADR 0083 section 9).
    pub predicates: Vec<PredicateDecl>,
    /// `const NAME = value` declarations (ADR 0116).
    pub consts: Vec<ConstDecl>,
}

/// `const NAME = value` or `const NAME: T = value` at the top level of a
/// module (ADR 0116): a named value computed when compiling.
#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub name: String,
    pub name_span: Span,
    pub ty: Option<TypeExpr>,
    pub value: Expr,
    pub span: Span,
}

/// `database NAME` at the top level of a module.
#[derive(Clone, Debug)]
pub struct DatabaseDecl {
    pub name: String,
    pub name_span: Span,
    pub span: Span,
}

/// `predicate name(params) { SQL }` (ADR 0083 section 9): one SQL
/// expression over typed parameters, spliced into a `sql` block's text
/// by `@{name(args)}`. It isn't a value.
#[derive(Clone, Debug)]
pub struct PredicateDecl {
    pub name: String,
    pub name_span: Span,
    pub params: Vec<Param>,
    pub body: Vec<SqlPart>,
    pub span: Span,
}

/// `test "name" { … }` or `test "name" panics "text" { … }`.
#[derive(Clone, Debug)]
pub struct TestDecl {
    pub name: String,
    pub name_span: Span,
    /// The text the panic's message must contain.
    pub panics: Option<String>,
    /// `for pattern in [ … ]`: each element is a case run as a test of its
    /// own (ADR 0093 T3).
    pub cases: Option<Cases>,
    /// `(xs: [int])`: a property, called with generated arguments
    /// (ADR 0101). Empty for a plain test.
    pub params: Vec<Param>,
    pub body: Block,
    pub span: Span,
}

/// A test's cases: the pattern each element is bound to, and the elements
/// of the array literal written after `in`, at least one.
#[derive(Clone, Debug)]
pub struct Cases {
    pub pat: Pat,
    pub items: Vec<Expr>,
    pub span: Span,
}

/// `extern "math.h" link "m" { fn cbrt(x: c_double) -> c_double }`: C
/// functions declared from a header (ADR 0042). Nothing in one is exported.
#[derive(Clone, Debug)]
pub struct ExternBlock {
    /// The header as written, included as `<header>`.
    pub header: String,
    pub header_span: Span,
    /// Libraries linked with `-l`.
    pub links: Vec<(String, Span)>,
    pub handles: Vec<ExternHandle>,
    pub consts: Vec<ExternConst>,
    pub fns: Vec<ExternFn>,
    pub span: Span,
}

/// One C function in an `extern` block; its types are C's, like `c_int`.
#[derive(Clone, Debug)]
pub struct ExternFn {
    pub name: String,
    pub name_span: Span,
    pub params: Vec<ExternParam>,
    pub ret: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ExternParam {
    pub name: String,
    pub span: Span,
    pub mode: ParamMode,
    pub ty: TypeExpr,
}

/// How C uses a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamMode {
    /// Read during the call.
    In,
    /// `mut [byte]`: C may write to the buffer.
    Mut,
    /// `out Db`: C stores a handle through a pointer; it becomes a result.
    Out,
}

/// `type Db = ptr sqlite3 drop sqlite3_close` or `type Fd = c_int drop
/// close`: a value owning one C resource, closed after its last use.
#[derive(Clone, Debug)]
pub struct ExternHandle {
    pub name: String,
    pub name_span: Span,
    pub repr: HandleRepr,
    /// The C function that closes it.
    pub drop: String,
    pub drop_span: Span,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum HandleRepr {
    /// A pointer to the named C struct: `ptr sqlite3` is `sqlite3 *`.
    Ptr(String, Span),
    /// An integer, like a file descriptor.
    Int(TypeExpr),
}

/// `const SQLITE_OK: c_int`: a C constant, read once at its use.
#[derive(Clone, Debug)]
pub struct ExternConst {
    pub name: String,
    pub name_span: Span,
    pub ty: TypeExpr,
    pub span: Span,
}

/// `type Point(x: float, y: float)` or `type Shape = Circle(r: float) | Empty`.
#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub name: String,
    pub name_span: Span,
    /// `[T, U: Eq]` after the name (ADR 0058).
    pub generics: Vec<TypeParam>,
    pub body: TypeBody,
    /// `json(case: camel, omit_none, …)` after the fields (ADR 0060).
    pub json: Vec<JsonOption>,
    /// `sealed` and `opaque` after a record's fields (ADR 0062).
    pub access: Access,
    /// `builtin type`: known to the compiler (ADR 0062 section 4).
    pub builtin: Option<Span>,
    pub span: Span,
}

/// Who may build a type and who may look inside it, outside the module
/// declaring it (ADR 0062 section 1): the words' spans when written; and
/// the constraints it gives up, `without(Encode, Eq)` (section 2); and
/// `literal`, taking text written in the source (section 3); and
/// `layout(c)` or `layout(packed)`, fixing its bytes (ADR 0069); and
/// `table NAME`, binding a record to a table (ADR 0083 section 10).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub sealed: Option<Span>,
    pub opaque: Option<Span>,
    /// Accepts a string literal without holes (section 3).
    pub literal: Option<Span>,
    pub without: Option<(Vec<(String, Span)>, Span)>,
    pub layout: Option<(Layout, Span)>,
    /// `table NAME`: the record is a row of table NAME of its module's
    /// database (ADR 0083 section 10); the name and its span.
    pub table: Option<(String, Span)>,
}

/// A record's layout, when the type asks for one (ADR 0069).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Declaration order with C's alignment and padding.
    C,
    /// Declaration order with no padding.
    Packed,
}

/// One option of a type's `json(…)` clause (ADR 0060), checked by the
/// checker: `case: camel`, `omit_none`, `deny_unknown`, `skip: [a, b]`,
/// `rename: [title: "name"]`, `visible: [email: owner]`.
#[derive(Clone, Debug)]
pub struct JsonOption {
    pub name: String,
    pub span: Span,
    pub value: JsonValue,
}

#[derive(Clone, Debug)]
pub enum JsonValue {
    /// A flag: `omit_none`.
    None,
    /// `case: camel`.
    Word(String, Span),
    /// `skip: [a, b]`.
    Names(Vec<(String, Span)>),
    /// `rename: [title: "name"]`.
    Renames(Vec<(String, Span, String)>),
    /// `visible: [email: owner_or_admin]`: fields and functions (ADR 0061).
    Rules(Vec<(String, Span, String, Span)>),
}

#[derive(Clone, Debug)]
pub enum TypeBody {
    Record(Vec<Param>),
    Sum(Vec<Variant>),
    /// `interface Shape { fn area(self) -> float }` (ADR 0058): a
    /// constraint, sharing the names of types.
    Interface(Vec<InterfaceFn>),
}

/// One function an interface lists: its parameters after `self`.
#[derive(Clone, Debug)]
pub struct InterfaceFn {
    pub name: String,
    pub span: Span,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub fails: Option<Fails>,
}

/// One alternative of a sum type: `Circle(r: float)`, or `Empty` with no fields.
#[derive(Clone, Debug)]
pub struct Variant {
    pub name: String,
    pub span: Span,
    pub fields: Vec<Param>,
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub synchronous: bool,
    pub asynchronous: bool,
    pub name: String,
    pub name_span: Span,
    /// `fn first[T](…)`: type parameters (ADR 0058).
    pub generics: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    /// `-> T fails E | F`: error types; an empty set means inferred `fails`.
    pub fails: Option<Fails>,
    pub body: FnBody,
    /// `builtin fn` or `= builtin` (ADR 0062 section 4).
    pub builtin: Option<BuiltinMark>,
    pub span: Span,
}

/// How a std declaration is known to the compiler (ADR 0062 section 4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BuiltinMark {
    /// `builtin fn f(…) { … }`: written in fastc, known to the compiler.
    Known(Span),
    /// `fn f(…) = builtin`: written by the compiler.
    Compiler(Span),
}

impl BuiltinMark {
    pub fn span(self) -> Span {
        match self {
            BuiltinMark::Known(s) | BuiltinMark::Compiler(s) => s,
        }
    }
}

/// `T`, or `T: Ordered + Show`: a type parameter and its constraints.
#[derive(Clone, Debug)]
pub struct TypeParam {
    pub name: String,
    pub span: Span,
    pub bounds: Vec<(String, Span)>,
}

#[derive(Clone, Debug)]
pub struct Fails {
    pub errs: Vec<TypeExpr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum FnBody {
    Block(Block),
    Expr(Expr),
    /// `= builtin`: the compiler writes it.
    Builtin(Span),
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub span: Span,
    pub ty: TypeExpr,
    /// `name: T = value` (ADR 0055): evaluated by the hidden function
    /// `default_function(owner, nth, index)` when the argument is left out.
    pub default: Option<Expr>,
    /// `name: borrow T` (ADR 0067 O2b): the word's span. The checker
    /// proves the function only reads the parameter.
    pub borrow: Option<Span>,
    /// `name: mut T` (ADR 0073): the word's span. The function reads and
    /// changes the caller's `mut` variable in place.
    pub mutable: Option<Span>,
}

#[derive(Clone, Debug)]
pub enum TypeExpr {
    Name(String, Span),
    /// `Page[int]`: a generic type and its type arguments.
    Applied(String, Vec<TypeExpr>, Span),
    Array(Box<TypeExpr>, Span),
    /// `T?`
    Opt(Box<TypeExpr>, Span),
    /// `(A, B)`
    Tuple(Vec<TypeExpr>, Span),
    /// `{K: V}`
    Map(Box<TypeExpr>, Box<TypeExpr>, Span),
    /// `fn(A, B) -> R`, or `fn(A)` for one that returns nothing.
    /// `fn(A) -> R fails E | F`: parameters, result, and the errors it can
    /// fail with, none when it can't fail (ADR 0054).
    Fn(Vec<TypeExpr>, Option<Box<TypeExpr>>, Vec<TypeExpr>, Span),
    /// `SqlError | AuthError`: a set of errors, as a type argument standing
    /// for one (ADR 0058).
    Union(Vec<TypeExpr>, Span),
    /// `18` in `decimal[18, 2]`, the one type written with numbers (ADR
    /// 0086).
    Size(i128, Span),
}

impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Name(_, s) | TypeExpr::Applied(_, _, s) | TypeExpr::Array(_, s) | TypeExpr::Opt(_, s) | TypeExpr::Tuple(_, s) | TypeExpr::Map(_, _, s) | TypeExpr::Fn(_, _, _, s) | TypeExpr::Union(_, s) | TypeExpr::Size(_, s) => *s,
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
    /// `for x in …` or `for (k, v) in …`: the pattern can't fail.
    For { pat: Pat, iter: Expr, body: Block },
    /// `(a, b) = value`: each new name is declared and each existing one
    /// assigned (ADR 0102); the pattern can't fail. `mut (a, b) = value`
    /// declares every name, mutable.
    Destructure { pat: Pat, value: Expr, mutable: bool },
    /// `(xs[i], p.f, a) = value`: a tuple whose targets include a place
    /// (ADR 0102); `target` is the tuple as written.
    TupleAssign { target: Expr, value: Expr },
    Return(Option<Expr>),
    /// `fail value`: explicitly leave with a typed error.
    Fail(Expr),
    /// `if let name = optional { … } else { … }`
    IfLet { name: String, name_span: Span, value: Expr, then: Block, els: Option<Block> },
    Break,
    Continue,
    /// `region name { … }` (ADR 0067 O5): what the block allocates is
    /// freed together when it ends.
    Region { name: String, name_span: Span, body: Block },
}

#[derive(Clone, Debug)]
pub enum Else {
    If(Box<Stmt>),
    Block(Block),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// Wide enough for every integer type; the checker decides if it fits.
    Int(i128),
    /// The digits as written too: an exact decimal where one is expected,
    /// or with a `d` (ADR 0086).
    Float(f64, crate::lexer::Exact),
    /// `'a'`: a `byte` (ADR 0082).
    Byte(u8),
    Bool(bool),
    Str(Vec<StrPart>),
    /// `sql { … }` or `sql NAME { … }` (ADR 0083 section 3).
    Sql { database: Option<String>, parts: Vec<SqlPart> },
    Name(String),
    Array(Vec<Expr>),
    /// `{k: v, …}`, or `{}`.
    Map(Vec<(Expr, Expr)>),
    /// `(a, b)`: two or more values.
    Tuple(Vec<Expr>),
    /// `x => body` or `(a, b) => body`; `types` has one entry per
    /// parameter, each `Some` for `(a: int, b: int) => body` (ADR 0116)
    /// and every one `None` otherwise.
    Lambda { params: Vec<(String, Span)>, types: Vec<Option<TypeExpr>>, body: Box<Expr> },
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Range { start: Box<Expr>, end: Box<Expr>, inclusive: bool },
    /// `targs` are explicit type arguments, `f[int](…)` (ADR 0058); empty
    /// when inferred.
    Call { name: String, name_span: Span, targs: Vec<TypeExpr>, args: Vec<Arg> },
    /// `f(…)` where `f` is written as an expression that isn't a name or a
    /// field: `ops["add"](2, 3)`, `multiplier(10)(5)` (ADR 0133).
    CallValue(Box<Expr>, Vec<Arg>),
    /// `named` holds `label: value` arguments, after the positional ones;
    /// `targs` the explicit type arguments of `x.f[T](…)`.
    Method { recv: Box<Expr>, name: String, name_span: Span, targs: Vec<TypeExpr>, args: Vec<Expr>, named: Box<[(String, Span, Expr)]> },
    Index(Box<Expr>, Box<Expr>),
    /// `s[a..b]`, `s[a..]` or `s[..b]`.
    Slice { base: Box<Expr>, start: Option<Box<Expr>>, end: Option<Box<Expr>> },
    Field { base: Box<Expr>, name: String, name_span: Span },
    /// `base with (field: value, …)`: a copy with fields changed (ADR 0055).
    With { base: Box<Expr>, fields: Vec<(String, Span, Expr)> },
    IfElse(Box<Expr>, Box<Expr>, Box<Expr>),
    Match { scrut: Box<Expr>, arms: Vec<Arm> },
    None,
    /// `x?`: an absent value or an error is passed up to the caller.
    Try(Box<Expr>),
    /// `x catch fallback` or `x catch e => fallback`.
    Catch { value: Box<Expr>, bind: Option<(String, Span)>, handler: Box<Handler> },
    /// `transaction [read | serializable | snapshot | read serializable] db as tx { … }` (ADR 0083
    /// section 8): `handle` is a name or a field path, `name` the handle
    /// the body uses; the block's last line may be its value; `limits`
    /// its `lock_timeout` and `statement_timeout` (ADR 0084 PG3c).
    Transaction { mode: TxMode, handle: Box<Expr>, name: String, name_span: Span, limits: TxLimits, body: Block },
    /// What an `assert … fails` report shows (ADR 0093 T2), as a `str`:
    /// the value as `print` shows it, `nothing` when it is nothing, or its
    /// type's name when it can't be shown or isn't `Log`. With `must_fail`, `value` is
    /// the `catch` of the asserted call, which must be a call that can fail.
    Shown { value: Box<Expr>, must_fail: bool },
    /// Row `index` of a test's cases, the only one evaluated, typed with
    /// every row as the array they're written as (`crate::testing`).
    CaseRow { rows: Vec<Expr>, index: usize },
    Error,
}

/// A transaction block's kind (ADR 0083 section 8; ADR 0084 Revision 2
/// adds `snapshot` and `read serializable`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxMode {
    Write,
    Read,
    Serializable,
    Snapshot,
    ReadSerializable,
}

/// A `transaction` block's limits, `lock_timeout 2s` and
/// `statement_timeout 30s` after its handle (ADR 0084 PG3c).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TxLimits {
    pub lock: Option<TxLimit>,
    pub statement: Option<TxLimit>,
}

/// One limit: milliseconds, from 1 to a day, and where it is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxLimit {
    pub ms: u32,
    pub span: Span,
}

/// The longest limit a block may set, a day in milliseconds.
pub const TX_LIMIT_MAX_MS: u32 = 86_400_000;

/// What `catch` does instead: give a value, or leave with `return`,
/// `break` or `continue`.
#[derive(Clone, Debug)]
pub enum Handler {
    Value(Expr),
    Jump(Stmt),
    /// `catch e { … }`: statements, ending with the value or leaving
    /// (ADR 0082).
    Block(Block),
}

/// `pattern if guard => body`
#[derive(Clone, Debug)]
pub struct Arm {
    pub pat: Pat,
    pub guard: Option<Expr>,
    pub body: ArmBody,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ArmBody {
    Expr(Expr),
    /// `=> { … }`: the `match` is then a statement.
    Block(Block),
}

#[derive(Clone, Debug)]
pub struct Pat {
    pub kind: PatKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatKind {
    /// `_`
    Wild,
    /// `none`, for a `T?`.
    None,
    /// A lowercase name: matches anything and names it.
    Bind(String),
    Int(i64),
    Bool(bool),
    Str(String),
    /// `lo..hi` (half-open) or `lo..=hi`.
    Range { lo: i64, hi: i64, inclusive: bool },
    /// `'a'`, matching a `byte` (ADR 0082).
    Byte(u8),
    /// `'a'..='z'`: a range of bytes.
    ByteRange { lo: u8, hi: u8, inclusive: bool },
    /// `Circle`, `Circle(r)`, `Rect(w: width, h: _)`: only the listed fields are checked.
    Variant { name: String, fields: Vec<FieldPat> },
    /// `a | b | c`
    Or(Vec<Pat>),
    /// `(p, q)`
    Tuple(Vec<Pat>),
}

/// `name: pattern`, `name:` (binds the field to its own name), or a
/// pattern by position, with an empty name (ADR 0055).
#[derive(Clone, Debug)]
pub struct FieldPat {
    /// Empty for an entry matched by position (`Int(0)`, `Pair(_, x)`).
    pub name: String,
    pub span: Span,
    pub pat: Option<Pat>,
}

/// A call argument: `value`, `label: value`, `label:`, or `...value` (spread).
#[derive(Clone, Debug)]
pub struct Arg {
    pub label: Option<(String, Span)>,
    pub spread: bool,
    pub value: Expr,
}

#[derive(Clone, Debug)]
pub enum SqlPart {
    /// SQL text, verbatim, and where it is.
    Text(String, Span),
    /// A value bound as a parameter: `$name`, `$a.b` or `$(expr)`.
    Value(Expr),
    /// `@{name(args)}`: a predicate's text spliced in parentheses, its
    /// arguments evaluated once, left to right (ADR 0083 section 9).
    Splice { name: String, name_span: Span, args: Vec<Expr>, span: Span },
}

#[derive(Clone, Debug)]
pub enum StrPart {
    Lit(String),
    Hole(Box<Expr>, Option<FmtSpec>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FmtSpec {
    /// `<`, `>` or `^`, or `0`: right-aligned, filled with zeros after
    /// any sign (`{n:06}`, numbers only).
    pub align: Option<char>,
    pub width: Option<u32>,
    pub prec: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    /// `~x`
    BitNot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add, Sub, Mul, Div, IntDiv, Mod,
    Eq, Ne, Lt, Le, Gt, Ge,
    And, Or,
    BitAnd, BitOr, BitXor, Shl, Shr,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+", Sub => "-", Mul => "*", Div => "/", IntDiv => "//", Mod => "%",
            Eq => "==", Ne => "!=", Lt => "<", Le => "<=", Gt => ">", Ge => ">=",
            And => "and", Or => "or",
            BitAnd => "&", BitOr => "|", BitXor => "^", Shl => "<<", Shr => ">>",
        }
    }
}
