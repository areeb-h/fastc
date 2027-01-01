# ADR 0072: SH2, the parser in Fastc

- **Status:** Proposed 2026-12-14. The prerequisite it found, `mut`
  parameters, is accepted and implemented as ADR 0073. SH2a (types,
  patterns, expressions), SH2b (statements and blocks) and SH2c
  (declarations, views and the structural budget) are implemented and
  at parity (sections 7 to 9). The expansion of views into functions
  and of default arguments is not ported.
- **Date:** 2026-12-14
- **Builds on:** ADR 0071 (self-hosting slices and what accepts one; SH1,
  the lexer), ADR 0073 (`mut` parameters), ADR 0067 (the ownership facts
  and `fastc explain resources`).

## Context

SH2 ports `crates/syntax`'s parser: `parser.rs` and `parser/*.rs`, about
2,400 lines of recursive descent, into the 476-line tree of `ast.rs`
(`Program`, `FnDecl`, `TypeDecl`, `ExternBlock`, `TestDecl`, `Stmt`,
`Expr`, `Pat`, `TypeExpr`). It keeps a 64-deep nesting budget, caps
diagnostics at 128 with the lexer's, verifies a structural budget on the
finished tree, and sorts diagnostics by position. Module declarations
(`import`, `export`) come back beside the tree.

ADR 0071 section 4 named two obstacles for a parser written in Fastc:

1. **A type can't hold itself.** `Add(l: Expr, r: Expr)` is refused;
   recursion goes through arrays.
2. **Parameters are immutable.** A parser's state has to be returned from
   every function.

The second turned out to be the serious one. A recursive-descent
parser threading a state record through returns was measured at
2026-12-14 (ADR 0073, Context): 40,000 tokens took 27 s, growing 5 to
7.5 times per doubling, because each change to the state copies the
node array. That is why ADR 0073 came first.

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
position, the tree being built and the nesting depth (ADR 0073). Nothing
is copied per call or per node.

### 3. Exact parity, as for the lexer

- `crates/syntax/examples/parse_dump.rs` prints the Rust tree and the
  diagnostics as one canonical S-expression text, node kinds and fields
  in `ast.rs`'s order, spans as byte offsets, a float as its source text
  without `_`. `compiler/drivers/parse_dump.fc` prints the Fastc tree the same
  way.
- `scripts/self-host-parser.sh` compares the two on every `.fc` file in
  the repository plus a malformed corpus in `tests/self-host/parser/`,
  written against each error path of the Rust parser, and is a gate
  stage. A deliberate change must make it fail first (ADR 0071 section
  2).
- Same budgets and same order: 64-deep nesting, the 128-diagnostic cap
  across lexer and parser, the structural budget, diagnostics sorted by
  start.

### 4. Built in three steps, each measured

| Step | Covers |
|---|---|
| SH2a | types, patterns, expressions (precedence, calls, lambdas, `match`, `catch`, interpolation holes parsed from the lexer's hole text) |
| SH2b | statements and blocks |
| SH2c | declarations: functions, records and sum types with their clauses (`sealed`, `opaque`, `without`, `json(…)`, access rules), interfaces, `extern` blocks, tests, `builtin`, `import` and `export`; views as parsed; the structural budget |

Until SH2c, a file using a construct not yet ported is reported as
*unsupported* by the Fastc side and counted, not compared; the gate fails
on any difference among supported files. SH2 is done when no file is
unsupported. (Sections 7 and 8 compare fragments instead of files, so
nothing is reported unsupported since SH2b; section 9 adds every whole
file.)

### 5. What "better than Rust" means here

Measured on the same corpus and machine, with process start excluded:
parse time, allocations (a counting global allocator in
`parse_dump.rs`, Fastc's RI0 counts), and peak memory. The targets are
fewer allocations and lower peak memory than Rust's parser, and equal or
better time. Results are recorded whichever way they fall; per ADR 0071,
a slower port replaces nothing.

### 6. The lexer first gets integer kinds (done 2026-12-14)

The first SH1 lexer carried keywords and symbols as names
(`Sym("LParen")`), so a parser would have compared strings at every
token. The second version gives each token a kind `K`, a sum type
without fields, and spans instead of strings; the dump prints the
names through `kind_name`, and parity held (350 files). It also made
the lexer faster than the Rust one at lexing alone (ADR 0071, section 3).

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
(`crates/syntax/examples/parse_dump.rs`, `compiler/drivers/parse_dump.fc`); the
hidden `fastc_syntax::parse_fragment` is the Rust entry point. A `match`
with a block arm needed statements (SH2b): until section 8 both sides
printed `UNSUPPORTED` and skipped its diagnostics.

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

ADR 0073's exclusivity rule refused `push(p, expr(src, p)?)`, the
parser's commonest call. It was amended: an argument that reads the
variable into a scalar shares nothing.

Not used, considered: vector pipelines (ADRs 0018–0028) work on arrays
of numbers, and a parser's work is branching on one token at a time;
the lexer is where bytes are scanned. Regions (O5) or `std.memory`
blocks (O6) could free a fragment's arrays at once, but each array would
still be allocated and freed; malloc, free and realloc together take
about a third of the instructions. Reusing one arena across fragments
is the next measurement.

### 8. SH2b, implemented (2026-12-14)

`compiler/syntax/parser.fc` now ports `block`, `stmt` and their helpers:
`let` with `mut` and a type, assignment and the ten compound operators,
`set`, tuple and record unpacking, `if` and `else if` chains, `if let`,
`while`, `for`, `region`, `return`, `fail`, `break`, `continue`, `assert`,
the one-line `do` bodies, and the recovery that skips to the next line
after an error. Every message, help line and budget is the Rust one. A
`match` arm and a `catch` handler written as a block are parsed, so
no fragment is unsupported any more.

The fragment harness gains a `block` kind: `parse_dump --harvest` now
also extracts every function and test body, and
`tests/self-host/parser/statements.frag` adds 65 hand-written cases (each
statement error and recovery path, the nesting budget reached inside
statements, `assert` forms, block arms). The Rust parser turns `assert`
into an `if` that panics; the Fastc tree keeps an `Assert` node, and
`compiler/drivers/parse_dump.fc` prints the Rust form from it, so the trees are
compared as Rust builds them. On 2026-12-14 the gate stage compared
13,108 fragments (979 blocks), 175 diagnostics, identical output.

Two mutations were checked by hand and reverted: dropping `let mut`'s
flag fails the harvest, and not restoring the nesting depth when a
statement fails fails `statements.frag` (its last case was added for
that: before it, the mutant passed). Rust's `nested` restores the depth
even on an error; Fastc has no `defer`, so `block` saves the depth and
the stack height before each statement and restores both when it fails.
That is the one pattern the port writes by hand.

Two gaps found on the way were fixed in the compiler, for every program,
not worked around in the port (ADR 0075):

- **A `match` block arm could not give a value**, so `parse_dump.fc`'s
  `pure` needed a chain of `if`s. A block arm of a `match` used as a
  value now gives its last line.
- **Arrays had no `truncate`**: dropping the nodes a failed statement
  pushed meant rebuilding the stack. `xs.truncate(n)` keeps the first
  `n` elements in place.

Measured as in section 7 on the larger harvest (12,933 fragments, bodies
included), best of 5, informal, on a loaded 4-core machine:

| | Rust | Fastc |
|---|---|---|
| lex and parse, 20 passes | 793 ms | 406 ms |
| allocations | 8,104,844 (resizes included) | 3,958,156, plus 779,396 resizes |
| peak live heap | 1.5 MB | 3.5 MB |
| lex, parse and dump, process included | 55 ms | 82 ms |

Parsing alone stays about twice as fast with fewer allocations; peak heap
and the dump (built piece by piece in strings) remain behind Rust, as in
section 7.

### 9. SH2c, implemented (2026-12-14)

`compiler/syntax/parser.fc` now parses whole files: `file` runs the
Rust parser's declaration loop, with its recovery (a failed declaration
resets the nesting depth and the stack and skips to the next line that
starts one) and the duplicate test name it reports and leaves out. It
ports functions (`sync`, `async`, type parameters and their bounds,
`borrow` and `mut` parameters, defaults, `fails`, `= builtin`), records
and sum types with `sealed`, `opaque`, `literal`, `without(…)`,
`layout(…)` and `json(…)`, interfaces, `extern` blocks (handles,
constants, functions and their `mut` and `out` parameters, header and
library names), tests, `builtin`, `import` (module paths, checked as
`module_path.rs` checks them) and `export`, and views: `client` and
`server`, state, derived values, nodes with properties, handlers and
bindings, and UI `if`, `for … key … empty` and `match`. A view child
`if c then a else b` is an expression, as main's Rust parser made it
while SH2c was written; the port followed in the same batch.

The fragment harness gains a `file` kind. `parse_dump --harvest` now
emits each Fastc source as a whole file first, diagnostics or not, and
`tests/self-host/parser/files.frag` adds 42 hand-written files (each
declaration error and recovery path, every clause, views, and the
structural budget). The trees are compared **as parsed**: the Rust
`program()` then expands views into functions (`ui::expand`) and fills
in default arguments, and those passes are not ported, so the Rust
entry point stops before them (`declarations()`). Imports and exports
print first, then functions, types, extern blocks, tests and views, as
the Rust `Program` holds them.

The Rust parser checks a tree's shape before semantic checking
(`parser/structure.rs`): more than 128 deep or 262,144 nodes, and it
reports the node where the walk ran out. The Fastc `verify` walks the
same nodes in the same order: its work list is pushed and popped like
the Rust one. `assert` is the one subtlety. The Fastc tree keeps it as
written; the Rust walk visits the `if` that calls `panic` it was
rewritten to, a side named once being visited in the condition and
again in the message. So the Fastc walk visits that rewriting through
virtual work items, without building it. The node budget needs files
of about half a megabyte, so `scripts/self-host-parser.sh` generates
four rather than keeping them: asserts nested in loops, asserts with
named sides and messages, and one where the budget runs out inside a
typed binding after a type's fields.

On 2026-12-14 the gate stage compared 20,835 fragments (508 whole
files, 1,392 blocks), 876 diagnostics, identical output. Mutations
checked by hand and reverted, each failing the comparison: the depth
budget off by one; the node budget off by one, the type of a binding
walked after its value, and types not walked (each caught only once the
generated typed-binding case was added); a lambda's body and an `else
if` walked wrongly (caught once `files.frag` gained a deep lambda and
an `assert` under `else if`); the assert rewriting's named sides; a
duplicate test kept; the depth not reset after a failed declaration;
recovery skipping past a test; an extern `out` parameter read as
`mut`; a JSON list mixing keys and functions accepted (caught once a
case was added). Widening a `derive`'s end was equivalent: the span
already ends at its last token.

One gap found on the way was fixed in the compiler, for every program
(ADR 0090): arrays had no `contains`, so `name in tests` was refused.
`xs.contains(x)`, `x in xs` and `x not in xs` now work on arrays, with
`==`'s equality and refusals.

Measured as in section 7, best of 5, informal, on a 4-core machine:

| | Rust | Fastc |
|---|---|---|
| lex and parse, 20 passes, the whole harvest (20,115 fragments) | 1,794 ms | 934 ms |
| the same, whole files only (457 files, 717 KB) | 743 ms | 355 ms |
| allocations, whole harvest, 20 passes | 20,539,905 (resizes included) | 8,553,902, plus 2,019,899 resizes |
| peak live heap | 8.1 MB | 10.0 MB |
| lex, parse and dump, process included, whole files only | 71 ms | 57 ms |

Parsing stays about twice as fast as Rust's with fewer allocations, and
on whole files the dump is now faster too; the peak heap remains behind.

**Later (2026-12-15), regions in the drivers.** When `compiler/` was
brought up to the current language, `parse_bench.fc` and
`parse_dump.fc` began giving each fragment a `region` (ADR 0067 O5),
which frees its nodes and strings together; the parser itself is
unchanged. On the harvest of that day (28,952 fragments), the
lex-and-parse bench, interleaved best of 7, went from 1,917 to 1,708 ms
(Rust: 3,664 ms in the script's own run). The table above predates it
and is kept as measured. The lexer bench was tried the same way and
gained nothing (it makes a few large arrays), so it has no region.

## Not decided here

- Incremental or parallel parsing.
- Whether the Fastc tree replaces `ast.rs` for the Rust checker. Until
  SH4 the Rust compiler keeps its own.
- The stack-depth question ADR 0073 records: parity keeps the 64-deep
  budget, which keeps recursion shallow.

## Consequences

- The language change SH2 needed is made once, for every Fastc program
  (ADR 0073), not worked around inside the parser.
- A second gate stage, and a second component whose Rust and Fastc
  versions must change together.
