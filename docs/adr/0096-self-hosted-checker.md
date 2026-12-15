# ADR 0096: SH4, the type checker in Fastc

- **Status:** Proposed 2026-12-15. SH4a (declarations) in progress.
- **Date:** 2026-12-15
- **Builds on:** ADR 0071 (self-hosting slices and what accepts one),
  ADR 0072 (SH2, the parser and its flat tree), ADR 0091 (SH3: the
  diagnostics, symbols and loader the checker reports through and
  reads from), ADR 0073 (`mut` parameters).

## Context

ADR 0071's slice SH4 is type checking: `crates/check`, which turns the
parsed program into typed HIR (`hir.rs`) or a list of diagnostics.
It is 22,280 lines of Rust. About 2,600 of them (`ownership/`) are SH5,
along with `effects.rs`, `linear.rs` and `region.rs`. That leaves about
19,700 lines for SH4, six times SH2's parser.

What it does, in the order `check_source` runs it:

1. **Collection** (`check.collect`): every type, then every function's
   signature, before any body. This covers records, sums and interfaces,
   type parameters, map keys, types that contain themselves, error sets,
   overload groups, `extern` blocks and handles, the database,
   predicates, std's marked declarations, and parameter and field
   defaults.
2. **Bodies** (`check.bodies`): each function's statements and
   expressions, typed. A body can grow an inferred error set
   (`-> T fails`), so all bodies are checked again until no set grows.
3. **Whole-program checks:** `never fails`, `main`'s signature, route
   tables, `openapi`, overload names.
4. **Lowering:** generic copies (`check.generic`), function-parameter
   specialization (`check.specialize`), defunctionalization
   (`check.defunc`).
5. **Refusals** (`check.refusals`): event handler effects, borrows,
   regions, linear blocks, `sync`. This is SH5's.

A module graph goes through `module_check.rs` instead, which runs the
same steps over every module with each module's scope.

Diagnostics are collected, not stopped at, and sorted by where they
start (a stable sort). `Ty::Error` stands in after an error so that one
mistake is reported once. Parity therefore covers every diagnostic of
a program, in order, cascades and their absence included.

The Rust `Ty` is a tree: `Box`es, `Vec`s, and a `TyRef` carrying the
type's name, its C name and its arguments as owned `String`s and `Ty`s.
The checker clones types freely, so comparing two types walks both
trees, and storing one allocates.

## Decision

### 1. Sub-slices

Each sub-slice is accepted on ADR 0071 section 2's evidence (exact
parity on every repository source plus a corpus written against the
Rust branches, a gate stage, mutations that fail it, timing reported).

| Sub-slice | Component | Dump |
|---|---|---|
| SH4a | Collection for one file: types (records, sums, type parameters), signatures, error sets, overload groups, map keys, self-containing types, the prelude | the type table, each signature, the collection diagnostics |
| SH4b | Bodies, core language: literals, names, operators, `if`, `match` and patterns, loops, arrays, maps, tuples, optionals, records and variants, strings and interpolation | each function's locals and every expression's type, then all diagnostics |
| SH4c | Calls: overloads, defaults, named arguments, builtin methods (`builtins.rs`, `call.rs`, `args.rs`, `text.rs`, `map.rs`), generics and interfaces, lambdas and function values | as SH4b |
| SH4d | Failure: `fails`, `?`, `catch`, inferred error sets and their rounds | as SH4b |
| SH4e | Modules: `module_check.rs`, each module's scope, exports, the std modules | as SH4b, per module |
| SH4f | Domain features: `extern` and handles, routes, `sql` blocks and the database, logs, `api`/`openapi`, JSON and `derive`, regions, `std.memory` blocks, layouts, views | as SH4b |
| SH4g | Lowering: generic copies, specialization, defunctionalization | the lowered HIR |

The order follows dependency. Bodies need declarations, calls need
bodies, and so on, so each sub-slice's dump extends the one before it.
SH4f is last among the checking slices because its features are
independent of each other and each touches few programs. It can be
taken a feature at a time.

### 2. Input: the Fastc parser's tree

The port reads the flat tree of ADR 0072, as `symbols.fc` (ADR 0091
section 6) already does. The Rust checker sees things the parser adds
after parsing, and the port must add the same:

- the hidden functions for parameter and field defaults
  (`defaults.rs`, already in `symbols.fc`);
- the prelude's `type InvalidUtf8(at: int)`, before the program's own
  types.

View expansion is still not ported. A program with a view is skipped
until SH4f.

### 3. Types are interned

A type in the port is an `int`: an index into one table of type nodes
(kind, two fields and a list of children). Each distinct type is
stored once, found through a map from its canonical key. Two types are
equal exactly when their indices are, so comparing is one integer
comparison and storing a type allocates nothing. A record's name, its
C name and whether it needs dropping are looked up from its
declaration, not copied into each use. This is the checker's analogue
of the parser's arena, and the part expected to beat Rust. The dumps
print types structurally, so the two representations are compared by
what they mean, not how they are stored.

### 4. The Rust side of the dumps

The checker's state is private, so a dump outside the crate can't read
it. `fastc_check::selfhost` (hidden from the docs, not a public API)
prints each sub-slice's canonical text. It calls the same steps
`check_source` calls: the collection steps are one function that both
use, so the dump cannot drift from the checker. A sub-slice adds to
this module only what its dump needs.

### 5. Skips are part of the comparison

A program outside a sub-slice prints `skip REASON` on both sides. Each
side decides from its own tree by the same syntactic rule: an import
before SH4e, an `extern` block before SH4f, and so on. The skip line
is compared like any other, so a port that skips what Rust checks
fails parity.

### 6. Not SH4

- The refusal analyses, ownership facts and effects are SH5.
- Generating C is SH7.
- The shipped compiler keeps the Rust checker until SH8.

## Consequences

- One more gate stage per sub-slice. Their corpora grow from the Rust
  checker's error branches, so `tests/self-host/` gains one folder per
  sub-slice.
- `crates/check` gains a hidden dump module and one refactor: the
  collection steps become a function shared with the dump. Neither
  changes what the checker accepts, refuses or emits; the golden suite
  shows it.
- Gaps the port finds in Fastc are fixed in the language as they are
  met, as SH2 did with `mut` parameters and SH3 with `min`, `max` and
  `std.fs` paths.
