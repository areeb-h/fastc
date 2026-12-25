//! Typed, resolved program: what the checker hands to code generation.
//! Every name is resolved, every operator is specialized to its operand type,
//! and every statement knows its source line.

pub use fastc_data::ir::DatabaseFacts;
use fastc_syntax::ast::FmtSpec;
use fastc_syntax::diag::Span;

mod boundary;
mod declared;
pub use boundary::{CKind, CType, HExtern};
mod wrap;
pub use wrap::Wrap;
pub use declared::{ByteOrder, Entries, HType, HVariant, RecordLayout};
mod text_op;
pub use text_op::TextOp;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Int,
    /// An integer of an exact width other than `int`'s 64 bits.
    Fixed(Fixed),
    /// `decimal[P, S]` (ADR 0086): an integer count of 10^-S, held in 64
    /// bits up to 18 digits and in 128 up to 38.
    Decimal(Dec),
    Float,
    Bool,
    Str,
    Unit,
    Array(Box<Ty>),
    /// `{K: V}` (ADRs 0003 and 0013).
    Map(Box<Ty>, Box<Ty>),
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
    /// A handle owning one C resource (ADR 0042): an index into
    /// `HProgram::handles`. Reference-counted; closed after its last use.
    Handle(TyRef),
    /// `Block[T]` from std.memory (ADR 0067 O6): an owned block of plain
    /// elements, with no count. The checker proves each is consumed
    /// exactly once on every path (`linear.rs`).
    Block(Box<Ty>),
    /// `fn(A) -> R`. As a function's parameter, calls that pass one are
    /// specialized (ADR 0007). Anywhere else it is a function value (ADR
    /// 0008), lowered to a generated sum type before code generation, so
    /// it never reaches it.
    Fn(Vec<Ty>, Box<Ty>),
    /// A type parameter, inside a generic function (ADR 0058). Replaced by
    /// a concrete type in each copy, so it never reaches code generation.
    Param(TyParam),
    /// Produced after an error was already reported; suppresses cascades.
    /// Never reaches code generation and has no surface syntax.
    Error,
}

/// A generic function's type parameter: its position, its name, and the
/// builtin constraints it has (`bound::EQ` and the rest).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TyParam {
    pub index: usize,
    pub name: String,
    pub bounds: u8,
    /// The interfaces it requires, by type number.
    pub ifaces: Vec<usize>,
}

/// The builtin interfaces a type parameter can require (ADR 0058).
pub mod bound {
    pub const EQ: u8 = 1;
    pub const ORDERED: u8 = 2;
    pub const HASH: u8 = 4;
    pub const SHOW: u8 = 8;
    /// Written as JSON (ADR 0062).
    pub const ENCODE: u8 = 16;
    /// Read from JSON (ADR 0062).
    pub const DECODE: u8 = 32;
    /// Converts to and from JSON (ADR 0056): both.
    pub const DATA: u8 = ENCODE | DECODE;
    /// Written in operational logs and panic messages (ADR 0063).
    pub const LOG: u8 = 64;

    /// The builtin interface named `name`.
    pub fn named(name: &str) -> Option<u8> {
        Some(match name {
            "Eq" => EQ,
            "Ordered" => ORDERED,
            "Hash" => HASH,
            "Show" => SHOW,
            "Encode" => ENCODE,
            "Decode" => DECODE,
            "Data" => DATA,
            "Log" => LOG,
            _ => return None,
        })
    }

    /// The names of the interfaces in `bits`, for messages, `Data` for
    /// both of its halves.
    pub fn names(bits: u8) -> Vec<&'static str> {
        let halves = if bits & DATA == DATA { DATA } else { 0 };
        [(EQ, "Eq"), (ORDERED, "Ordered"), (HASH, "Hash"), (SHOW, "Show"), (DATA, "Data"), (ENCODE, "Encode"), (DECODE, "Decode"), (LOG, "Log")].into_iter()
            .filter(|&(b, _)| if b == DATA { halves == DATA } else { bits & b != 0 && halves & b == 0 }).map(|(_, n)| n).collect()
    }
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
    /// As written in the source: what diagnostics and printing show.
    pub name: String,
    /// The C identifier stem, unique across modules.
    pub c: String,
    /// Has reference-counted parts (a `str`, an array, or such a record).
    pub drop: bool,
    /// A generic type's type arguments, while checking: `Page[int]` is
    /// `Page` with `[int]`. Compiled types have none (ADR 0058).
    pub args: Vec<Ty>,
}

/// A decimal type's precision (significant digits) and scale (digits
/// after the point), `scale <= digits <= Dec::MAX`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dec {
    pub digits: u32,
    pub scale: u32,
}

impl Dec {
    pub const MAX: u32 = fastc_syntax::lexer::Exact::MAX;
    /// The digits before the point.
    pub fn whole(self) -> u32 { self.digits - self.scale }
    /// Held in 128 bits, not 64.
    pub fn wide(self) -> bool { self.digits > 18 }
    pub fn name(self) -> String { format!("decimal[{}, {}]", self.digits, self.scale) }
}

/// How a decimal is rounded: `mode:`, always written out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding { HalfEven, HalfUp, HalfDown, Up, Down, Ceiling, Floor }

impl Rounding {
    /// In the order the runtime numbers them (`FcRounding` in dec.h).
    pub const ALL: [(&'static str, Rounding); 7] = [("HalfEven", Rounding::HalfEven), ("HalfUp", Rounding::HalfUp), ("HalfDown", Rounding::HalfDown),
        ("Up", Rounding::Up), ("Down", Rounding::Down), ("Ceiling", Rounding::Ceiling), ("Floor", Rounding::Floor)];
}

/// An operation on decimals. Operands are decimals or, where it says so,
/// integers; the result's type gives its digits and scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecOp {
    /// A decimal or an integer, exactly, in a type that always holds it.
    Widen,
    /// Both operands already have the result's scale; the checker made
    /// the result wide enough, so none of the three can overflow.
    Add, Sub, Mul,
    Neg, Abs,
    Round(Rounding),
    /// `a.div(b, …)`; `checked`: none for a zero divisor.
    Div { mode: Rounding, checked: bool },
    /// To a type that may not hold the value; `checked` gives an optional.
    Fit { checked: bool },
    /// A string's text; an optional.
    Read,
    ToFloat,
    Units,
    Sum,
}

impl Ty {
    /// Holds references that must be retained on copy and released at the
    /// end of its life.
    pub fn needs_drop(&self) -> bool {
        match self {
            Ty::Str | Ty::Array(_) | Ty::Map(..) | Ty::Handle(_) | Ty::Fn(..) => true,
            Ty::Record(r) | Ty::Sum(r) => r.drop,
            Ty::Opt(t) => t.needs_drop(),
            Ty::Errs(ts) | Ty::Tuple(ts) => ts.iter().any(|t| t.needs_drop()),
            _ => false,
        }
    }
    /// Names a type parameter anywhere inside: `T`, `[T]`, `Page[T]`.
    pub fn mentions_type_param(&self) -> bool {
        match self {
            Ty::Param(_) => true,
            Ty::Array(t) | Ty::Opt(t) | Ty::Block(t) => t.mentions_type_param(),
            Ty::Map(k, v) => k.mentions_type_param() || v.mentions_type_param(),
            Ty::Errs(ts) | Ty::Tuple(ts) => ts.iter().any(Ty::mentions_type_param),
            Ty::Fn(ps, r) => ps.iter().any(Ty::mentions_type_param) || r.mentions_type_param(),
            Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(Ty::mentions_type_param),
            _ => false,
        }
    }
    /// A function type whose arguments are specialized at each call (ADR
    /// 0007). A failing one is passed as a value instead, so a `?` in a
    /// lambda passed to it leaves the lambda, not the function called.
    pub fn is_specialized_fn(&self) -> bool {
        matches!(self, Ty::Fn(_, r) if !matches!(**r, Ty::Fail(..)))
    }

    /// Whether a function value of type `self` can be used as `to`: the
    /// same parameters and result, failing with no error `to` doesn't list.
    pub fn fn_fits(&self, to: &Ty) -> bool {
        let (Ty::Fn(ps, r), Ty::Fn(qs, want)) = (self, to) else { return false };
        if ps != qs {
            return false;
        }
        match (&**r, &**want) {
            (Ty::Fail(ok, es), Ty::Fail(wok, wes)) => ok == wok && es.iter().all(|e| wes.contains(e)),
            (ok, Ty::Fail(wok, _)) => ok == &**wok,
            (a, b) => a == b,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Ty::Int => "int".into(),
            Ty::Fixed(f) => f.name().into(),
            Ty::Float => "float".into(),
            Ty::Decimal(d) => d.name(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Unit => "nothing".into(),
            Ty::Array(t) => format!("[{}]", t.name()),
            Ty::Block(t) => format!("Block[{}]", t.name()),
            Ty::Map(k, v) => format!("{{{}: {}}}", k.name(), v.name()),
            Ty::Record(r) | Ty::Sum(r) if !r.args.is_empty() =>
                format!("{}[{}]", r.name, r.args.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ")),
            Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => r.name.clone(),
            Ty::Opt(t) => format!("{}?", t.name()),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ")),
            Ty::Errs(ts) => ts.iter().map(|t| t.name()).collect::<Vec<_>>().join(" | "),
            Ty::Fail(ok, errs) if **ok == Ty::Unit => format!("fails {}", Ty::Errs(errs.clone()).name()),
            Ty::Fail(ok, errs) => format!("{} fails {}", ok.name(), Ty::Errs(errs.clone()).name()),
            Ty::Fn(ps, r) if **r == Ty::Unit => format!("fn({})", ps.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ")),
            Ty::Fn(ps, r) if matches!(&**r, Ty::Fail(ok, _) if **ok == Ty::Unit) =>
                format!("fn({}) {}", ps.iter().map(|t| t.name()).collect::<Vec<_>>().join(", "), r.name()),
            Ty::Fn(ps, r) => format!("fn({}) -> {}", ps.iter().map(|t| t.name()).collect::<Vec<_>>().join(", "), r.name()),
            Ty::Param(p) => p.name.clone(),
            Ty::Error => "?".into(),
        }
    }
    /// Has an order, for `<` and sorting: numbers, strings, and tuples of
    /// ordered types (compared element by element).
    pub fn ordered(&self) -> bool {
        match self {
            Ty::Int | Ty::Fixed(_) | Ty::Decimal(_) | Ty::Float | Ty::Str => true,
            Ty::Tuple(ts) => ts.iter().all(|t| t.ordered()),
            Ty::Param(p) => p.bounds & bound::ORDERED != 0,
            _ => false,
        }
    }
    /// `ordered`, with records ordered when their type says so.
    pub fn ordered_in(&self, types: &[HType]) -> bool {
        match self {
            Ty::Record(r) => types.get(r.id).is_some_and(|t| t.ordered),
            Ty::Tuple(ts) => ts.iter().all(|t| t.ordered_in(types)),
            _ => self.ordered(),
        }
    }
    /// `int` or one of the exact-width integers.
    pub fn is_integer(&self) -> bool {
        matches!(self, Ty::Int | Ty::Fixed(_))
    }
    /// The key and value types of a map.
    pub fn map_parts(&self) -> Option<(&Ty, &Ty)> {
        match self {
            Ty::Map(k, v) => Some((k, v)),
            _ => None,
        }
    }
    pub fn has_error(&self) -> bool {
        match self {
            Ty::Error => true,
            Ty::Array(t) | Ty::Opt(t) | Ty::Block(t) => t.has_error(),
            Ty::Map(k, v) => k.has_error() || v.has_error(),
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
    /// A parameter written `name: borrow T` (ADR 0067 O2b): where, so the
    /// check can name it.
    pub borrow: Option<FnSite>,
    /// A parameter written `name: mut T` (ADR 0073): it is the caller's
    /// variable, read and changed in place.
    pub by_ref: bool,
    /// Where a block binding is declared (ADR 0067 O6), so the linear check
    /// can name it. None for every other binding.
    pub site: Option<FnSite>,
}

#[derive(Clone, Debug)]
pub struct HProgram {
    pub fns: Vec<HFn>,
    pub types: Vec<HType>,
    pub main: usize,
    /// C functions and constants the program uses, from `extern` blocks
    /// (ADR 0042).
    pub externs: Vec<HExtern>,
    pub handles: Vec<HHandle>,
    /// Libraries to link with `-l`, sorted and without repeats.
    pub links: Vec<String>,
    /// The C shims of the std modules the program imports (ADR 0042,
    /// section 8), pasted in after the headers.
    pub shims: Vec<&'static str>,
    /// The API of each route table passed to std.http's `serve`, or why
    /// the compiler couldn't follow it (ADR 0062 section 4).
    pub served: Vec<Result<crate::api::Api, String>>,
    /// Every std.log call, std's included, in the order checked (ADR 0063
    /// section 4): what `fastc docs --logs` lists.
    pub log_events: Vec<LogEvent>,
    /// Every `sql` block's statement, as `fastc explain sql` shows it
    /// (ADR 0083 section 1a).
    pub statements: Vec<fastc_data::Statement>,
    /// Each database's run-time facts, in fastc.toml's order (ADR 0083).
    pub databases: Vec<DatabaseFacts>,
    /// Every `predicate` declaration, by module and line (ADR 0083
    /// section 9), as `fastc symbols` lists them.
    pub predicates: Vec<HPredicate>,
    /// Every `table` record (ADR 0083 section 10), as `fastc symbols`
    /// lists them.
    pub tables: Vec<HTable>,
    /// By the name of `main` or a test, the type each of its errors is
    /// named by in the report of one leaving it, if it isn't written out.
    pub unshown_errors: std::collections::HashMap<String, Vec<Option<String>>>,
    /// The program's constants (ADR 0116), for `fastc symbols`.
    pub constants: Vec<HConst>,
    /// Generic functions as declared (ADR 0058): in `fns` each is an empty
    /// entry, its copies after the declared functions.
    pub generics: Vec<HGeneric>,
    /// How many of `fns` are declared functions; the rest are copies of
    /// generic ones and functions made by the compiler.
    pub declared: usize,
}

/// A record bound to a table: its type, database, table and key column.
#[derive(Clone, Debug, PartialEq)]
pub struct HTable {
    pub ty: usize,
    pub database: String,
    pub table: String,
    pub key: String,
}

#[derive(Clone, Debug)]
pub struct HConst {
    /// `const NAME = value` (ADR 0116), computed: its module, line, type
    /// and value, a literal. Uses hold the value; this is for tools.
    pub name: String,
    pub module: usize,
    pub line: usize,
    pub ty: Ty,
    pub value: HExprKind,
}

/// A declared predicate. It isn't a value, so nothing else in the
/// program refers to it once its splices are expanded.
#[derive(Clone, Debug, PartialEq)]
pub struct HPredicate {
    pub name: String,
    pub module: usize,
    pub line: usize,
    pub params: Vec<(String, Ty)>,
    pub database: Option<String>,
}

/// A std.log call as `fastc docs --logs` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct LogEvent {
    pub event: String,
    pub module: String,
    /// 0 debug, 1 info, 2 warn, 3 error.
    pub level: i64,
    pub at: String,
    /// The message with each hole as `{key}`.
    pub template: String,
    pub fields: Vec<LogField>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogField {
    pub key: String,
    /// The type, as diagnostics name it.
    pub ty: String,
    /// What std/log.c writes it as in JSON: `integer`, `float` (a string
    /// when not finite), `boolean` or `string`.
    pub json: &'static str,
}

/// `type Db = ptr sqlite3 drop sqlite3_close`: a value owning one C
/// resource.
#[derive(Clone, Debug)]
pub struct HHandle {
    /// As written: what printing and diagnostics show.
    pub name: String,
    /// The C identifier stem, unique across modules.
    pub c: String,
    /// The module that declares it: only its code can name the type.
    pub module: usize,
    /// What the handle holds in C: `sqlite3 *`, or an integer type.
    pub repr: String,
    /// An integer handle (a file descriptor), stored in `v.i`, which is -1
    /// when absent. Otherwise a pointer in `v.p`, NULL when absent.
    pub int: bool,
    /// The C function that closes it.
    pub drop: String,
    pub header: String,
    /// The declaration's source file and line.
    pub path: String,
    pub line: usize,
}

/// A generic function's declared signature, for tools: `index` is its
/// (empty) entry in `fns`.
#[derive(Clone, Debug)]
pub struct HGeneric {
    pub index: usize,
    pub name: String,
    pub module: usize,
    pub line: usize,
    pub generics: Vec<TyParam>,
    /// Name, type, `borrow`, `mut`.
    pub params: Vec<(String, Ty, bool, bool)>,
    pub ret: Ty,
    pub errs: Option<Vec<Ty>>,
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
    /// Where the function is named, for diagnostics found after checking
    /// (ADR 0067 O6's linear check). Kept only for a function that uses
    /// blocks, so other programs' HIR doesn't depend on source positions.
    pub site: Option<FnSite>,
}

/// Whether a call to C function `x` given `args` reaches no value of the
/// program but those: each is a number, a `bool` or a `str`. C reaches the
/// program's values only through what it is given, and is lent a string
/// for the call only (ADR 0042), so such a call can't release, replace or
/// change any other (a `str` passed is still noted as given to C). The
/// sleep shim is excluded: other tasks run while it suspends.
pub fn reaches_no_values(prog: &HProgram, x: usize, args: &[HExpr]) -> bool {
    prog.externs.get(x).is_some_and(|e| e.name != crate::suspension::SLEEP_SHIM) && args.iter().all(|a| matches!(a.ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Fixed(_) | Ty::Str | Ty::Unit))
}

/// The locals a call to `g` passes to its `mut` parameters (ADR 0073),
/// by argument position: the callee reads and changes them in place, so
/// the call is a write to each, and none is moved there.
pub fn mut_args<'a>(prog: &'a HProgram, g: usize, args: &'a [HExpr]) -> impl Iterator<Item = (usize, LocalId)> + 'a {
    let f = prog.fns.get(g);
    args.iter().enumerate().filter_map(move |(i, a)| {
        let f = f?;
        let p = *f.params.get(i)?;
        match (&a.kind, f.locals[p].by_ref) {
            (HExprKind::Local(id), true) => Some((i, *id)),
            _ => None,
        }
    })
}

/// Whether evaluating `e` may change a variable that was there before
/// it: a call with a `mut` argument, a method changing its place in
/// place (`xs.pop()`, `xs.push(v)`, `m.remove(k)`, …), C writing into a
/// lent `mut [byte]` buffer, or an
/// assignment, inside a block `e` holds, to a variable `e` didn't
/// declare.
pub fn changes_state(prog: &HProgram, e: &HExpr) -> bool {
    use crate::visit::by_ref::{walk_expr, Node};
    // The variables `e` declares: changing one of those is local to it.
    let mut own: std::collections::HashSet<LocalId> = std::collections::HashSet::new();
    walk_expr(e, &mut |n| match n {
        Node::Stmt(HStmt { kind: HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. }, .. })
        | Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(local), .. } | HStmtKind::ForArray { var: Some(local), .. }, .. }) => {
            own.insert(*local);
        }
        Node::Expr(HExpr { kind: HExprKind::Lambda(l) | HExprKind::MakeFn(l, _), .. }) => own.extend(l.params.iter().copied()),
        Node::Expr(HExpr { kind: HExprKind::Inline { binds, .. }, .. }) => own.extend(binds.iter().map(|(l, _)| *l)),
        _ => {}
    });
    let mut found = false;
    walk_expr(e, &mut |n| {
        found |= match n {
            Node::Expr(HExpr { kind: HExprKind::Call(g, args), .. }) => mut_args(prog, *g, args).next().is_some(),
            // C writing into a `mut [byte]` buffer it was lent.
            Node::Expr(HExpr { kind: HExprKind::ExternCall(x, args), .. }) => prog.externs.get(*x).is_some_and(|f| {
                f.params.iter().zip(args).any(|(p, a)| p.kind == CKind::BytesMut && !matches!(a.kind, HExprKind::Local(l) if own.contains(&l)))
            }),
            Node::Expr(HExpr {
                kind: HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _)
                    | HExprKind::Sort(p, _) | HExprKind::Remove(p, _) | HExprKind::WriteBytes { place: p, .. },
                ..
            }) => !own.contains(&p.local),
            Node::Stmt(HStmt {
                kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }
                    | HStmtKind::PlaceSet { place: Place { local, .. }, .. }
                    | HStmtKind::PlaceCompound { place: Place { local, .. }, .. },
                ..
            }) => !own.contains(local),
            _ => false,
        };
    });
    found
}

impl HFn {
    /// Takes a function, so only its specialized copies are compiled. A
    /// copy's own parameters may still be function values it captured
    /// (ADR 0008), which are passed like any other value.
    pub fn is_generic(&self) -> bool {
        self.instance == 0 && self.params.iter().any(|&p| self.locals[p].ty.is_specialized_fn())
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
    /// `region name { … }` (ADR 0067 O5): what the body allocates comes
    /// from the region, freed when the body is left by any path.
    Region { name: String, site: FnSite, body: HBlock },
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
    /// `m[k]`: panics if `k` is absent, except as the last step of
    /// `m[k] = v`, which inserts.
    Key(HExpr),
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

/// Where `print` (stdout, buffered by destination, ADR 0081) or `eprint` (stderr) writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Stdout,
    Stderr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    /// One line: the arguments shown, separated by spaces.
    Print(Out),
    ArrCount,
    SumInt,
    SumFloat,
    /// An operation on decimals (ADR 0086, `decimal.rs`).
    Decimal(DecOp),
    IntToFloat,
    FloatToInt,
    IntAbs,
    FloatAbs,
    Sqrt,
    Trunc,
    Ceil,
    Floor,
    Round,
    /// `x.to(T)` between integer types: panics if the value doesn't fit.
    IntTo,
    /// `x.wrap(T)` between integer types: keeps the low bits.
    IntWrap,
    /// `a.wrapping_add(b)` and the others on an integer type (ADR 0115).
    Wrapping(Wrap),
    /// `panic(message)`: stops the program.
    Panic,
    /// `xs.enumerate()`: `[(int, T)]`.
    Enumerate,
    /// `xs.take(n)`: the first n elements, or all of them if fewer.
    Take,
    /// `xs.flatten()` on `[[T]]` (ADR 0108): the inner arrays' elements
    /// in order, as one `[T]`.
    Flatten,
    /// `a.min(b)` and `a.max(b)` on integers and floats (ADR 0092): `a`
    /// when the two are equal; floats compare as `<` does.
    Min,
    Max,
    /// `xs.contains(x)` and `x in xs` on an array (ADR 0090): the array,
    /// then the value; true when an element `==` it.
    ArrContains,
    /// `.copy()` (ADR 0067 O5): a deep copy sharing no storage.
    Copy,
    /// std.memory's `alloc(T, n)`: the block's type gives `T` (ADR 0067 O6).
    BlockAlloc,
    BlockFree,
    BlockToArray,
    BlockCount,
    /// std.json's decoder scratch stack (ADR 0080, L3): `scratch_mark()`,
    /// `scratch_push(x)` (moves x in) and `scratch_take(T, mark)`: `[T]`.
    ScratchMark,
    ScratchPush,
    ScratchTake,
    /// std.http's request tasks (ADR 0107 C2, `task_builtins.rs`): `task_call(f(x), …)`
    /// takes the call, `task_resume(T, id)` and `task_cancel(id)` the id.
    TaskCall, TaskLast, TaskResume, TaskCancel, TaskDue, TaskExpired, TaskWait, TaskCount,
    /// `data.read_le(T, at)` on `[byte]` or `Block[byte]` (ADR 0069): a
    /// value of the expression's type from the bytes at `at`.
    ReadBytes(ByteOrder),
    /// A std.par call (ADR 0117, `par.rs`): its inputs, then each work
    /// function, a lambda (`MakeFn`) until `par_lift` makes it a call of
    /// the function lifted from it, `Call(f, captures)` without the
    /// arguments the pool supplies; then `chunk:` and `threads:`, `int?`s.
    Par(ParOp),
    /// `xs.repeat(n)`: xs's elements n times over, as for a buffer
    /// `[0].repeat(n)` that C fills (ADR 0042).
    ArrayRepeat,
    /// `xs[a..b]` (ADR 0049): the array, then both bounds.
    ArraySlice,
    /// `xs[a..]`: the array and the start.
    ArraySliceFrom,
    /// A map method (ADR 0013): the map, then the method's arguments.
    Map(MapOp),
    /// A string method or a slice (ADR 0010): the receiver, then the
    /// method's arguments.
    Text(TextOp),
}

/// The map methods that don't change the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapOp {
    Get,
    Contains,
    Count,
    Keys,
    Values,
    Pairs,
}

/// Which std.par function a `Builtin::Par` is (ADR 0117). Its arguments:
/// `Map` and `MapIndexed` `[xs, f, chunk, threads]`, `Tabulate` `[n, f,
/// chunk, threads]`, `Sum` `[xs, none, threads]`, `Reduce` `[xs, identity,
/// combine, chunk, threads]`, `MapReduce` `[xs, identity, f, combine,
/// chunk, threads]`; `chunk` and `threads` are `int?`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParOp {
    Map,
    MapIndexed,
    Tabulate,
    Sum,
    Reduce,
    MapReduce,
}

impl ParOp {
    /// The function's name, `par.map`.
    pub fn name(self) -> &'static str {
        match self {
            ParOp::Map => "par.map",
            ParOp::MapIndexed => "par.map_indexed",
            ParOp::Tabulate => "par.tabulate",
            ParOp::Sum => "par.sum",
            ParOp::Reduce => "par.reduce",
            ParOp::MapReduce => "par.map_reduce",
        }
    }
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

/// Where a function value was made: its span and module, for diagnostics
/// after checking.
#[derive(Clone, Copy, Debug)]
pub struct FnSite {
    pub span: Span,
    pub module: usize,
}

/// `x => body`, or a named function passed as one.
#[derive(Clone, Debug)]
pub struct HLambda {
    pub params: Vec<LocalId>,
    pub body: HExpr,
    /// Where the body is written, where a panic in it is reported.
    pub at: At,
}

/// Where a lambda's body is written: `line` in the file of function
/// `home`, where it was written. Line 0 for a lambda the checker made,
/// which reports the enclosing statement's line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct At {
    pub line: usize,
    pub home: usize,
}

impl At {
    pub const NONE: At = At { line: 0, home: 0 };
}

#[derive(Clone, Debug)]
pub struct HExpr {
    pub kind: HExprKind,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub enum HExprKind {
    Int(i64),
    /// A decimal's units: its value times 10^scale.
    Decimal(i128),
    Float(f64),
    Bool(bool),
    /// Text, shared: a constant's uses and a generic function's copies
    /// hold one copy of it (ADR 0116).
    Str(std::sync::Arc<str>),
    /// An OpenAPI document `openapi(…)` asks for, numbered in the order
    /// checked: replaced by its text once every route table is known.
    ApiDoc(usize),
    Interp(Vec<HPiece>),
    /// An enabled std.log call (ADR 0063): its message and fields, each
    /// formatted into the worker's buffer, allocating nothing.
    LogWrite(Box<LogWrite>),
    Local(LocalId),
    Array(Vec<HExpr>),
    /// `{k: v, …}`: entries in source order.
    Map(Vec<(HExpr, HExpr)>),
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
    /// A call to `HProgram::externs[i]`. The optimizer treats it as unknown:
    /// it may allocate, fail, block and produce output.
    ExternCall(usize, Vec<HExpr>),
    /// A function argument: only in a call to a function that takes one.
    Lambda(Box<HLambda>),
    /// Calling a parameter of function type.
    CallParam(LocalId, Vec<HExpr>),
    /// A lambda becoming a function value (ADR 0008), of type `Ty::Fn`.
    MakeFn(Box<HLambda>, FnSite),
    /// Calling a function value.
    CallFn(Box<HExpr>, Vec<HExpr>),
    /// A lambda's body in place of a call: each local is bound to its
    /// argument, which it borrows, and then the body gives the value.
    /// `at`: where `body` is written, when it is a lambda's body inlined
    /// (reported for a panic in it); `At::NONE` for the enclosing statement's.
    Inline { binds: Vec<(LocalId, HExpr)>, body: Box<HExpr>, at: At },
    /// A loop over `arr` running `lambda` on each element; `init` is
    /// `reduce`'s starting value.
    Each { op: Each, arr: Box<HExpr>, init: Option<Box<HExpr>>, lambda: Box<HLambda> },
    Builtin(Builtin, Vec<HExpr>),
    Push(Place, Box<HExpr>),
    /// `xs.append(ys)` (ADR 0049): every element of an array of the
    /// place's own type.
    Append(Place, Box<HExpr>),
    Pop(Place),
    /// `xs.truncate(n)`: keeps the first `n` elements (all, when there are
    /// fewer); a negative `n` panics.
    Truncate(Place, Box<HExpr>),
    /// `xs.sort()` or `xs.sort(a..b)` (ADR 0110): the place's elements,
    /// or those at `a` up to `b`, sorted in place by `<`. The range is
    /// checked once, before anything moves.
    Sort(Place, Option<Box<[HExpr; 2]>>),
    /// `m.remove(k)`: the removed value, a `V?`.
    Remove(Place, Box<HExpr>),
    /// `data.write_le(at, v)`, or `data.push_le(v)` without `at` (ADR
    /// 0069): the bytes of `value` written into the place's `[byte]` or
    /// `Block[byte]`, in place or appended.
    WriteBytes { place: Place, order: ByteOrder, at: Option<Box<HExpr>>, value: Box<HExpr> },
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
    /// Statements whose failures end them, then the value (none: unit),
    /// of type `T fails E`, which `?` and `catch` take like a call's: a
    /// `?` or `fail` inside leaves the block, not the function, after
    /// releasing what the block made. What `transaction` blocks are made
    /// of (ADR 0083 section 8).
    Fallible { body: HBlock, value: Option<Box<HExpr>> },
    Field(Box<HExpr>, usize),
    Index { arr: Box<HExpr>, index: Box<HExpr>, from_end: bool },
    /// `m[k]` as a value: panics if `k` is absent.
    Key { map: Box<HExpr>, key: Box<HExpr> },
    IfElse(Box<HExpr>, Box<HExpr>, Box<HExpr>),
}

#[derive(Clone, Debug)]
pub enum HHandler {
    Value(HExpr),
    /// `return`, `break`, `continue` or `panic(…)`: doesn't give a value.
    Jump(Box<HStmt>),
    /// `catch e { … }` (ADR 0082): statements, then the value, evaluated
    /// in the block's scope, as a valued `match` arm's; no value when the
    /// block leaves or the expression gives nothing.
    Block(HBlock, Option<Box<HExpr>>),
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
    /// Statements; the arm gives no value (a statement `match`, or an arm
    /// that leaves with `return`, `fail`, `break` or `continue`).
    Block(HBlock),
    /// Statements, then the arm's value, evaluated in the block's scope:
    /// a block arm of a `match` used as a value (ADR 0075).
    Valued(HBlock, Box<HExpr>),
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

/// One std.log event, its strings fixed when compiled.
#[derive(Clone, Debug)]
pub struct LogWrite {
    /// 0 debug to 3 error.
    pub level: i64,
    pub event: String,
    pub module: String,
    /// The call site, `billing.fc:31`.
    pub at: String,
    pub message: Vec<HPiece>,
    /// Each field's key and value, in the order written.
    pub fields: Vec<(String, HExpr)>,
}

#[derive(Clone, Debug)]
pub enum HPiece {
    Lit(String),
    Hole(HExpr, Option<FmtSpec>),
}
