# ADR 0071: SH2, the parser in Fastc

- **Status:** Proposed 2026-12-14. The prerequisite it found, `mut`
  parameters, is accepted and implemented as ADR 0072. SH2a (types,
  patterns, expressions) is implemented and at parity (section 7);
  SH2b and SH2c are not started.
- **Date:** 2026-12-14
- **Builds on:** ADR 0070 (self-hosting slices and what accepts one; SH1,
  the lexer), ADR 0072 (`mut` parameters), ADR 0067 (the ownership facts
  and `fastc explain resources`).

## Context

SH2 ports `crates/syntax`'s parser: `parser.rs` and `parser/*.rs`, about
2,400 lines of recursive descent, into the 476-line tree of `ast.rs`
(`Program`, `FnDecl`, `TypeDecl`, `ExternBlock`, `TestDecl`, `Stmt`,
`Expr`, `Pat`, `TypeExpr`). It keeps a 64-deep nesting budget, caps
diagnostics at 128 with the lexer's, verifies a structural budget on the
finished tree, and sorts diagnostics by position. Module declarations
(`import`, `export`) come back beside the tree.

ADR 0070 section 4 named two obstacles for a parser written in Fastc:

1. **A type can't hold itself.** `Add(l: Expr, r: Expr)` is refused;
   recursion goes through arrays.
2. **Parameters are immutable.** A parser's state has to be returned from
   every function.

The second turned out to be the serious one. A recursive-descent
parser threading a state record through returns was measured at
2026-12-14 (ADR 0072, Context): 40,000 tokens took 27 s, growing 5 to
7.5 times per doubling, because each change to the state copies the
node array. That is why ADR 0072 came first.

## Decision

### 1. The tree is a flat arena

One file's tree is a few flat arrays, with children named by index:

```fastc
type Node(kind: NodeKind, start: int, end: int, first: int, count: int, text: int, value: int)

type Tree(nodes: [Node], kids: [int], texts: [str], diags: [Diag])
```

A node's children are `kids[first..first + count]`; `text` indexes
`texts` (a name, a string piece), and `value` holds a literal, an
operator or a flag. `NodeKind` is a sum type without fields. This
answers obstacle 1 without any change to the language, and it is the
part expected to beat the Rust parser: Rust's tree allocates once per
`Box`, `Vec` and `String`, about one allocation per node, while the
arena allocates a few growing arrays per file and stays contiguous in
memory. Later slices (the checker) read it by index, as
`research/selfhost-core/arena.fc` sketched.

### 2. State is a `mut` parameter

Every parsing function takes `p: mut Parser`, holding the tokens, the
position, the tree being built and the nesting depth (ADR 0072). Nothing
is copied per call or per node.

### 3. Exact parity, as for the lexer

- `crates/syntax/examples/parse_dump.rs` prints the Rust tree and the
  diagnostics as one canonical S-expression text, node kinds and fields
  in `ast.rs`'s order, spans as byte offsets, a float as its source text
  without `_`. `compiler/parse_dump.fc` prints the Fastc tree the same
  way.
- `scripts/self-host-parser.sh` compares the two on every `.fc` file in
  the repository plus a malformed corpus in `tests/self-host/parser/`,
  written against each error path of the Rust parser, and is a gate
  stage. A deliberate change must make it fail first (ADR 0070 section
  2).
- Same budgets and same order: 64-deep nesting, the 128-diagnostic cap
  across lexer and parser, the structural budget, diagnostics sorted by
  start.

### 4. Built in three steps, each measured

| Step | Covers |
|---|---|
| SH2a | types, patterns, expressions (precedence, calls, lambdas, `match`, `catch`, interpolation holes parsed from the lexer's hole text) |
| SH2b | statements and blocks |
| SH2c | declarations: functions, records and sum types with their clauses (`sealed`, `opaque`, `without`, `json(…)`, access rules), interfaces, `extern` blocks, tests, `builtin`, `import` and `export` |

Until SH2c, a file using a construct not yet ported is reported as
*unsupported* by the Fastc side and counted, not compared; the gate fails
on any difference among supported files. SH2 is done when no file is
unsupported.

### 5. What "better than Rust" means here

Measured on the same corpus and machine, with process start excluded:
parse time, allocations (a counting global allocator in
`parse_dump.rs`, Fastc's RI0 counts), and peak memory. The targets are
fewer allocations and lower peak memory than Rust's parser, and equal or
better time. Results are recorded whichever way they fall; per ADR 0070,
a slower port replaces nothing.

### 6. The lexer first gets integer kinds (done 2026-12-14)

The first SH1 lexer carried keywords and symbols as names
(`Sym("LParen")`), so a parser would have compared strings at every
token. The second version gives each token a kind `K`, a sum type
without fields, and spans instead of strings; the dump prints the
names through `kind_name`, and parity held (350 files). It also made
the lexer faster than the Rust one at lexing alone (ADR 0070, section 3).

### 7. SH2a, implemented (2026-12-14)

`compiler/syntax/parser.fc` ports `type_or_union`, `pattern` and the
expression parser with every message, help line and budget (nesting 64,
chains, postfix). Until SH2b and SH2c exist there are no whole files to
parse, so parity is checked per **fragment**, not per file as section 4
planned: `parse_dump --harvest` extracts the source of every expression,
type and pattern in the repository's Fastc files, and
`tests/self-host/parser/errors.frag` adds 110 hand-written edge and
malformed ones. Both parsers print each fragment's tree as an
S-expression with spans, then its diagnostics
(`crates/syntax/examples/parse_dump.rs`, `compiler/parse_dump.fc`); the
hidden `fastc_syntax::parse_fragment` is the Rust entry point. A `match`
with a block arm needs statements (SH2b): both sides print
`UNSUPPORTED` and skip its diagnostics.

`scripts/self-host-parser.sh` runs the comparison as the gate's
"Self-hosted parser" stage. On 2026-12-14: 11,635 fragments, 90
diagnostics, 21 block-arm matches left to SH2b, identical output.
Changing `..=` to read as `..` in the Fastc parser fails both fragment
files (checked by hand, then reverted).

Measured on that harvest (11,525 fragments, 325 KB), lexing and parsing
each fragment 20 times in one process, best of 5 in each of three runs,
4 cores, informal:

| | Rust | Fastc |
|---|---|---|
| time | 302–335 ms | 210–226 ms |
| allocations | 4,340,604 (resizes included) | 3,116,292, plus 486,976 resizes |
| peak live heap | 1.0 MB | 2.6 MB |

Fastc is faster and allocates less; its peak heap is higher, a target
section 5 set and SH2a misses. Its driver keeps every fragment's text
as a separate string, where Rust's slices borrow the file. With the dump
included and process start counted, the two are about even (35 ms each
in the last run; Rust was ahead, 26 against 42 ms, before the change
below): the Fastc dump builds strings piece by piece.

Two compiler problems found on the way are fixed for every program:

- **`==` on a sum type without fields** called the runtime's generic
  `fc_val_eq`, 16% of the parser's instructions. The C emitter now
  compares tags; parse time fell from 266 to about 210 ms.
- **Evaluation order with `mut` arguments.** The emitter hoisted calls
  into temporaries but left plain reads inline, so in
  `pair(ys.count(), grow(ys))` the `grow` ran first. Arguments, and both
  sides of arithmetic and comparisons, are now read in order when a later
  one changes a `mut` variable, as are a builtin method's receiver and an
  `extern` call's arguments (`tests/golden/mut_params_order.fc`).

ADR 0072's exclusivity rule refused `push(p, expr(src, p)?)`, the
parser's commonest call. It was amended: an argument that reads the
variable into a scalar shares nothing.

Not used, considered: vector pipelines (ADRs 0018–0028) work on arrays
of numbers, and a parser's work is branching on one token at a time;
the lexer is where bytes are scanned. Regions (O5) or `std.memory`
blocks (O6) could free a fragment's arrays at once, but each array would
still be allocated and freed; malloc, free and realloc together take
about a third of the instructions. Reusing one arena across fragments
is the next measurement.

## Not decided here

- Incremental or parallel parsing.
- Whether the Fastc tree replaces `ast.rs` for the Rust checker. Until
  SH4 the Rust compiler keeps its own.
- The stack-depth question ADR 0072 records: parity keeps the 64-deep
  budget, which keeps recursion shallow.

## Consequences

- The language change SH2 needed is made once, for every Fastc program
  (ADR 0072), not worked around inside the parser.
- A second gate stage, and a second component whose Rust and Fastc
  versions must change together.
