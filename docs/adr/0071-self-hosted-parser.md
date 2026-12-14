# ADR 0071: SH2, the parser in Fastc

- **Status:** Proposed 2026-12-14. The prerequisite it found, `mut`
  parameters, is accepted and implemented as ADR 0072; the parser itself
  is not started.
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
