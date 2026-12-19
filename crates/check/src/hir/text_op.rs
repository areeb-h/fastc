//! The string operations the checker lowers string methods to.

/// The string methods of ADR 0010, slices, `[str].join` and `[byte].to_str`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOp {
    Count,
    ByteCount,
    ByteAt,
    /// `s[a..b]`, and `s[a..]`.
    Slice,
    SliceFrom,
    /// `s.find(x)` is `s.find_from(x, 0)`.
    FindFrom,
    FindLast,
    Contains,
    StartsWith,
    EndsWith,
    StripPrefix,
    StripSuffix,
    Split,
    SplitOnce,
    Lines,
    Words,
    Chars,
    Trim,
    TrimStart,
    TrimEnd,
    /// Unicode's full case conversion (ADR 0122).
    Lower,
    Upper,
    /// ASCII letters only (ADR 0122), for protocol text.
    AsciiLower,
    AsciiUpper,
    Replace,
    Repeat,
    Join,
    Bytes,
    ToInt,
    ToFloat,
    /// `[byte].to_str()`: `str ! InvalidUtf8`.
    ToStr,
    /// std.json's `plain_end(s, at)`: no method names it; the compiler
    /// writes it as `plain_end`'s body (derive.rs).
    JsonPlainEnd,
    /// Whether `s[start..end]` is a key, compared in place: what the
    /// decoders derive.rs writes test each member's key with.
    JsonKeyIs,
}

impl TextOp {
    /// The runtime function, and whether it takes the source location
    /// because it can panic.
    pub fn c(self) -> (&'static str, bool) {
        use TextOp::*;
        match self {
            Count => ("fc_str_count", false),
            ByteCount => ("fc_str_byte_count", false),
            ByteAt => ("fc_str_byte_at", true),
            Slice => ("fc_str_slice", true),
            SliceFrom => ("fc_str_slice_from", true),
            FindFrom => ("fc_str_find_from", true),
            FindLast => ("fc_str_find_last", false),
            Contains => ("fc_str_contains", false),
            StartsWith => ("fc_str_starts_with", false),
            EndsWith => ("fc_str_ends_with", false),
            StripPrefix => ("fc_str_strip_prefix", false),
            StripSuffix => ("fc_str_strip_suffix", false),
            Split => ("fc_str_split", true),
            SplitOnce => ("fc_str_split_once", true),
            Lines => ("fc_str_lines", false),
            Words => ("fc_str_words", false),
            Chars => ("fc_str_chars", false),
            Trim => ("fc_str_trim", false),
            TrimStart => ("fc_str_trim_start", false),
            TrimEnd => ("fc_str_trim_end", false),
            Lower => ("fc_str_lower", false),
            Upper => ("fc_str_upper", false),
            AsciiLower => ("fc_str_ascii_lower", false),
            AsciiUpper => ("fc_str_ascii_upper", false),
            Replace => ("fc_str_replace", true),
            Repeat => ("fc_str_repeat", true),
            Join => ("fc_str_join", false),
            Bytes => ("fc_str_bytes", false),
            ToInt => ("fc_str_to_int", false),
            ToFloat => ("fc_str_to_float", false),
            ToStr => ("fc_utf8_invalid_at", false),
            JsonPlainEnd => ("fc_str_json_plain_end", true),
            JsonKeyIs => ("fc_str_json_key_is", false),
        }
    }

    /// For the methods that give pieces of a string, the runtime function
    /// that gives the next one: a `for` loop over them builds no array.
    pub fn next_piece(self) -> Option<&'static str> {
        match self {
            TextOp::Split => Some("fc_str_next_split"),
            TextOp::Lines => Some("fc_str_next_lines"),
            TextOp::Words => Some("fc_str_next_words"),
            TextOp::Chars => Some("fc_str_next_chars"),
            _ => None,
        }
    }
}
