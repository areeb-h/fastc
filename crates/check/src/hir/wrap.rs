/// Wrapping integer arithmetic (ADR 0114): the result modulo 2^bits of
/// the receiver's type, two's complement for the signed ones; it never
/// panics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    /// `a.wrapping_add(b)`
    Add,
    /// `a.wrapping_sub(b)`
    Sub,
    /// `a.wrapping_mul(b)`
    Mul,
    /// `a.wrapping_neg()`: `0 - a`.
    Neg,
}
