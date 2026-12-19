//! NB0 prototype (ADR 0096): a typed, flat, fact-carrying low-level IR.
//!
//! Research only: the shipped compiler never calls this crate. It covers
//! one slice of the language, functions whose values all have NIR types
//! (section "Subset" below), and does three things with it:
//!
//! 1. [`lower`] turns a checked HIR function into an [`NFn`]: numbered
//!    registers with one type each, basic blocks ending in one terminator,
//!    and every operation that can panic marked [`Check::Checked`] or
//!    [`Check::Proven`] with the rule that proves it can't.
//! 2. [`verify`] checks the IR on its own: types, block structure, call
//!    signatures, and each proven fact's rule against the IR it is
//!    attached to. A fact the verifier can't re-prove is an error, so a
//!    later stage may rely on the facts without recomputing them.
//! 3. [`to_c`] lowers it back to C that calls the same runtime checks as
//!    the C backend, so a program with some functions lowered this way
//!    and the rest by `fastc_emit_c` can be compared against the C
//!    backend alone (`tests/differential.rs`).
//!
//! # Subset
//!
//! Parameters, locals and results of type `int` or `bool` (and a `unit`
//! result); `let`, assignment, compound assignment, `if`, `while`,
//! `for i in a..b` and `a..=b`, `break`, `continue`, `return`; integer
//! literals, `+ - * // %`, unary `-`, `& | ^ << >>`, `~`, comparisons,
//! `and`, `or`, `not`; calls to functions with the same kind of
//! signature that can't fail; `print` of one `int`. Slice 2 adds `[int]`
//! parameters (read only, never `mut`): `xs.count()`, `xs[i]` and
//! `for x in xs`, passing them on in calls, and the [`Rule::InBounds`]
//! proof that drops an index's bounds check. Slice 3 adds `[int]` values
//! the function owns: locals, literals, `xs.push(v)`, `xs[i] = v` and
//! `xs[i] += v`, copies, array results and calls returning them, with
//! explicit [`Op::Release`]s that [`verify`] checks (no leak, no second
//! release, no use after release) and the same proof for stores. Slice 4
//! adds `float` (`+ - * /`, unary `-`, comparisons, `to_float`,
//! `to_int`, `abs`, `sqrt`, `print`) and arrays of `float` and `bool`
//! beside `[int]`. Slice 5 adds `str`: literals, parameters, results,
//! locals, comparisons, interpolation (with format specs), `print`, a set
//! of string methods ([`text_sig`]) and `[str]` arrays, with strings owned
//! and released like arrays. Slice 6 adds records whose fields all have
//! NIR types ([`nir_ty`]): building one ([`Op::RecNew`]), reading
//! ([`Op::Field`]) and setting ([`Op::SetField`]) fields, `xs[i].f = v`,
//! record parameters, results and locals, and arrays of records. Slice 7
//! adds functions that can fail with one record error type: `fail`
//! ([`Term::Fail`]), calls to them, `?`, and `catch` with a value, a
//! jump or a block, on those calls and on `s.to_int()` ([`Term::Split`],
//! [`Op::TakeOk`], [`Op::TakeErr`]). Slice 8 adds `map`, `filter`,
//! `reduce`, `any` and `all` with a lambda, as checked loops, and `print`
//! of several values. The builtins slice adds rounding, `abs`, `min`,
//! `max`, `sum`, `contains`, `repeat`, `take` and array slices
//! ([`Op::FRound`] to [`Op::ArrSlice`]). The maps slice adds maps from
//! `int` or `str` keys to `int`, `float`, `bool` or `str` values
//! ([`NTy::Map`]): `{}` and literals, `m[k] = v`, `m[k] op= v`, `m[k]`,
//! `m.get(k)`, `m.remove(k)`, `k in m`, `m.count()`, `m.keys()` and
//! `m.values()` ([`Op::MapEmpty`] to [`Op::MapRemove`]). The tuples slice
//! adds tuple locals (a register per field), tuple results
//! ([`NTy::Tup`], [`Op::TupNew`]) and calls giving them, taken apart at
//! once ([`Op::TupGet`]). The arrays of tuples slice adds tuple values
//! (loop variables, elements, lambda results) read with [`Op::Field`],
//! arrays of them ([`NTy::ArrTup`]), `m.pairs()` ([`Op::MapPairs`]) and
//! `sort_by` ([`Op::ArrSortBy`]). Anything else is refused with a reason, and that
//! function stays on the C backend.
//!
//! # Ownership
//!
//! Arrays, strings, records and maps are *references* ([`NTy::is_ref`]). A reference
//! parameter is borrowed: the caller keeps it alive, and the function
//! never changes, releases or assigns it. Every other reference register
//! owns one reference while it is *live*: from the instruction that
//! defines it ([`Op::ArrNew`], [`Op::ArrShare`], [`Op::Move`], a literal,
//! an interpolation, a string method, an element read from a `[str]`, or
//! a call returning a reference, a new record, a string, array or record
//! read from a field or an array) to the one that ends it
//! ([`Op::Release`], [`Op::Move`] from it, pushing or storing it into an
//! array or a record, or returning it). Changing an owned array
//! ([`Op::ArrPush`], [`Op::ArrSet`]) copies it first if it is shared, as
//! the C backend does.

pub mod lend;
mod maps;
mod pieces;
mod tuples;
mod uses;
pub mod lower;
pub mod to_c;
pub mod verify;

pub use lower::{lower, Unsupported};
pub use to_c::to_c;
pub use verify::{verify, VerifyError};

use std::fmt;

/// A register: a typed, mutable value slot. Not SSA: a register may be
/// assigned more than once (a `mut` local is one register).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Reg(pub u32);

/// A basic block's index in [`NFn::blocks`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Block(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NTy {
    I64,
    Bool,
    /// A C `double`, rounded as the C backend's (`-ffp-contract=off`).
    F64,
    /// An `[int]`: borrowed when the register is a parameter (never
    /// assigned or changed), owned otherwise (see "Ownership" above).
    ArrI64,
    /// A `[float]`, the same way.
    ArrF64,
    /// A `[bool]`, the same way.
    ArrBool,
    /// A `str`: borrowed as a parameter, owned otherwise, like an array.
    Str,
    /// A `[str]`; an element read from it is a new owned reference.
    ArrStr,
    /// A record, by its index in `HProgram::types`: a C struct passed by
    /// value, owned and released like a string (releasing one releases
    /// its string and array fields; for a record without any, it does
    /// nothing). Every field is a type NIR has ([`rec_fields`]).
    Rec(u32),
    /// An array of that record; an element read from it is a new owned
    /// record.
    ArrRec(u32),
    /// The result of calling `HProgram::fns[index]`, a function that can
    /// fail: an owned ok value or error, taken out by [`Op::TakeOk`] or
    /// [`Op::TakeErr`] after a [`Term::Split`] on it.
    Res(u32),
    /// A scalar or nothing: what `s.to_int()`, `m.get(k)` and
    /// `m.remove(k)` give. [`Op::TakeOk`] takes the value after a
    /// [`Term::Split`]. Never a string ([`verify`] refuses one), so it
    /// owns nothing.
    Opt(Scalar),
    /// A map from keys of the first type (`int` or `str`) to values of
    /// the second, owned and released like an array, a parameter
    /// borrowed. Keys are borrowed by the operations that take them (the
    /// map retains its own copy when it inserts one), and values moved
    /// in, as the C backend passes them to the runtime.
    Map(Scalar, Scalar),
    /// A tuple type, by its index in a table of the tuple types met so
    /// far ([`tup_id`], [`tup_fields`]): a C struct of the C backend's,
    /// named as it names it (`fastc_emit_c::names`), owned and released
    /// like a record (its release releases its string, array and record
    /// fields), read with [`Op::Field`]. A tuple local set by `let` or
    /// `=` is held as one register per field instead; a value of this
    /// type is a tuple crossing a call ([`Op::TupNew`], taken apart by
    /// [`Op::TupGet`]), a loop variable or lambda parameter, or an
    /// element.
    Tup(u32),
    /// An array of that tuple.
    ArrTup(u32),
    /// An `[int]` local stored in fewer bytes, as the C backend stores it
    /// when the checker's `narrow_local_arrays` finds every value pushed
    /// in range and every use an indexed read or a push. Its elements
    /// read as ints. [`verify`] re-proves each push's range and refuses
    /// any use that would read it as 64-bit (a call, a return, `sum`, a
    /// loop over it, a store).
    ArrNarrow(Narrow),
}

/// A map's key or value type, or an optional's: `int`, `float`, `bool`
/// or `str`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    I64,
    F64,
    Bool,
    Str,
}

impl Scalar {
    pub fn ty(self) -> NTy {
        match self {
            Scalar::I64 => NTy::I64,
            Scalar::F64 => NTy::F64,
            Scalar::Bool => NTy::Bool,
            Scalar::Str => NTy::Str,
        }
    }

    pub fn of(t: NTy) -> Option<Scalar> {
        Some(match t {
            NTy::I64 => Scalar::I64,
            NTy::F64 => Scalar::F64,
            NTy::Bool => Scalar::Bool,
            NTy::Str => Scalar::Str,
            _ => return None,
        })
    }
}

/// The storage of an [`NTy::ArrNarrow`]: the checker's `IntStorage`
/// without `I64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Narrow {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
}

impl Narrow {
    /// The storage for the checker's choice; None for 64 bits.
    pub fn of(s: fastc_check::analysis::IntStorage) -> Option<Narrow> {
        use fastc_check::analysis::IntStorage as S;
        Some(match s {
            S::U8 => Narrow::U8,
            S::I8 => Narrow::I8,
            S::U16 => Narrow::U16,
            S::I16 => Narrow::I16,
            S::U32 => Narrow::U32,
            S::I32 => Narrow::I32,
            S::I64 => return None,
        })
    }

    /// The C element type and the runtime's descriptor, as the C backend
    /// writes them.
    pub fn c(self) -> (&'static str, &'static str) {
        match self {
            Narrow::U8 => ("uint8_t", "&fc_t_byte"),
            Narrow::I8 => ("int8_t", "&fc_t_i8"),
            Narrow::U16 => ("uint16_t", "&fc_t_u16"),
            Narrow::I16 => ("int16_t", "&fc_t_i16"),
            Narrow::U32 => ("uint32_t", "&fc_t_u32"),
            Narrow::I32 => ("int32_t", "&fc_t_i32"),
        }
    }

    /// The smallest and largest value it holds.
    pub fn range(self) -> (i64, i64) {
        match self {
            Narrow::U8 => (0, u8::MAX.into()),
            Narrow::I8 => (i8::MIN.into(), i8::MAX.into()),
            Narrow::U16 => (0, u16::MAX.into()),
            Narrow::I16 => (i16::MIN.into(), i16::MAX.into()),
            Narrow::U32 => (0, u32::MAX.into()),
            Narrow::I32 => (i32::MIN.into(), i32::MAX.into()),
        }
    }
}

impl NTy {
    /// An array's element type; None for a scalar.
    pub fn elem(self) -> Option<NTy> {
        match self {
            NTy::ArrI64 => Some(NTy::I64),
            NTy::ArrF64 => Some(NTy::F64),
            NTy::ArrBool => Some(NTy::Bool),
            NTy::ArrStr => Some(NTy::Str),
            NTy::ArrRec(id) => Some(NTy::Rec(id)),
            NTy::ArrTup(id) => Some(NTy::Tup(id)),
            NTy::ArrNarrow(_) => Some(NTy::I64),
            _ => None,
        }
    }

    pub fn is_arr(self) -> bool {
        self.elem().is_some()
    }

    /// An owned value: an array, a string, a record or a call's result.
    pub fn is_ref(self) -> bool {
        self.is_arr() || matches!(self, NTy::Str | NTy::Rec(_) | NTy::Res(_) | NTy::Map(..) | NTy::Tup(_))
    }

    /// The array of a scalar type.
    pub fn array_of(self) -> Option<NTy> {
        match self {
            NTy::I64 => Some(NTy::ArrI64),
            NTy::F64 => Some(NTy::ArrF64),
            NTy::Bool => Some(NTy::ArrBool),
            NTy::Str => Some(NTy::ArrStr),
            NTy::Rec(id) => Some(NTy::ArrRec(id)),
            NTy::Tup(id) => Some(NTy::ArrTup(id)),
            _ => None,
        }
    }
}

/// The NIR type of a HIR type: a scalar, `str`, a record whose fields
/// all have NIR types, or an array of one of those; None otherwise. A
/// record that contains itself, through arrays, is refused.
pub fn nir_ty(prog: &fastc_check::hir::HProgram, t: &fastc_check::hir::Ty) -> Option<NTy> {
    fn go(prog: &fastc_check::hir::HProgram, t: &fastc_check::hir::Ty, seen: &mut Vec<usize>) -> Option<NTy> {
        use fastc_check::hir::Ty;
        match t {
            Ty::Int => Some(NTy::I64),
            Ty::Float => Some(NTy::F64),
            Ty::Bool => Some(NTy::Bool),
            Ty::Str => Some(NTy::Str),
            Ty::Tuple(ts) => {
                let ok = ts.iter().all(|t| go(prog, t, seen).is_some_and(|t| !matches!(t, NTy::Map(..))));
                ok.then(|| NTy::Tup(tup_id(t)))
            }
            Ty::Map(k, v) => {
                let key = Scalar::of(go(prog, k, seen)?).filter(|k| matches!(k, Scalar::I64 | Scalar::Str))?;
                Some(NTy::Map(key, Scalar::of(go(prog, v, seen)?)?))
            }
            Ty::Array(e) => match go(prog, e, seen)? {
                e if e.is_arr() => None,
                e => e.array_of(),
            },
            Ty::Record(r) if r.args.is_empty() => {
                let def = prog.types.get(r.id)?;
                if def.sum || def.template || def.opaque || def.show.is_some() || seen.contains(&r.id) {
                    return None;
                }
                seen.push(r.id);
                // No map fields: a record's copy and release would have to
                // count them, which NIR doesn't model.
                let ok = def.fields().iter().all(|(_, f)| go(prog, f, seen).is_some_and(|t| !matches!(t, NTy::Map(..))));
                seen.pop();
                ok.then_some(NTy::Rec(r.id as u32))
            }
            _ => None,
        }
    }
    go(prog, t, &mut vec![])
}

/// What a call to `prog.fns[index]` gives when it succeeds: `Some(None)`
/// for unit, its NIR type, and for a tuple of NIR types (none of them a
/// map) [`NTy::Tup`]; None if NIR lacks it.
pub fn result_ty(prog: &fastc_check::hir::HProgram, index: usize) -> Option<Option<NTy>> {
    match &prog.fns[index].ret {
        fastc_check::hir::Ty::Unit => Some(None),
        t => nir_ty(prog, t).map(Some),
    }
}

/// The tuple types met so far, for [`NTy::Tup`]: a type means the same
/// in every program (its record references are read against the
/// program at hand), so one table serves them all.
static TUPLES: std::sync::Mutex<Vec<fastc_check::hir::Ty>> = std::sync::Mutex::new(Vec::new());

/// The index of a tuple type in the table, added if new.
pub fn tup_id(t: &fastc_check::hir::Ty) -> u32 {
    let mut ts = TUPLES.lock().unwrap_or_else(|e| e.into_inner());
    match ts.iter().position(|x| x == t) {
        Some(i) => i as u32,
        None => {
            ts.push(t.clone());
            ts.len() as u32 - 1
        }
    }
}

/// The tuple type at `id` in the table.
pub fn tup_ty(id: u32) -> Option<fastc_check::hir::Ty> {
    TUPLES.lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned()
}

/// A tuple type's field types; None if `id` isn't one, or a field is a
/// type NIR lacks (or a map).
pub fn tup_fields(prog: &fastc_check::hir::HProgram, id: u32) -> Option<Vec<NTy>> {
    let fastc_check::hir::Ty::Tuple(ts) = tup_ty(id)? else { return None };
    ts.iter().map(|t| nir_ty(prog, t).filter(|t| !matches!(t, NTy::Map(..)))).collect()
}

/// A record's field types, in declaration order; None if `id` isn't a
/// record NIR has.
pub fn rec_fields(prog: &fastc_check::hir::HProgram, id: u32) -> Option<Vec<NTy>> {
    let def = prog.types.get(id as usize)?;
    let me = fastc_check::hir::Ty::Record(fastc_check::hir::TyRef { id: id as usize, name: def.name.clone(), c: def.c.clone(), drop: def.drop, args: vec![] });
    if nir_ty(prog, &me) != Some(NTy::Rec(id)) {
        return None;
    }
    def.fields().iter().map(|(_, t)| nir_ty(prog, t)).collect()
}

/// A format spec in an interpolation hole: `{x:>8.2}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub align: Option<char>,
    pub width: Option<u32>,
    pub prec: Option<u32>,
}

/// One piece of an interpolation.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Lit(String),
    /// An int, float, bool or str register, with its spec.
    Val(Reg, Option<Spec>),
    /// A call to `HProgram::fns[index]`, a function returning a string
    /// that can't fail, written through the C backend's `__into` version
    /// of it straight into the buffer, as the C backend writes it (no
    /// string is made). The call runs when the pieces are formatted.
    Call(usize, Vec<Reg>),
}

pub use fastc_check::hir::TextOp;

/// The string methods NIR calls, with their argument and result types:
/// each is the runtime function the C backend calls (`TextOp::c`), with
/// the source location when it can panic.
pub fn text_sig(op: TextOp) -> Option<(&'static [NTy], NTy)> {
    use NTy::*;
    Some(match op {
        TextOp::Count | TextOp::ByteCount => (&[Str], I64),
        TextOp::Contains | TextOp::StartsWith | TextOp::EndsWith => (&[Str, Str], Bool),
        TextOp::Lower | TextOp::Upper | TextOp::Trim | TextOp::TrimStart | TextOp::TrimEnd => (&[Str], Str),
        TextOp::Repeat => (&[Str, I64], Str),
        TextOp::Replace => (&[Str, Str, Str], Str),
        TextOp::Slice => (&[Str, I64, I64], Str),
        TextOp::SliceFrom => (&[Str, I64], Str),
        TextOp::Split => (&[Str, Str], ArrStr),
        TextOp::Lines | TextOp::Words | TextOp::Chars => (&[Str], ArrStr),
        TextOp::Join => (&[ArrStr, Str], Str),
        _ => return None,
    })
}

/// Float arithmetic: never panics; infinities and NaN are values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    /// Checked: panics on overflow.
    Add,
    Sub,
    Mul,
    /// Euclidean `//`; checked for zero and `MIN // -1`.
    Div,
    /// Euclidean `%`; checked for zero.
    Mod,
    /// Never panic.
    And,
    Or,
    Xor,
    /// Checked: the amount must be in 0..64.
    Shl,
    Shr,
}

impl BinOp {
    /// Whether the operation can panic, and so carries a [`Check`].
    pub fn can_panic(self) -> bool {
        !matches!(self, BinOp::And | BinOp::Or | BinOp::Xor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// The float rounding functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    Trunc,
    Ceil,
    Floor,
    Round,
}

impl Rounding {
    /// The C function.
    pub fn c(self) -> &'static str {
        match self {
            Rounding::Trunc => "trunc",
            Rounding::Ceil => "ceil",
            Rounding::Floor => "floor",
            Rounding::Round => "round",
        }
    }
}

/// Whether an operation that can panic still needs its runtime check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The check runs, and panics with the C backend's message.
    Checked,
    /// The check can't fail, by the rule given. [`verify`] re-proves it.
    Proven(Rule),
}

/// A proof rule. Each says what shape of IR it holds for; [`verify`]
/// checks that shape, and nothing else is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// `r = r + 1` where `r < e` held when control last left `guard` for
    /// `body`, `body`'s only predecessor is `guard`, `body` dominates the
    /// step, `r` has no other definition but one before the loop, and
    /// `e` has exactly one definition. Then `r < e <= i64::MAX`, so the
    /// add can't overflow. What the C backend's `i++` in a range loop
    /// relies on.
    RangeStep { bound: Reg, guard: Block, body: Block },
    /// `arr[i]` where `i < bound` held when control last left `guard` for
    /// `body`, `body`'s only predecessor is `guard`, and no path reaches
    /// the read from the function's entry or from a definition of `i` or
    /// `bound` without entering `body` again. `bound` is `arr`'s count
    /// (through single-definition copies) at one [`Op::ArrLen`], and no
    /// path reaches the read from a definition of `arr` without passing
    /// that `ArrLen` (a parameter has no definitions); every definition of
    /// `i` makes it a constant `>= 0` or is a proven [`Rule::RangeStep`]
    /// `i = i + 1`. No operation shrinks an array (`ArrPush` only grows
    /// it), so `0 <= i < count`. The same rule proves a store
    /// ([`Op::ArrSet`]). What the C backend's hoisted range loop and
    /// `for x in xs` rely on.
    InBounds { bound: Reg, guard: Block, body: Block },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Const(i64),
    Bool(bool),
    /// A float literal, written in C exactly as the C backend writes it.
    Float(f64),
    FBin(FOp, Reg, Reg),
    FNeg(Reg),
    /// `(double)n`.
    IntToFloat(Reg),
    /// `x.to_int()`: panics on NaN and on values outside `int`.
    FloatToInt(Reg),
    FAbs(Reg),
    FSqrt(Reg),
    /// `x.trunc()`, `ceil`, `floor` or `round`: C's function of that name.
    FRound(Rounding, Reg),
    /// `n.abs()`: panics on `i64::MIN`, with the C backend's message.
    IAbs(Reg),
    /// `a.min(b)` (false) or `a.max(b)` (true) on two ints or two floats:
    /// `a` when they are equal; floats compare as `<` does, so NaN panics.
    MinMax(bool, Reg, Reg),
    /// `xs.sum()` of an `[int]` (each add checked) or a `[float]` (the
    /// runtime's compensated sum, as the C backend's).
    ArrSum(Reg),
    /// `xs.contains(x)` and `x in xs`: true when an element `==` x. Ints,
    /// floats, bools and strings only.
    ArrHas(Reg, Reg),
    /// `xs.repeat(n)`: a new owned array of the same type.
    ArrRepeat(Reg, Reg),
    /// `xs.take(n)`: the first n elements, or all; a new owned array.
    ArrTake(Reg, Reg),
    /// `xs[a..b]`, or `xs[a..]` without the end: an owned array that may
    /// share xs's elements (ADR 0049); a later store copies it first.
    ArrSlice(Reg, Reg, Option<Reg>),
    /// A string literal: an owned reference to a string that is never
    /// freed (releasing it does nothing).
    Str(String),
    /// An interpolation: a new owned string.
    Interp(Vec<Piece>),
    /// A string method ([`text_sig`]); a string or array result is owned.
    Text(TextOp, Vec<Reg>),
    /// No piece yet: the register a loop over a string's pieces
    /// ([`Op::StrNext`]) starts from, C's `NULL`. Never read but by
    /// `StrNext` and `Release` ([`crate::pieces`]).
    StrNone,
    /// `for w in s.words()` and the other piece methods, as the C backend
    /// walks them (`fc_str_next_words` and so on): from position `at` in
    /// the string arguments, the next piece into `piece` (the old one
    /// released), `at` moved past it; false, with `piece` none, at the
    /// end. It changes `at` and `piece` in place.
    StrNext(TextOp, Vec<Reg>, Reg, Reg),
    /// The piece the last [`Op::StrNext`] gave, which returned true: a new
    /// reference, or lent while the piece is unchanged.
    StrPiece(Reg),
    Copy(Reg),
    Bin(BinOp, Reg, Reg, Check),
    /// `-x`; checked for `i64::MIN`.
    Neg(Reg, Check),
    BitNot(Reg),
    Not(Reg),
    Cmp(CmpOp, Reg, Reg),
    /// A call to `HProgram::fns[index]`.
    Call(usize, Vec<Reg>),
    /// `print(n)` to stdout (1) or stderr (2).
    PrintInt(u8, Reg),
    /// `print(x)` of one float, bool or str, formatted as the C backend
    /// does.
    Print(u8, Reg),
    /// `print(…)` of these pieces as one line, formatted in a buffer on
    /// the stack as the C backend formats it (no string is made).
    PrintLine(u8, Vec<Piece>),
    /// An array's count.
    ArrLen(Reg),
    /// `arr[i]`, or `arr[-i]` counted from the end when the flag is set;
    /// checked against the count.
    ArrGet(Reg, Reg, bool, Check),
    /// A new, empty, owned array of the result register's type.
    ArrNew,
    /// The same, with room for n elements: `map`'s result, sized to its
    /// source as the C backend sizes it.
    ArrNewCap(Reg),
    /// Makes room in an owned array for the pushes of a range loop
    /// `start..end` (`..=` with the flag): the C backend's
    /// `fc_arr_reserve_range`, before a loop of plain pushes.
    ArrReserve(Reg, Reg, Reg, bool),
    /// Appends `false` once per value of the range to an owned `[bool]`:
    /// the C backend's `fc_arr_append_false`, for a loop whose body is
    /// only that push.
    ArrAppendFalse(Reg, Reg, Reg, bool),
    /// Appends an element to an owned array (copying it first if shared);
    /// a string element is moved in.
    ArrPush(Reg, Reg),
    /// `arr[i] = v` on an owned array, `arr[-i]` with the flag; checked
    /// like [`Op::ArrGet`], then the array is copied first if shared. A
    /// string is moved in, and the one it replaces released.
    ArrSet(Reg, Reg, Reg, bool, Check),
    /// `arr[i].f = v` on an owned array of records, by field index: checked
    /// like [`Op::ArrSet`], the array copied first if shared, then the
    /// field stored in place, as the C backend stores it (no element read
    /// and written back). A string, array or record is moved in, and the
    /// one it replaces released.
    ArrSetField(Reg, Reg, usize, Reg, bool, Check),
    /// A new owned reference to an array or string (borrowed or owned):
    /// the C backend's retain.
    ArrShare(Reg),
    /// Moves an owned reference: the source stops being live.
    Move(Reg),
    /// Ends an owned reference.
    Release(Reg),
    /// A new owned record of the result register's type, from one value
    /// per field in declaration order; string, array and record values
    /// are moved in.
    RecNew(Vec<Reg>),
    /// A record's field, by index: a string, array or record field is a
    /// new owned reference (the record keeps its own).
    Field(Reg, usize),
    /// Sets an owned record's field; a string, array or record value is
    /// moved in, and the one it replaces released.
    SetField(Reg, usize, Reg),
    /// `s.to_int()`: an [`NTy::Opt`] of an int.
    ToInt(Reg),
    /// The ok value of a result ([`NTy::Res`], moved out; no register
    /// for a unit result) or the value of an [`NTy::Opt`]. Only as the
    /// first instruction of the ok successor of a [`Term::Split`] on it.
    TakeOk(Reg),
    /// The error of a result, moved out. Only as the first instruction of
    /// the error successor of a [`Term::Split`] on it.
    TakeErr(Reg),
    /// `{}`: the map type's shared empty map, an immortal static the
    /// first change copies (the C backend's `FC_MAP_EMPTY`); owned, and
    /// its release does nothing.
    MapEmpty,
    /// A new empty map with storage of its own (`fc_map_new`): a map
    /// literal's, before its entries are set.
    MapNew,
    /// `m[k] = v` on an owned map (copied first if shared): `k` borrowed,
    /// `v` moved in, replacing (and releasing) a value already there.
    MapSet(Reg, Reg, Reg),
    /// A new owned tuple of the result register's type, from one value
    /// per field; string, array and record values are moved in.
    TupNew(Vec<Reg>),
    /// A tuple's field, by index, moved out. A tuple is taken apart
    /// whole: its fields in order, each once, one instruction after
    /// another, and the last ends it ([`verify`] checks this), so nothing
    /// is retained or released for it.
    TupGet(Reg, usize),
    /// The value at `k` in an owned map, which is copied first if shared;
    /// panics if `k` is absent (`fc_map_at`): the read of `m[k] op= v`.
    MapAt(Reg, Reg),
    /// `m[k] = (m.get(k) catch a) + b` with constant ints `a` and `b`, as
    /// the C backend writes it: `fc_map_accumulate_int`.
    MapAccumulate(Reg, Reg, Reg, Reg),
    /// `m[k]` as a value: panics if `k` is absent; a string value is a new
    /// owned reference.
    MapKey(Reg, Reg),
    /// `m.get(k)`: an [`NTy::Opt`] of the value.
    MapGet(Reg, Reg),
    /// `k in m`.
    MapHas(Reg, Reg),
    /// `m.count()`.
    MapLen(Reg),
    /// `m.keys()`, or `m.values()` with the flag: a new owned array, in
    /// insertion order.
    MapList(Reg, bool),
    /// `m.pairs()`: a new owned array of (key, value) tuples, in
    /// insertion order.
    MapPairs(Reg),
    /// `xs.sort_by(…)`: a new owned array of `xs`'s elements ordered by
    /// `keys` (one per element, computed by the lambda), stably, compared
    /// as `<` compares them (the C backend's `fc_arr_sort_by` with its
    /// comparison for the key type).
    ArrSortBy(Reg, Reg),
    /// `m.remove(k)` on an owned map: the removed value as an
    /// [`NTy::Opt`].
    MapRemove(Reg, Reg),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inst {
    pub dst: Option<Reg>,
    pub op: Op,
    /// The source line a panic reports: the enclosing statement's, as in
    /// the C backend.
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Jump(Block),
    Branch(Reg, Block, Block),
    Ret(Option<Reg>),
    /// The checker proves control can't get here (the end of a function
    /// with a result). Lowered to a trap, never to an assumption.
    Unreachable,
    /// On a result or an int-or-nothing: to the first block if it holds
    /// an ok value, to the second if an error or nothing.
    Split(Reg, Block, Block),
    /// Returns the owned error in the register (of the function's error
    /// type). The flag says whether the error starts here (`fail`, which
    /// starts the error-return trace at the line) or is passed on (`?`,
    /// which adds the line to the trace), as in the C backend.
    Fail(Reg, bool, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockData {
    pub insts: Vec<Inst>,
    pub term: Term,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NFn {
    /// Index in `HProgram::fns`.
    pub hir: usize,
    pub name: String,
    /// The type of every register, by number.
    pub regs: Vec<NTy>,
    /// The registers holding the parameters on entry, in order.
    pub params: Vec<Reg>,
    /// The C parameter names, as the C backend spells them.
    pub param_names: Vec<String>,
    pub ret: Option<NTy>,
    /// The error type of a function that can fail: one record.
    pub err: Option<NTy>,
    pub blocks: Vec<BlockData>,
    /// Registers read in place, without a retain or a release in the C
    /// ([`lend`]); re-proved by [`verify`].
    pub lent: Vec<Reg>,
}

impl NFn {
    pub fn block(&self, b: Block) -> &BlockData {
        &self.blocks[b.0 as usize]
    }

    pub fn ty(&self, r: Reg) -> NTy {
        self.regs[r.0 as usize]
    }

    /// Successor blocks of `b`.
    pub fn succs(&self, b: Block) -> Vec<Block> {
        match self.block(b).term {
            Term::Jump(t) => vec![t],
            Term::Branch(_, t, f) | Term::Split(_, t, f) => vec![t, f],
            Term::Ret(_) | Term::Unreachable | Term::Fail(..) => vec![],
        }
    }

    /// Operations that can panic, and how many of them are proven. A
    /// float's ordering comparison (NaN panics), `to_int` and a string
    /// method that can panic (a slice, say) are always checked.
    pub fn check_counts(&self) -> (usize, usize) {
        let mut checked = 0;
        let mut proven = 0;
        for i in self.blocks.iter().flat_map(|b| &b.insts) {
            let c = match &i.op {
                Op::FloatToInt(_) => &Check::Checked,
                Op::Text(t, _) if t.c().1 => &Check::Checked,
                Op::Cmp(op, a, _) if self.ty(*a) == NTy::F64 && !matches!(op, CmpOp::Eq | CmpOp::Ne) => &Check::Checked,
                Op::Bin(op, _, _, c) if op.can_panic() => c,
                Op::Neg(_, c) | Op::ArrGet(_, _, _, c) | Op::ArrSet(_, _, _, _, c) | Op::ArrSetField(_, _, _, _, _, c) => c,
                _ => continue,
            };
            match c {
                Check::Checked => checked += 1,
                Check::Proven(_) => proven += 1,
            }
        }
        (checked, proven)
    }
}

impl fmt::Display for Reg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r{}", self.0)
    }
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "b{}", self.0)
    }
}

/// A readable dump, one instruction per line, for tests and reports.
impl fmt::Display for NFn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ty = |t: NTy| match t {
            NTy::I64 => "i64",
            NTy::Bool => "bool",
            NTy::F64 => "f64",
            NTy::ArrI64 => "[i64]",
            NTy::ArrF64 => "[f64]",
            NTy::ArrBool => "[bool]",
            NTy::Str => "str",
            NTy::ArrStr => "[str]",
            NTy::Rec(_) => "rec",
            NTy::ArrRec(_) => "[rec]",
            NTy::Res(_) => "result",
            NTy::Opt(_) => "opt",
            NTy::Map(..) => "map",
            NTy::Tup(_) => "tuple",
            NTy::ArrTup(_) => "[tuple]",
            NTy::ArrNarrow(_) => "[i64 narrow]",
        };
        let params: Vec<String> = self.params.iter().map(|&p| format!("{p}: {}", ty(self.ty(p)))).collect();
        let ret = self.ret.map_or("unit", ty);
        writeln!(f, "fn {}({}) -> {ret}", self.name, params.join(", "))?;
        for (n, b) in self.blocks.iter().enumerate() {
            writeln!(f, "b{n}:")?;
            for i in &b.insts {
                let dst = i.dst.map(|d| format!("{d}: {} = ", ty(self.ty(d)))).unwrap_or_default();
                writeln!(f, "  {dst}{:?}  @{}", i.op, i.line)?;
            }
            writeln!(f, "  {:?}", b.term)?;
        }
        Ok(())
    }
}
