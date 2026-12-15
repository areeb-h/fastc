# ADR 0091: SH3, diagnostics, the formatter and module loading in Fastc

- **Status:** Proposed 2026-12-15. SH3a (diagnostics rendering) and
  SH3b (the formatter) are implemented and at parity (sections 3 and 4).
  SH3c (module loading) is not started. The prerequisite it found, `min`
  and `max`, is accepted and implemented as [ADR 0092](0092-min-max.md).
- **Date:** 2026-12-15
- **Builds on:** ADR 0071 (self-hosting slices and what accepts one),
  ADR 0072 (SH2, the parser in Fastc), ADR 0074 (`std.process`,
  `std.fs`).

## Context

ADR 0071's slice SH3 is everything else `crates/syntax` does once a file
is parsed:

- **Diagnostics rendering** (`diag.rs`, about 200 lines): line and
  column lookup, the `error:` / `-->` / caret / `help:` text, the v1
  JSON form, and the edit distance behind "did you mean".
- **The formatter** (`fmt.rs`): token-gap spacing, indentation by open
  brackets, continuation lines and clause words, raw strings and `sql`
  blocks kept as written, and wrapping of over-long lists. Its result
  is accepted only if relexing it gives the same token spellings.
- **Module loading** (`module_path.rs`, `module_graph.rs`,
  `module_symbols.rs`, `packages.rs`, `std_library.rs`,
  `module_loader.rs`): resolving `import` paths to files, the import
  graph and its cycles, exported symbols, packages, and the shipped std
  sources.

They are independent of each other and of the type checker, so they
are three sub-slices, in order of size and of what they need.

## Decision

### 1. Sub-slices

| Sub-slice | Component | State |
|---|---|---|
| SH3a | `diag.rs`: rendering, JSON, edit distance, near matches | implemented, parity on 487 files, gate stage (section 3) |
| SH3b | `fmt.rs`: the formatter, on every repository source and on unformatted variants of them | implemented, parity on 487 files in five forms each, gate stage, faster than Rust (section 4) |
| SH3c | Module paths, graph and symbols (pure), then the loader with `std.fs` and packages | not started |

Each is accepted on ADR 0071 section 2's evidence: exact parity of a
canonical dump on every `.fc` file in the repository plus hand-written
cases, a harness shown to fail, a gate stage, and measured time.

### 2. Rust stays authoritative

A change to the output of a ported Rust component changes its Fastc
port in the same batch (AGENTS.md). Where porting shows the Rust code
doing something its domain never needs, the Rust code may be narrowed
to what both sides can state exactly, if its output on real input does
not change. SH3a did this once (section 3).

### 3. SH3a: diagnostics rendering

`compiler/syntax/diag.fc` ports `diag.rs`: `source_file` and its line
starts, `line_col` (clamped into the file; a byte inside a UTF-8
sequence counts as its first; columns count Unicode scalars),
`line_text` without its `\n` or `\r\n`, `render` (a tab before the
caret stays a tab; the caret is at least one wide; the span's end
saturates at 2^32 - 1 as Rust's `u32` does), `diagnostic_json` and
`to_json` (an empty help is `null`; control characters are `\u00xx`),
`edit_distance` and `near_match` (exactly one candidate within one
edit, for names longer than one byte).

- `crates/syntax/examples/diag_dump.rs` and `compiler/diag_dump.fc`
  print, for each file given: a diagnostic, rendered and as JSON, at
  every token's span, at every fifth token's span shifted one byte on
  (often inside a UTF-8 sequence) and reversed, and at five spans at
  and past the end of the file; messages and helps with quotes,
  backslashes, tabs, newlines, NUL, U+001F and non-ASCII text; the JSON
  array of the first three; and for up to 200 distinct identifiers of
  the file, its near match among them and its edit distance to the next.
- `scripts/self-host-diag.sh` builds both, compares them on every `.fc`
  file plus the cases in `tests/self-host/diag/` (an empty file, only
  newlines, tabs, CRLF and `\r\r\n` endings, lone `\r` endings, text in
  several scripts including `¿`, `ÿ` and U+FFFF, whose UTF-8 holds the
  byte 0xBF, and malformed source), and with `--timing` times both. It
  is the gate's "Self-hosted diagnostics" stage.

**Narrowed in Rust:** `edit_distance` compared `char`s lowercased with
Unicode rules. Its inputs are identifiers and module paths, which the
lexer keeps ASCII, and Fastc's `str.lower()` is ASCII only. It now
compares bytes lowercased as ASCII, which gives the same distance for
every name the compiler can suggest.

**Found and fixed: no `min` or `max`.** The renderer clamps offsets and
the edit distance takes a three-way minimum. Rather than a third copy
of local helpers (the parser had two), numbers gained `a.min(b)` and
`a.max(b)` ([ADR 0092](0092-min-max.md)); `parser.fc` dropped its
helpers for them, at unchanged parity.

**Evidence (2026-12-15, this container: 4 cores, Linux 6.18, GCC 13.3,
rustc 1.97; informal):**

- Parity: 474 of 474 files gave identical dumps (87 MB a side over the
  whole repository); 487 of 487 with SH3b's cases.
- The harness fails when it should. Each change below, made alone to
  `diag.fc`, failed the comparison: a tab before the caret written as
  a space (3 files differ), control characters escaped from 0x1F
  rather than 0x20 (474), `\r` left on a line (3), near matches within
  two edits (351), a zero-wide caret allowed (474). Treating 0xBF as
  not a continuation byte first survived; the `unicode.fc` case gained
  `¿`, `ÿ` and U+FFFF, and it then failed (1). All were reverted.
- Time, every non-case file (438) in one process, lexing, rendering
  and printing, best of 3: **Rust 582 ms, Fastc 931 ms**. Rust is
  faster. Most of the dump is string building and printing of 87 MB;
  rendering is not on any hot path of the compiler, which renders only
  the diagnostics it reports. Recorded as research, as ADR 0071 allows.

### 4. SH3b: the formatter

`compiler/syntax/fmt.fc` ports `fmt.rs` whole: spacing in the gaps
between tokens (none before `,` `:` `)` `]` `.` and after `(` `[` `.`;
one after `,` and `:` and around `=` `==` `!=` `->` `=>` `+=` `-=`),
then indentation, list wrapping and indentation again, the result kept
only if it relexes without a diagnostic to the same spellings. The
indentation counts the distinct lines of the brackets open at a line's
start, one deeper for a line starting with `.` or `|`, after a line
ending in `=`, or starting with a type's clause word at the top level;
the lines of strings and `sql` blocks are kept as written; runs of blank
lines become one. A single-line `[` list of several elements whose line
is over 100 characters gets one element a line, the outermost of nested
ones, never one attached to a name or holding a `#`.

The Rust code trims lines with `str::trim`, which removes Unicode white
space; Fastc's `trim` removes ASCII white space only. The port has its
own `trim` over the same set (U+0085, U+00A0, U+1680, U+2000 to U+200A,
U+2028, U+2029, U+202F, U+205F, U+3000 besides ASCII), so a comment
ending in a no-break space formats the same. This is the Rust
behaviour stated exactly, not a gap: a string's `trim` stays ASCII.

- `crates/syntax/examples/fmt_dump.rs` and `compiler/fmt_dump.fc`
  print, for each file given, the formatted text of five forms: the
  file, the file formatted twice, every line's indentation removed,
  `, `, ` = ` and `: ` without their spaces, and the indentation doubled
  with two trailing spaces and CRLF endings. So every file gives the
  formatter work, and an idempotence failure on either side shows.
- `scripts/self-host-fmt.sh` compares them on every `.fc` file plus
  the cases in `tests/self-host/fmt/` (long lists, nested, attached,
  commented and non-ASCII ones; a list after a name and a space;
  clause words; continuation lines; `sql` blocks, raw strings and
  multi-line interpolation; trailing Unicode white space; blank-only,
  empty, CRLF, lexically invalid and unterminated files), and with
  `--timing` times both. It is the gate's "Self-hosted formatter" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 485 of 485 files, five forms each, identical (3.8 MB a side)
  on the first complete run; 487 of 487 as the repository stood at the
  commit.
- The harness fails when it should. Each change below, made alone to
  `fmt.fc`, failed the comparison: wrapping at 101 characters; `layout`
  dropped from the clause words; no continuation after `=`; U+0085 not
  white space; spacing before `.` and around operators after the token
  dropped; `sql` lines indented; an attached `[` wrapped (this first
  survived; `lists.fc` gained a list after a name and a space, and it
  then failed); inner lists kept when an outer one wraps; blank runs of
  two kept; every open bracket counted rather than every line; U+3000
  not white space; lists holding `#` wrapped. All were reverted. A
  change to a comment survived, as it should.
- Time, the 440 non-case files, five forms each, in one process, best
  of 5 (`scripts/self-host-fmt.sh --timing`, a quiet machine): **Rust
  508 ms, Fastc 363 ms**. While other tests ran: Rust 561, Fastc 522.
  The Fastc formatter is faster mostly because the Fastc lexer is
  (section 3 of ADR 0071): formatting lexes each text three times.

### 5. SH3c, planned

- **SH3c** first ports the pure parts (module paths, the graph and its
  cycle diagnostics, exported symbols) with an in-memory file map, then
  the loader, which reads files with `std.fs` and finds packages and the
  shipped std sources.

## Consequences

- The Fastc compiler now renders its own diagnostics and formats its
  own sources as the shipped one does; SH4's checker port can report
  through it. `compiler/syntax/fmt.fc` formats itself unchanged.
- Numbers have `min` and `max` for every Fastc program, not only for
  the self-hosted compiler.
- Two more gate stages; each builds one example and one Fastc program
  and took under 10 s with the compiler already built.
