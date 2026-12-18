# ADR 0114: Raw strings, `"""…"""`, as implemented

- **Status:** Accepted 2026-12-18, recording behaviour implemented since
  the first compiler (`2d98699`, 2026-12-06). Preview since 2026-12-18
  (`raw_strings`, ADR 0070 batch 3).
- **Date:** 2026-12-18
- **Builds on:** `docs/design.md` (the historical proposal: "Raw strings
  `"""…"""` (for regex and paths)"), ADR 0065 (levels), ADR 0070
  (promotion item by item), ADR 0072 (the self-hosted lexer, which
  implements the same rule).

## Context

Raw strings have been in the lexer from the start, and goldens, recipes
(`json_roundtrip`, `library_api`, `route_tests`) and the agent guide use
them for JSON, SQL, regular expressions and paths. No ADR decided them: `docs/stability.md`
pointed at `docs/design.md`, which the language spec calls a historical
proposal, and the only statement of the rules was the agent guide. ADR
0065 needs a decision record with exit checks before a feature reaches
Preview, as `positional_records` needed in batch 1 (ADR 0070).

This ADR writes down what the lexer does (`crates/syntax/src/lexer.rs`,
`string`, and `compiler/syntax/lexer.fc`). It changes no behaviour.

## Decision

A string that starts with `"""` is a raw string.

1. **No escapes and no holes.** Every byte up to the closing quotes is
   the value: `"""\d+"""` holds a backslash, `"""{name}"""` holds the
   braces and the name, and `{{` stays two braces.
2. **The first `"""` closes it.** The lexer finds the next `"""` after
   the opening one. So a raw string can't contain `"""`, and it can't
   end with `"`: in `""""a""""` the string is `"a` followed by a stray
   `"`. Quotes inside, one or two at a time, are kept: `"""say "hi"
   """`.
3. **It may span lines.** Newlines, indentation and blank lines are
   kept as written. Nothing is stripped: a raw string that starts or
   ends with a line break holds that line break, and no common
   indentation is removed.
4. **Bytes, not lines, are kept.** The source is read as UTF-8 and the
   bytes between the quotes are copied unchanged. In a file with CRLF
   line ends, the `\r` of each line end inside a raw string stays in
   the value (`"""a<CR><LF>b"""` has 4 bytes). There is no
   normalisation, here or anywhere in the lexer.
5. **`""""""` is the empty string.**
6. **Unterminated.** With no closing `"""` before the end of the file,
   the lexer reports `unterminated raw string`, at the opening quotes,
   with the help ``close it with `"""` ``; what follows is not read as
   code.
7. **A constant.** A raw string is a `str` literal like any other, with
   no evaluation order or resource effect of its own: it is the same
   token, `Str` with one literal piece, as an ordinary string without
   holes.
8. **The formatter never rewrites one** (`crates/syntax/src/fmt.rs`, the
   comment above `wrap_lists`): its lines are emitted as they are,
   without indentation, spacing or list wrapping.

## Alternatives

- **Stripping a leading newline and common indentation**, as Swift and
  Kotlin's `trimIndent` do. Rejected for now: programs already rely on
  every byte being kept, and changing it would change their values.
  A later ADR can add an explicit form.
- **Normalising CRLF to LF.** Rejected here because it would change
  behaviour; a file's line ends are what its editor wrote. A program
  that needs LF only can `replace("\r\n", "\n")`.
- **A delimiter that can vary** (Rust's `r#"…"#`). Not needed so far:
  a text containing `"""` is written as an ordinary string.

## Exit checks (met 2026-12-18)

- Positive: `tests/golden/raw_strings.fc` (a backslash pattern, a
  Windows path, `{…}` and `{{` kept, quotes inside, the empty string,
  several lines with indentation and a `{`, leading and trailing line
  breaks kept, `\n` kept as two bytes), debug and release.
- Negative: `tests/golden/err_raw_string.fc` (unterminated, and no other
  error); the self-hosted lexer's `tests/self-host/lexer/unterminated.fc`.
- Boundary: the empty string and the edges in `raw_strings.fc`; CRLF
  checked by hand (4 bytes, `[97, 13, 10, 98]`) and stated in point 4.
  No golden holds a CRLF file, because the repository's text files use
  LF line ends.
- Formatter: `crates/syntax/tests/fmt_constructs.rs`
  `raw_strings_are_never_rewritten`.
- The language spec states the rules (Values and arithmetic).
- Self-hosting: `tests/self-host/lexer/strings.fc` (lines, holes, empty)
  compared by `scripts/self-host-lexer.sh`.

## Consequences

- `raw_strings` is Preview: a change to any point above needs an ADR
  revision and migration notes.
- The agent guide, the spec and this ADR say the same thing.
