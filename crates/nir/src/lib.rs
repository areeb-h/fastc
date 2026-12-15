//! NB0 prototype (ADR 0096): a typed, flat, fact-carrying low-level IR.
//!
//! Research only: the shipped compiler never calls this crate. It covers
//! one slice of the language, functions whose values are all `int` or
//! `bool` (section "Subset" below), and does three things with it:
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
//! and released like arrays. Anything else is refused with a reason, and
//! that function stays on the C backend.
//!
//! # Ownership
//!
//! Arrays and strings are *references* ([`NTy::is_ref`]). A reference
//! parameter is borrowed: the caller keeps it alive, and the function
//! never changes, releases or assigns it. Every other reference register
//! owns one reference while it is *live*: from the instruction that
//! defines it ([`Op::ArrNew`], [`Op::ArrShare`], [`Op::Move`], a literal,
//! an interpolation, a string method, an element read from a `[str]`, or
//! a call returning a reference) to the one that ends it
//! ([`Op::Release`], [`Op::Move`] from it, pushing or storing it into a
//! `[str]`, or returning it). Changing an owned array
//! ([`Op::ArrPush`], [`Op::ArrSet`]) copies it first if it is shared, as
//! the C backend does.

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
}

impl NTy {
    /// An array's element type; None for a scalar.
    pub fn elem(self) -> Option<NTy> {
        match self {
            NTy::ArrI64 => Some(NTy::I64),
            NTy::ArrF64 => Some(NTy::F64),
            NTy::ArrBool => Some(NTy::Bool),
            NTy::ArrStr => Some(NTy::Str),
            _ => None,
        }
    }

    pub fn is_arr(self) -> bool {
        self.elem().is_some()
    }

    /// A counted reference: an array or a string.
    pub fn is_ref(self) -> bool {
        self.is_arr() || self == NTy::Str
    }

    /// The array of a scalar type.
    pub fn array_of(self) -> Option<NTy> {
        match self {
            NTy::I64 => Some(NTy::ArrI64),
            NTy::F64 => Some(NTy::ArrF64),
            NTy::Bool => Some(NTy::ArrBool),
            NTy::Str => Some(NTy::ArrStr),
            _ => None,
        }
    }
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
    /// A string literal: an owned reference to a string that is never
    /// freed (releasing it does nothing).
    Str(String),
    /// An interpolation: a new owned string.
    Interp(Vec<Piece>),
    /// A string method ([`text_sig`]); a string or array result is owned.
    Text(TextOp, Vec<Reg>),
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
    /// An array's count.
    ArrLen(Reg),
    /// `arr[i]`, or `arr[-i]` counted from the end when the flag is set;
    /// checked against the count.
    ArrGet(Reg, Reg, bool, Check),
    /// A new, empty, owned array of the result register's type.
    ArrNew,
    /// Appends an element to an owned array (copying it first if shared);
    /// a string element is moved in.
    ArrPush(Reg, Reg),
    /// `arr[i] = v` on an owned array, `arr[-i]` with the flag; checked
    /// like [`Op::ArrGet`], then the array is copied first if shared. A
    /// string is moved in, and the one it replaces released.
    ArrSet(Reg, Reg, Reg, bool, Check),
    /// A new owned reference to an array or string (borrowed or owned):
    /// the C backend's retain.
    ArrShare(Reg),
    /// Moves an owned reference: the source stops being live.
    Move(Reg),
    /// Ends an owned reference.
    Release(Reg),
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
    pub blocks: Vec<BlockData>,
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
            Term::Branch(_, t, f) => vec![t, f],
            Term::Ret(_) | Term::Unreachable => vec![],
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
                Op::Neg(_, c) | Op::ArrGet(_, _, _, c) | Op::ArrSet(_, _, _, _, c) => c,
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
