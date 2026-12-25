//! The builtin interfaces a type parameter can require (ADR 0058), as bits.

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
