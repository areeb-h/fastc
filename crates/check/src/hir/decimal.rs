//! Exact decimals (ADR 0086): their types, rounding modes and operations.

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
    /// In the order the runtime numbers them (`FcRounding` in rt.h).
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
