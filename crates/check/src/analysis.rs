//! Backend-independent conservative integer range analysis.
use crate::hir::Arith;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub fn wide(lo: i128, hi: i128) -> Option<Self> {
        Some(Self { lo: i64::try_from(lo).ok()?, hi: i64::try_from(hi).ok()? })
    }

    pub fn arithmetic(self, op: Arith, rhs: Self) -> Option<Self> {
        let (a, b, c, d) = (i128::from(self.lo), i128::from(self.hi), i128::from(rhs.lo), i128::from(rhs.hi));
        match op {
            Arith::IntAdd => Self::wide(a + c, b + d),
            Arith::IntSub => Self::wide(a - d, b - c),
            Arith::IntMul => {
                let products = [a * c, a * d, b * c, b * d];
                Self::wide(*products.iter().min()?, *products.iter().max()?)
            }
            Arith::IntMod if rhs.lo == rhs.hi && rhs.lo > 0 => Self::wide(0, d - 1),
            _ => None,
        }
    }
}

