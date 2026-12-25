//! A number literal's digits, exactly.

/// The digits a number literal with a point or a `d` is written with, for
/// an exact decimal (ADR 0086): never read through a binary float.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exact {
    /// The digits without the point; none for an exponent, or for more
    /// than `Exact::MAX` digits.
    pub units: Option<i128>,
    /// How many digits follow the point.
    pub scale: u32,
    /// Written with a `d`: always a decimal.
    pub suffix: bool,
}

impl Exact {
    /// The most digits a decimal holds (ADR 0086 DE1).
    pub const MAX: u32 = 38;

    /// `text`, digits with an optional point.
    pub(super) fn read(text: &str, suffix: bool) -> Exact {
        let (whole, part) = text.split_once('.').unwrap_or((text, ""));
        let digits = format!("{whole}{part}");
        let short = digits.trim_start_matches('0').len() <= Exact::MAX as usize && part.len() <= Exact::MAX as usize;
        let units = if short { digits.parse().ok() } else { None };
        Exact { units, scale: u32::try_from(part.len()).unwrap_or(u32::MAX), suffix }
    }
}
