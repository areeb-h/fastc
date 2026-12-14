# ADR 0070: Self-hosting, gated slice by slice (SH0–SH10); SH1, the lexer

- **Status:** Proposed 2026-12-14. SH0's lexer harness and SH1 implemented
  (research: nothing in the shipped compiler calls the Fastc code).
- **Date:** 2026-12-14
- **Builds on:** [performance-gated self-hosting](../research/performance-gated-selfhosting.md)
  (the owner's direction), the [self-hosting closure register](../research/selfhosting-closure.md),
  the engineering roadmap's M9, ADR 0042 (C interop: how Fastc reads
  stdin here), ADR 0041 and 0065 (local modules), and the earlier
  restricted scanner experiment (`research/selfhost-scanner/`).

## Context

Fastc's compiler is about 34,000 lines of Rust in four crates:
`crates/syntax` (lexer, parser, formatter, modules), `crates/check`
(types, ownership, effects), `crates/emit_c` (C generation) and
`crates/cli`. Writing it in Fastc would make it the language's largest
real program and drop the Rust toolchain from ordinary builds.

The direction is already set. The owner's note on performance-gated
self-hosting says: replace Rust only where Fastc reaches equal
correctness and competitive performance, and keep Rust wherever it is
faster; no migration by line count; the Rust compiler stays
authoritative while the work is research. Its first candidate is "the
restricted scanner, expanded to full lexer parity". This ADR turns that
into a sequence of slices with one acceptance rule, and does the first.

## Decision

### 1. Slices

Each slice ports one Rust component to Fastc under `compiler/` and is
accepted only on the evidence in section 2. Nothing in the shipped
compiler calls the Fastc code until SH8.

| Slice | Component | Rust today | State |
|---|---|---|---|
| SH0 | Differential harness, one per slice: canonical dumps of both sides, a corpus, a gate stage | — | lexer harness implemented (this ADR) |
| SH1 | Lexer | `crates/syntax/src/lexer.rs` | implemented, parity on 343 files |
| SH2 | Parser and syntax tree | `crates/syntax/src/parser*`, `ast.rs` | not started; see section 4 |
| SH3 | Formatter, diagnostics rendering, module loading | `crates/syntax` | not started |
| SH4 | Type checking | `crates/check` | not started |
| SH5 | Ownership and effect analysis | `crates/check/src/ownership`, `effects.rs`, `linear.rs` | not started |
| SH6 | Semantic optimizations | `crates/check`, `crates/emit_c` | not started |
| SH7 | C generation | `crates/emit_c` | not started |
| SH8 | A Fastc-written driver compiles itself (stage 1) | `crates/cli` | not started |
| SH9 | Stage 2 and stage 3 rebuilds compared under pinned toolchains | — | not started |
| SH10 | Rust leaves the normal build | — | only if SH9 holds and no required workload is faster in Rust |

The C runtime, the C backend and GCC or Clang stay. Replacing Rust and
replacing C are separate problems; only the first is in scope.

### 2. What accepts a slice

- **Exact parity.** The Fastc component's canonical dump equals the
  Rust one, success and failure alike (values, spans, diagnostic text,
  help and order), on every Fastc source in the repository plus a
  corpus of malformed inputs written against the Rust code's branches.
  A bug found on either side is fixed on both, with a regression test.
- **The harness is shown to fail.** A deliberate change to the Fastc
  side must make the comparison fail before the slice is accepted.
- **A gate stage.** `scripts/gate.sh` runs the comparison on every
  change, so either side drifting fails CI.
- **Measured, not claimed.** Both sides are timed on the same input,
  and the result is recorded with the machine, whichever way it falls.
  A slower Fastc slice can still be accepted as research; it replaces
  nothing until it is competitive (the owner's rule).

### 3. SH1: the lexer

`compiler/syntax/lexer.fc` (about 500 lines) ports `lexer.rs`:
newlines that end statements except inside `(` and `[` and before a
`.` or `|` line, string interpolation holes with nested strings, raw
strings, `0x` and `0b` literals with u64 overflow checks, tuple
indexes (`p.0.1`), the refused spellings (`&&`, `===`, `;`, `++`, a
spaced `??`) lexed as their fixes, the 262,144-token budget and the
128-diagnostic cap. Keywords and symbols are carried as their names
(`Kw("fn")`, `Sym("LParen")`), the names the Rust enums print.

- `crates/syntax/examples/lex_dump.rs` prints the Rust lexer's tokens
  and diagnostics in a canonical text form; `compiler/lex_dump.fc`
  prints the Fastc lexer's in the same form. Neither is a public
  command. A float is compared by its source text without `_`: both
  sides convert that same text, and the conversion is not compared.
- `scripts/self-host-lexer.sh` builds both, compares them on every
  `.fc` file in the repository (343 on 2026-12-14, including the 15
  edge cases in `tests/self-host/lexer/`), and with `--timing` times
  both. It is the gate's "Self-hosted lexer" stage.
- The Fastc program reads its source from stdin through an `extern`
  declaration of `read` (ADR 0042), because Fastc has no file or
  argument API yet (section 4). This is the repository's 34th extern
  block.

**Found and fixed: a compiler crash.** An unknown escape followed by a
non-ASCII character, `print("\é")`, left the Rust lexer inside the
character, and `fastc check` panicked (exit 101, no diagnostic). An
unknown escape now takes the whole character after the `\`: the
program gets "unknown escape sequence" with exit 1. A `\` at the end
of the file no longer gives a span past it. Unit test:
`unknown_escape_takes_the_whole_character`.

**Found, not changed:** a string whose interpolation hole holds a
nested string ending in `\` at the end of the file (`x = "{ "\`) gives
the string token, in both lexers, an end past the end of the file. It
doesn't crash, and line and column lookups clamp to the end; it is
recorded here so the parser slice doesn't take it as intended.

**Evidence (2026-12-14, this container: 4 cores, Linux 6.18, GCC 13.3,
rustc 1.97; informal):**

- Parity: 343 of 343 files give identical dumps.
- The harness fails when it should: requiring no digit after `.` in a
  float made the comparison fail on files with ranges (`0..5`), where
  the Fastc side gave `Float 0.` and `Dot`. The change was reverted.
- Time, lex plus dump, process start included, best of 5 on the
  repository's sources concatenated (361,551 bytes, about 95,000
  tokens), two runs: Rust 22 and 30 ms, Fastc 38 and 35 ms. **Rust is
  faster**, by a factor of roughly 1.2 to 1.7 on this noisy machine. The
  Fastc lexer stays research and replaces nothing. The run was not
  profiled. Likely costs to check first: keywords and symbols compared
  as strings, the symbol table walked in order for every symbol, and
  each scanner returning a fresh record.

### 4. What SH1 showed about writing a compiler in Fastc

What worked without workarounds: sum types with payloads, `match` on
strings and or-patterns, u64 arithmetic, string slices, `byte_at`,
`find_from`, `mut` arrays of records, local modules, and string
interpolation inside interpolation.

Gaps, with the workaround used. Each is input for its own ADR, not
decided here:

1. **No program arguments.** `main` takes none, so a compiler can't be
   given a path. The lexer reads stdin instead.
2. **No file API.** Reading goes through an `extern` `read`; writing
   would too. `research/selfhost-abi` has a bounded file-read ABI in C
   that no Fastc program can call yet.
3. **Parameters are immutable, and there are no module-level
   constants.** A scanner can't advance a shared position, so each one
   returns a record (`Scanned(end, tok, diags)`) and the loop applies
   it. The symbol table is built once in `lex` and passed down. A
   recursive-descent parser has much more state to thread; SH2 must
   choose between returning a parser state from every function and
   having the language add something.
4. **A type can't hold itself.** `Add(l: Expr, r: Expr)` is refused
   ("hold it in an array instead"). Syntax trees need `[Expr]` children
   or indexes into an arena (`research/selfhost-core/arena.fc` explores
   the second). This is the first design decision for SH2.
5. **Small diagnostics.** A `match` arm of `{}` is reported as "a
   lambda's body is one expression", which doesn't say what to write
   instead. A typed tuple destructuring, `(a, b): (str, Tok?) = …`, is
   refused with "expected a new line".

### 5. Not decided here

- SH2's tree representation and state threading (section 4, items 3
  and 4).
- Arguments and file APIs (items 1 and 2).
- Whether a self-hosted component ever replaces its Rust counterpart.
  That needs section 2's evidence, and performance competitive with
  Rust, measured on a controlled machine.

## Consequences

- One more gate stage (17). It builds the release compiler and the Rust
  dump example and compiles one Fastc program: a few seconds.
- A change to `lexer.rs` that changes tokens or diagnostics must change
  `lexer.fc` in the same batch, or the gate fails. That is intended.
- No public surface changes. Not affected: syntax, the language
  reference, `fastc agent`, `docs/capabilities-v1.json`,
  `docs/stability.md`, the VS Code grammar and snippets, the LSP and
  `fastc docs`. Fixing the crash changes one diagnostic's span and
  removes a panic; no golden test covered either.
