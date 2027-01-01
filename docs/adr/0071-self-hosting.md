# ADR 0071: Self-hosting, gated slice by slice (SH0–SH10); SH1, the lexer

- **Status:** Proposed 2026-12-14. SH0's lexer harness and SH1 implemented
  (research: nothing in the shipped compiler calls the Fastc code). SH1
  rewritten the same day on [ADR 0073](0073-mut-parameters.md)'s `mut`
  parameters; SH2's design proposed in [ADR 0072](0072-self-hosted-parser.md).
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
| SH1 | Lexer | `crates/syntax/src/lexer.rs` | implemented, parity on 362 files; lexing faster than Rust (section 3) |
| SH2 | Parser and syntax tree | `crates/syntax/src/parser*`, `ast.rs` | SH2a (types, patterns, expressions), SH2b (statements, blocks) and SH2c (declarations, views, the structural budget) at parity on 20,835 fragments including 508 whole files, gate stage, parsing faster than Rust (informal); view expansion not ported; [ADR 0072](0072-self-hosted-parser.md) |
| SH3 | Formatter, diagnostics rendering, module loading | `crates/syntax` | SH3a (diagnostics rendering) at parity on 487 files, slower than Rust; SH3b (formatter) at parity on 487 files in five forms, faster than Rust (informal); SH3c's module paths, import graph, symbol resolution and module loader at parity, the loader faster than Rust (informal); gate stages; [ADR 0091](0091-self-hosted-syntax-services.md) |
| SH4 | Type checking | `crates/check` | designed in [ADR 0097](0097-self-hosted-checker.md) (proposed): sub-slices SH4a–SH4g, types interned; SH4a (declarations) at parity, SH4b's six steps (function bodies' constructs), SH4c's seven steps (calls, method calls, lambdas, function types, generics, calls of generic functions, calls of functions sharing a name) and SH4d (declared failure, inferred and open error sets) at parity on 3,576 functions, SH4e (declarations and bodies over module graphs, qualified names) at parity on 133 graphs, SH4f's first five steps (`extern` blocks, `builtin` marks, type clauses, interfaces and operator constraints, logs and panic holes) its sixth step (layouts and bytes, std.memory's blocks, regions) and its seventh step's first part (explicit type arguments) at parity, gate stages; its completion is ADR 0112's R1 |
| SH5 | Ownership and effect analysis | `crates/check/src/ownership`, `effects.rs`, `linear.rs` | not started |
| SH6 | Semantic optimizations | `crates/check`, `crates/emit_c` | not started |
| SH7 | C generation | `crates/emit_c` | not started |
| SH8 | A Fastc-written driver compiles itself (stage 1) | `crates/cli` | not started |
| SH9 | Stage 2 and stage 3 rebuilds compared under pinned toolchains | — | not started |
| SH10 | Rust leaves the normal build | — | only if SH9 holds and no required workload is faster in Rust; [ADR 0112](0112-replacing-rust.md) (proposed) makes eliminating Rust the goal, with milestones R1–R7 |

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

`compiler/syntax/lexer.fc` (about 650 lines) ports `lexer.rs`:
newlines that end statements except inside `(` and `[` and before a
`.` or `|` line, string interpolation holes with nested strings, raw
strings, `0x` and `0b` literals with u64 overflow checks, tuple
indexes (`p.0.1`), the refused spellings (`&&`, `===`, `;`, `++`, a
spaced `??`) lexed as their fixes, the 262,144-token budget and the
128-diagnostic cap.

The second version (2026-12-14) is written for speed. A token is
six scalars, `Token(kind: K, start, end, value, first, count)`, with
`K` a sum type without payloads (a 32-bit tag in C); identifiers and
floats are source spans, not strings; string literals keep their
pieces in one shared array (`first`, `count`). Keywords are found by
length and first bytes, symbols by a `match` on the byte. The scanner
state is one `lx: mut Lx` parameter ([ADR 0073](0073-mut-parameters.md)),
so no scanner returns a record. `kind_name` gives the names the Rust
enums print (`Kw fn`, `Sym LParen`) for the dump only.

- `crates/syntax/examples/lex_dump.rs` prints the Rust lexer's tokens
  and diagnostics in a canonical text form; `compiler/drivers/lex_dump.fc`
  prints the Fastc lexer's in the same form, and `compiler/bench/lex_bench.fc`
  lexes 20 times for timing, beside `lex_dump --bench 20`. None is a public
  command. A float is compared by its source text without `_`: both
  sides convert that same text, and the conversion is not compared.
- `scripts/self-host-lexer.sh` builds both, compares them on every
  `.fc` file in the repository (362 on 2026-12-14, including the 16
  edge cases in `tests/self-host/lexer/`), and with `--timing` times
  both, with and without the dump. It is the gate's "Self-hosted lexer"
  stage.
- The Fastc drivers read their source through `compiler/drivers/io.fc`: first
  from stdin through an `extern` declaration of `read` (ADR 0042), since
  2026-12-14 with std.fs from the path given as the first argument, or
  `"/dev/stdin"` (ADR 0074, closing section 4's items 1 and 2).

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

- Parity: 343 of 343 files gave identical dumps for the first version;
  350 of 350 for the second.
- The harness fails when it should: requiring no digit after `.` in a
  float made the comparison fail on files with ranges (`0..5`), where
  the Fastc side gave `Float 0.` and `Dot`. The change was reverted.
- Time, lex plus dump, process start included, best of 5 on the
  repository's sources concatenated (361,551 bytes, about 95,000
  tokens), two runs, first version: Rust 22 and 30 ms, Fastc 38 and
  35 ms. Rust was faster. Lexing alone, 20 passes in one process, first
  version: Rust 118–157 ms, Fastc 432–486 ms. Callgrind put about 30% of
  the Fastc time in `malloc`, `free` and new arrays (a record and
  strings for every token), and 3% in comparing kinds as strings.
- Second version, 2026-12-14, the same corpus grown to 370,343 bytes:
  lexing alone, 20 passes, best of 5: **Rust 128 ms, Fastc 88 ms**;
  six alternating runs, Rust 163–179 ms and Fastc 68–115 ms. With the
  dump and process start: Rust 25 ms, Fastc 29 ms (printing dominates).
  The Fastc lexer is faster by its design, not its code generation: the
  Rust lexer gives each identifier and keyword an owned `String`, the
  Fastc one a span. The same design in Rust would likely be as fast or
  faster; the comparison is with the lexer the compiler ships.
  Informal, on a noisy machine; nothing is replaced on it (section 2
  needs a controlled machine).

### 4. What SH1 showed about writing a compiler in Fastc

What worked without workarounds: sum types with payloads, `match` on
strings and or-patterns, u64 arithmetic, string slices, `byte_at`,
`find_from`, `mut` arrays of records, local modules, and string
interpolation inside interpolation.

Gaps, with the workaround used. Each is input for its own ADR, not
decided here:

1. **No program arguments.** `main` takes none, so a compiler can't be
   given a path. The lexer read stdin instead. **Closed by
   [ADR 0074](0074-std-fs-process.md)**: `std.process.args()`.
2. **No file API.** Reading went through an `extern` `read`; writing
   would have too. `research/selfhost-abi` has a bounded file-read ABI
   in C that no Fastc program could call. **Closed by ADR 0074**:
   `std.fs`'s `read`, `read_text`, `write` and `write_text`.
3. **Parameters are immutable, and there are no module-level
   constants.** A scanner can't advance a shared position, so each one
   returned a record (`Scanned(end, tok, diags)`) and the loop applied
   it. Threading a parser state that way is quadratic: a parameter is
   borrowed and O3 never moves one, so the callee's copy shares the
   caller's arrays and the next `push` copies them (40,000 tokens took
   27 s). **Closed by [ADR 0073](0073-mut-parameters.md)** (`name: mut T`,
   experimental): the same run takes 6 ms. Module constants stay open;
   the lexer replaced its symbol table with a `match`.
4. **A type can't hold itself.** `Add(l: Expr, r: Expr)` is refused
   ("hold it in an array instead"). Syntax trees need `[Expr]` children
   or indexes into an arena (`research/selfhost-core/arena.fc` explores
   the second). [ADR 0072](0072-self-hosted-parser.md) proposes the
   arena: a flat node array with child ranges.
5. **Small diagnostics.** An assignment as a `match` arm
   (`Nl => newline = true`) was reported as "expected a new line after
   the arm", and the recovery then misread the next arm, `Skip => {}`,
   as a lambda ("a lambda's body is one expression"). A typed tuple
   destructuring, `(a, b): (str, Tok?) = …`, was refused with "expected
   a new line". **Fixed 2026-12-14:** "an arm's value is an expression,
   so it can't assign" with the block to write, one error per such arm
   and the next arms parsed as arms; "names unpacked from a tuple can't
   be given types". Tests: `err_match_arm_assign`, `err_tuple_typed`
   and two parser unit tests.

### 5. Not decided here

- SH2's tree (section 4, item 4), proposed in ADR 0072.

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
