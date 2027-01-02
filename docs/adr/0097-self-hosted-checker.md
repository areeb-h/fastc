# ADR 0097: SH4, the type checker in Fastc

- **Status:** Proposed 2026-12-15. SH4a (declarations) is implemented
  and at parity (section 7).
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

### 7. SH4a: declarations

`compiler/check/types.fc` is the type table: interned nodes, the
builtin constraints, and the questions collection asks of a type
(`name`, `needs_drop`, `has_error`, `ordered`, `mentions`,
`in_errors`, `lacks`, `held_by_value`, the overload `head`,
substitution, and error sets in Rust's canonical order, which sorts a
generic error type's arguments by their `{:?}` text).
`compiler/check/decls.fc` ports collection for one file, in Rust's
order:

- the prelude's `InvalidUtf8`, then the program's types and the hidden
  default functions;
- types: names (uppercase, taken once across types and variants),
  which hold reference-counted parts (a fixpoint over the types as
  written), type parameters and their constraints, records without
  fields, fields twice, unused type parameters, map keys (put off until
  every type is declared), and types holding themselves by value;
- type expressions: named types with every help and near match,
  qualified names (no module is in scope), generic types and their
  argument counts and constraints, optionals, maps, tuples, function
  types that fail, and unions;
- signatures: builtins redefined, error sets (the ok value, twice, not
  a record or sum), constraints on a type parameter standing for
  errors, `mut` in a function that may suspend, parameters twice, and
  overload groups.

A file is skipped for a view, an import or export, a syntax error, an
`extern` block, a database or predicate, an interface, a `builtin`
mark, or a type clause (`sealed`, `opaque`, `literal`, `without`,
`layout`, `table`, `json`). Those are later sub-slices' work (imports
and exports came with SH4e, section 19; `extern` blocks with SH4f's
first step, section 23; `builtin` marks with its second, section 24).

- `crates/check/examples/decls_dump.rs` prints `fastc_check::selfhost`'s
  declarations: the type table, each signature, the overload groups and
  the diagnostics sorted as `check_source` sorts them.
  `compiler/drivers/decls_dump.fc` prints the port's.
- `scripts/self-host-decls.sh` compares them on every `.fc` file plus
  `tests/self-host/decls/` (14 files: names, drops, fields, types
  holding themselves, map keys, generic types, unknown types, widths,
  error sets, generic error ordering, signatures, overloads, defaults,
  function types and unions), and is the gate's "Self-hosted
  declarations" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 546 of 546 files identical (278 dumped, 268 skipped, 136
  diagnostics). The repository alone had one difference on the first
  run: an exported view, which the Fastc dump's skip rule missed inside
  `export`. The corpus was identical on its first run.
- The harness fails when it should. Each change below, made alone,
  failed the comparison: lowercase variant names accepted; a function
  type not dropped; `Ordered` and `Hash` not implying `Eq`; an optional
  accepted as a map key; map keys in fields checked before every type
  is declared; generic errors ordered by type alone; `Eq` ignoring a
  function inside; arrays of different elements taken as different
  overloads; an optional not holding its contents by value; parameters
  twice not reported; the `mut` span one byte longer; near matches not
  offering declared types; every default the first of its name; a
  union with a bad member kept. One survived and must: `nothing` failing
  `Show`, since no type argument written in source can be `nothing`.
  All were reverted.
- Time, the 546 files in one process (parse, collect, print): Rust
  80 ms, Fastc 49 ms.

**Found along the way:** a range is a value only in `for` (`(0..n).any(…)`
is refused), and arrays have `sort_by` but no `sorted`. The port uses
loops and `sort_by(x => x)`; neither is a defect, but both are noted
for SH4b's larger bodies.

### 8. SH4b: function bodies

SH4b is taken a step at a time, because a function body may use any
construct at all. Each function is checked or skipped on its own:

- **Per-function skips.** A function that uses a construct a later step
  or sub-slice ports prints `fn NAME skip REASONS`: the reasons of its
  outermost such constructs (`method`, `map`, `catch`, `call`,
  `fails`, `generic`, …), sorted. The rule reads only the tree and the
  file's names (its functions, types and variants), so each side
  decides it alone: `compiler/check/slice.fc` for the port, and
  `crates/check/examples/bodies_dump.rs` for Rust. A call whose callee
  is a name the function binds anywhere is skipped as `call-local`,
  since it may call a local, and a name that is also a function's or a
  constructor's is skipped wherever it appears, so the rule does not
  need scopes. The file-level rule of section 7 moved to
  `crates/check/examples/shared/file_skip.rs` and `slice.fc`, shared
  by both dumps.
- **Diagnostics.** Collection's diagnostics are all printed. A body
  diagnostic is printed unless it starts inside a skipped function.
  Skipped functions don't change the others: none of the checked ones
  calls a function that can fail, so the inferred-error rounds give
  them the same diagnostics in every round.
- **Typed bodies.** The port builds hir.rs's `HFn` as a flat arena (an
  `HN` per expression, statement and block), and both dumps print each
  function's line, parameters, locals and its body as nested
  statements and `(kind parts… : type)` expressions, floats by their
  bits. `fastc_check::selfhost::bodies` prints Rust's from the same
  rounds `check_source` runs: they are now one checker method,
  `bodies`.
- **State.** Checking goes on from collection's state (`decls.fc`'s
  `C`), so a `let` annotation is resolved by the same code that
  resolves signatures, and diagnostics land in one list in Rust's
  order.

The first step covers literals (every integer width and its limits,
floats, bytes), names, unary and binary operators with every refusal,
`if … then … else`, interpolation and format specs, `let`, `mut`,
changes and compound changes, `if`, `while`, `for` over a range,
`break`, `continue`, `return` and a function's last value, unused
names, `borrow` on copied values, `assert` without a message or
comparison (as Rust's parser desugars it), and calls of `print`,
`eprint`, `panic` and unknown names, with every help.

- `scripts/self-host-bodies.sh` compares the dumps on every `.fc` file
  plus `tests/self-host/bodies/` (5 files at the first step: literals,
  operators, statements, strings, parameters), and is the gate's "Self-hosted
  bodies" stage.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 555 files (272 skipped), 200 functions checked and 602
  skipped, 266 diagnostics, identical. The repository and the corpus
  were both identical on their first run.
- The harness fails when it should. Fourteen of fifteen changes, each
  made alone, failed the comparison: an int literal's lower limit one
  short; a signed width's limit off by one; a literal not taking its
  type from the other operand; `_names` reported unused; the help for
  mixing int and float swapped; bools ordered; a fixed integer
  condition given the int help; a span one byte longer; a precision
  refused on floats; the `borrow` span one byte shorter; a shift by the
  width allowed; a name declared twice allowed; a value not made
  optional where one is expected; loop variables never reported
  unused. The two that first survived (the fixed integer condition and
  the optional) were caught once the corpus gained a case for each. One
  survives and must: a last line that returns on every path, which
  only a `match` can be and which this step skips. All were reverted.
- Time, the 555 files in one process (parse, collect, check, print):
  Rust 98 ms, Fastc 52 ms.

**Second step.** Arrays (literals, `[]` with and without an expected
type, element refusals), tuples and their parts (`t.0`), `none`, indexing
(negative literals count from the end and are stored negated, as Rust
stores them, down to the smallest int; map keys; strings and other
types refused), record field reads (with a function's, a near name's or
the field list's help; a sum type's variant list; a builtin method's
help from `methods_of`), assignment to places (`xs[i] = v`, `p.f = v`,
`m[k] = v`, compound forms and deeper paths, an immutable root reported
at the root), `for` over an array (refusals for maps, ints and other
types, the loop name still declared after an error) and `if let` with
its refusals and unused names. The skip rule no longer skips these
constructs; a `for` with a tuple pattern still is.

- The corpus gained 3 files (collections, places, iteration).

**Evidence (2026-12-15, the same container; informal):**

- Parity: 559 files (273 skipped), 245 functions checked and 569
  skipped, 350 diagnostics, identical. After merging ADR 0093 T2
  (`assert … fails`, skipped as `panic-holes`, as Rust makes it a
  `panic` of a report with holes) and lib.rs's `err` reporting each
  span and message once, now ported to `decls.fc`'s `err` and
  `bodies.fc`'s `report`: 563 files, 247 checked and 579 skipped, 346
  diagnostics, identical; declarations 563 files, 133 diagnostics. The repository was identical on
  its first run; the corpus found one real difference, a negative index
  stored as its magnitude where Rust stores the negated literal, fixed
  in the port.
- Twenty-one changes, each made alone: nineteen failed the comparison
  at once (the smallest negative index, the immutable root's span, `/=`
  on an int place, the map loop's span, the int loop's help, the loop
  name after an error, `if let` on an error, the pattern's kind, `[]`
  taking the expected type, tuples taking it, `none` against an error
  type, string indexing, a function's help on a field, strings changed
  in place, map keys checked, array elements checked, `copy` in the
  string methods, and an index from the end lost in an expression and
  in a place). One survived until the corpus gained a `mut` array
  changed only through an index. The other survived because the code
  it changed was redundant: a guard that a tuple part's name is all
  digits before reading it as a number, which refuses nothing that
  reading it does not; it was removed, matching Rust's
  `parse::<usize>()`. All were reverted.
- Time, the 559 files in one process: Rust 102 ms, Fastc 57 ms.

**Found along the way:** `(x, y) = f()` couldn't assign to names
already declared `mut`, so the port bound new names and copied them.
[ADR 0102](0102-tuple-assignment.md) closed the gap, and `bodies.fc`
now writes `(x, y) = operands(…)`.

**Third step.** Building records and variants (record.rs's
`construct`, `bare_ctor` and `with_fields`): positional construction
with trailing defaults, named fields, shorthand (`Point(x:, y:)`), a
spread of the same type (`Point(...p, y: 1)`) or of another record
type (ADR 0060: its fields by name, made once in a hidden `_spread`
local), defaults from the hidden functions of `defaults.rs`, a variant
with no fields named bare (`Dot`), and `value with (field: v)`, each
with its refusals: mixing positional and named fields, the wrong
count, a missing, unknown or repeated field, `...` not first, `...` of
a variant or of another type, a field of the spread's type that
doesn't fit, `Dot(…)`, `Circle` without its fields, and `with` on
anything but a record. The skip rule no longer skips these; it still
skips a generic type's constructors (`generic`, SH4c's, as the
binding of type arguments is), `Type.Variant` and `m.Circle(…)`
(`qualified`, with modules), and a name the function binds or a sum
type's own name (`ctor`). `fits` in the port is `generic::unify` for a
pattern without type parameters (the same type, or a plain value where
an optional is taken).

- The corpus gained `records.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 596 files (279 skipped), 292 functions checked and 595
  skipped, 381 diagnostics, identical on the first run (from 277
  functions checked).
- Twelve changes, each made alone, all failed the comparison: defaults
  left out of named construction; `...` allowed second; an `int`
  field not fitting an `int?` one through a spread; the plural of
  "missing fields" swapped; a repeated field allowed in `with`; a bare
  variant given tag 0; a field taken from another type's spread not
  marked given; positional construction ignoring defaults (written
  first so that it didn't compile, which proves nothing, and then
  rewritten); a positional field checked without its expected type;
  and the hidden `_spread` local left in scope, which survived until
  the corpus named `_spread` afterwards. All were reverted.
- Time, the 596 files in one process: Rust 98 ms, Fastc 56 ms. **These
  two numbers measure different work**, here and in the earlier
  steps: the Rust dump runs the checker's rounds over every function of
  each file, the 595 skipped ones included, and prints only those the
  port checks, while the port checks only those 292. They show the
  harness's cost, not that the port checks faster than Rust; a fair
  comparison needs both sides to check the same functions, which they
  will once SH4 covers every construct.

**Fourth step.** `match` and patterns (matching.rs): every pattern
form (`_`, names, integers and integer ranges, bytes and byte ranges,
bools, strings, `none`, a present value on a `T?`, variants and records
by field name, by shorthand and by position, nested patterns, `|` and
tuples) with each refusal: a name already declared, a pattern of the
wrong type, an integer that doesn't fit a fixed width, an empty range,
`none` on a type that can't be `none`, `|` naming values, a tuple of
the wrong length, an unknown variant (with a near name or the variant
list), a variant of another type, an unknown or repeated field, fields
by name and by position mixed, the wrong count by position and a
field's name in another field's place. Guards; one type for every arm,
or the expected `T?`; a `match` as a value, as a statement, with block
arms that give their last line (ADR 0075) or leave, and refused when
bound with no value. Both checks built on usefulness (Maranget):
an arm that can never match and the values a `match` misses, each
with its help, skipped once a pattern has an error. The port's names
declared after a pattern error (`declare_as_error`) now follow every
pattern form, loops included. The skip rule walks a `match` (its
value, then each arm's guard and body) instead of skipping it.

Inside an arm, the skip rule counts the names its pattern binds, and
those its block's statements bind, among the function's bound names,
on both sides, so calling a function value taken out of a record
(`Handler(run:) => run(1)`) is skipped as `call-local`, as other local
calls are.

Not ported: the help for a std variant's old name (qualified.rs's
`renamed_variant`, `Other` for std.sql's `Engine`), which applies only
to a type from a std module; SH4 skips every file that imports one, so
no checked function can reach it. It comes with SH4e's modules.

- The corpus gained `matching.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 601 files (280 skipped), 342 functions checked and 581
  skipped, 448 diagnostics, identical (from 292 functions checked);
  after merging main (a new golden file): 602 files (281 skipped), 342
  checked and 582 skipped, 448 diagnostics, identical.
  The repository was identical on its first run; the corpus found two
  real differences, both fixed in the port: the help for an unused
  name bound by a field (`leave `r` out of the pattern …`, which
  needs the local to remember its field) and the refusal of a `match`
  bound to a name when a block arm gives no value.
- Twenty changes, each made alone, all failed the comparison in the
  end: unreachable arms not reported; guarded arms counted as covering;
  the two ordinals of a field in another's place swapped; empty
  `a..a` ranges allowed; a variant's fields specialised into the wrong
  column; absent and partly handled constructors swapped; `T?` given no
  constructors; a pattern name shadowing a local allowed; `|` allowed to
  name values; the field help of an unused field name lost; a statement
  `match` taken as a value; names declared after a pattern error
  reported unused; a tuple pattern's length unchecked (the port then
  crashed); the `match` binding message lost; and, in the skip rule,
  pattern names and shorthand field names not counted as bound. Three
  survived until the corpus gained a case each: a block arm ending in
  `continue` (a `match` in a loop), a `match` expected to give nothing
  but not a statement (a function whose body is a `match`), and a
  plain pattern name called as a function. Two were first written so
  that they didn't compile (an unused variable), which proves nothing,
  and were rewritten: patterns with errors still checked for
  usefulness, and integers not checked against a fixed width. All were
  reverted.
- Time, the 601 files in one process: Rust 104 ms, Fastc 61 ms,
  measuring different work as the third step explains.

**Fifth step.** Unpacking (unpack.rs) and tuple assignment
(tuple_assign.rs, ADR 0102): `(a, b) = value` and `mut (a, b) = value`
with nesting and `_`, held in a hidden local and read part by part;
`for` with a tuple pattern over an array and over a map's pairs (`for
(k, v) in m`, as `pairs()`); and `(a, xs[i], p.f, m[k]) = …` assigning
existing variables and places, the places' operands held first, then
each written-out part, then the assignments, left to right. Each
refusal: a name twice, a name already declared (with the `mut` help),
a value that gives nothing, a tuple of the wrong length or a value that
isn't a tuple, an immutable variable or place, a part that doesn't fit
its target, a loop over a range with a tuple, a pattern that might not
match, and a map loop with a pattern that isn't a pair. `set_target`
and `place_target` are now functions of their own, as in stmt.rs; the
skip rule counts names unpacked, assigned and bound by loop patterns
among a function's bound names, and walks these statements instead of
skipping them (`.enumerate()` and `rows` loops stay skipped, as a
method call and a failing call).

- The corpus gained `unpacking.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 606 files (281 skipped), 351 functions checked and 585
  skipped, 487 diagnostics, identical on the first run (from 344
  functions checked).
- Twenty changes, each made alone, all failed the comparison in the
  end: a name twice allowed; the two already-declared helps swapped;
  `mut (…)` names declared immutable; a longer tuple accepted; a part's
  path not followed; existing names declared instead of assigned; the
  hidden local put in scope; a map's pairs not made; unpacked loop names
  given the variable kind; a range loop's tuple allowed; index operands
  not held; integer operands held; parts numbered from 0; a written-out
  tuple not split; a `_` part held; names after an error left
  undeclared; and, in the skip rule, unpacked and assigned names not
  counted as bound. Four survived until the corpus gained a case each:
  the fit message of a place in a tuple assignment and the value of an
  assignment to an immutable variable's field, and the two skip-rule
  changes, which first shared a function with a plain binding that
  skipped it anyway. The value case was a real difference the port had
  carried since the second step, never covered: the port didn't check
  the value when the variable was immutable, and Rust does. Moving the
  check into `place_target` fixed it. All were reverted.
- Time, the 606 files in one process: Rust 101 ms, Fastc 53 ms,
  measuring different work as the third step explains.

**Sixth step.** Map literals (map.rs's `map_literal`: `{k: v, …}`, `{}`
taking the expected type, keys and values typed by the first entry or
the expected type, every key type checked by decls.fc's `map_key`, a
repeated constant key refused, including tuple keys), slices of strings
and arrays (`s[a..b]`, `s[a..]`, `xs[..b]`, as `Text(Slice)`,
`Text(SliceFrom)`, `ArraySlice` and `ArraySliceFrom`; negative
literal bounds, bounds that aren't ints and values that can't be sliced
refused) and a range used as a value, refused without checking its
bounds. The skip rule walks map literals and slices; a range used as a
value walks nothing, as Rust checks nothing in it. That finishes SH4b's
constructs: what functions still skip (method calls, calls of the
program's functions, failure, generics, lambdas, regions, and `panic`
messages with holes, `assert` reports included, whose holes take the
`Log` checks of log calls) belongs to SH4c, SH4d and SH4f.

- The corpus gained `maps.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 608 files (282 skipped), 363 functions checked and 581
  skipped, 511 diagnostics, identical on the first run (from 351
  functions checked).
- Eighteen changes, each made alone, all failed the comparison in the
  end: `{}` ignoring its expected type; key types unchecked; a value
  giving nothing allowed; repeated keys allowed; string keys compared by
  their table entry; tuple keys never equal; key and value types
  swapped; `s[a..]` given the two-bound builtin; an array slice typed
  `str`; negative bounds allowed; the two negative-bound helps swapped;
  bounds not checked as ints (first written so that it didn't compile,
  then rewritten); slicing an error reported; the range refusal's span;
  and, in the skip rule, map entries and slice bounds not walked. Two
  survived until the corpus gained a case each: a first key that
  doesn't fit an expected key type, and a later value that needs the
  value type (`[]`). All were reverted.
- Time, the 608 files in one process: Rust 101 ms, Fastc 61 ms,
  measuring different work as the third step explains.

### 9. SH4c, first step: calls of the program's own functions

`call` in bodies.fc now checks a call of one of the program's
functions that is declared once and has no type parameters, `fails` or
function types (slice.fc's `is_plain`, and `plain` in the Rust dump's
names), as args.rs's `call_resolved` does: arguments by position and by
name (ADR 0055), each checked against its parameter's type, parameter
defaults called through their hidden functions, reordered named
arguments bound first to `_argument` locals that no source name reaches
(HIR `Inline`, a `mut` argument left in place), and `check_mut_args`
for `mut` parameters (ADR 0073). Every refusal is ported: too many or
too few arguments, a name given twice, an unknown parameter name (with
the nearest name, or the list), the parameters still needed, an
argument by position after a named one, `...` outside a record, labels
on the builtins, an argument that isn't a `mut` variable, isn't `mut`,
or is read by another argument that may share its storage. The
arguments of a refused call are still checked.

The dumps print `Inline` as `inline LOCAL=VALUE … BODY`, on both sides;
the port's `XInline` now holds `XBind` kids, which `with`'s spread of
another type also uses. The skip rule no longer has a `named` reason:
labels and `...` are checked wherever they appear. A call of a function
that isn't plain keeps the reason `call`: overloads, generic functions,
failing ones and function types come with SH4c's later steps and SH4d.

- The corpus gained `calls.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 613 files (286 skipped), 462 functions checked and 501
  skipped, 595 diagnostics, identical; 445 functions checked on the
  first run (from 363), before the corpus file.
- Thirty-two changes, each made alone, all failed the comparison in the
  end. In the checker: labels allowed on the builtins; `...` taken for a
  label; an argument by position after a named one allowed; the two
  refusal helps swapped; the label's span not used; the arguments of a
  refusal by position, of a refused count and of an unknown function's
  labels not checked; too many arguments allowed; the singular
  `argument`; a name given twice allowed; no nearest name; defaults
  ignored, and ignored in the message; arguments checked without their
  parameter's type; a named argument described by position; reordering
  never noticed; a `mut` argument bound first; the bound local left in
  scope; the default's function not called; the `mut` checks off; a
  value that isn't a variable, or isn't `mut`, allowed; a scalar
  counted as sharing; sharing looked for only at the top; the call
  given the wrong type. In the skip rule: type parameters, `fails`, a
  function result and function parameters each ignored; the plain list
  unused; a name declared twice counted as plain. Seven survived until
  the corpus gained a case each (one of them had first been written so
  that it changed nothing, then rewritten; another first didn't
  compile, then was rewritten). All were reverted.
- Time, the 613 files in one process: Rust 154 ms, Fastc 75 ms,
  measuring different work as the third step explains.

### 10. SH4c, second step: method calls

`method` in bodies.fc ports call.rs's `method` for every method name
but those slice.fc's `later_method` leaves to later steps (the lambda
methods `all`, `any`, `filter`, `find`, `map`, `reduce` and `sort_by`;
`copy`, which regions need; `to_str`, which fails; `through`, for
guards; std.bytes' reads and writes) and the names of fields that may
hold a function (of function type, in a record or a variant, or of a
type parameter), which `r.name(…)` calls. A method's name says nothing
about its receiver's type, so a name that is ported is ported for every
receiver, in call.rs's order:

- `push`, `pop`, `append`, `truncate` and `remove` on a place, with
  `changeable`'s refusals; on a value that isn't a variable, "changes
  its array, so it needs a variable";
- a receiver of the type a call returns (`[0].repeat(n)`, a function
  returning its first parameter's type);
- `to` and `wrap` (the type named, as decls.fc's new `type_named`
  resolves it); a map's reads; `take`, `repeat` and `contains` on
  arrays (with expr.rs's `eq_refusal`); `min` and `max`; text.rs's
  whole table, `join` included; call.rs's `simple_method`s;
- a function of the program called by its first argument (UFCS):
  `call_resolved` now takes the receiver, with its own count message,
  "the value before the dot" and parameter list;
- otherwise "has no method", with every help: map.rs's `map_help`, the
  misspellings, `.flatten()` for an array of arrays, the nearest name,
  or the list of the receiver's methods and the program's functions
  that take it. That list needs generic.rs's `unify` with bindings,
  now in bodies.fc, as a generic function of the program taking `[T]`
  first works on any array.

`for (i, x) in xs.enumerate()` walks the array by index, as
unpack.rs's `for_enumerate` does (an `items` local, the index and the
element's `let`s). Two gaps of the port surfaced and were fixed at
their cause: a parenthesized float literal, `(2.9)`, whose span takes
in its parentheses, was read as 0; and a comparison with `none` lacked
expr.rs's refusal. The dumps print `Push`, `Append`, `Pop`,
`Truncate` and `Remove` as selfhost.rs did already, and every builtin
by its `Debug` name from one list, `builtin_names`.

- The corpus gained `methods.fc` and `method_skips.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 620 files (287 skipped), 653 functions checked and 361
  skipped, 767 diagnostics, identical; 628 functions checked on the
  first run that compiled (from 472), before the corpus files.
- Fifty-eight changes to the checker, each made alone: fifty-six failed
  the comparison in the end, and two change nothing a program can show
  (a hidden default function in the "has no method" list, which takes
  no parameters and so never takes a receiver; and the early return for
  `.enumerate()` on an error, after which the loop's own check of the
  error gives the same result). Eleven survived until the corpus gained
  a case (one had first been written so that it didn't compile, another
  so that its pattern matched nothing). Nine changes to the skip rule
  all failed it; five of them needed `method_skips.fc`. All were
  reverted.
- Time, the 620 files in one process: Rust 111 ms, Fastc 88 ms,
  measuring different work as the third step explains.

### 11. SH4c, third step: lambdas

The array methods taking a function (lambda.rs's `EACH_METHODS`:
`map`, `filter`, `reduce`, `any`, `all`, `find` and `sort_by`) are
checked as lambda.rs's `each` does, with every refusal: the count of
arguments, `reduce`'s starting value first, the parameters a lambda
must have, its result fitted to `bool` or to the starting value's type,
`.map()` without a value, `.sort_by()` with a key `<` can't compare.
Their function is a lambda, whose parameters are declared in a scope
of their own ("is already declared" for a name in use); an argument
naming `it` (`implicit_it`, with "`it` already names an outer lambda's
value" and "takes a function, not …"); or a function of the program by
name (`named_fn`: `p => f(p)` over hidden `arg` locals, refused for a
`mut` parameter or another type). A lambda's body sees no loop around
it, and a local from outside it is captured: `push` and the others,
`.remove()` and a `mut` argument refuse to change one. A function's
name elsewhere is a value (`named_fn_value`, HIR `MakeFn`), and a
lambda where no function type is expected is refused ("can't tell this
lambda's type", "expected …, found a lambda").

The skip rule takes, as an argument of a method of those names, a
lambda (its parameters bound in its body), the name of a function whose
calls are checked, or any other expression (which binds `it`); a lambda
or a function's name anywhere else still skips the function. So no
function value reaches a checked function's code but as such an
argument, and lambda.rs's paths for values of function type
(`hoist`, `call_through`, specialized parameters, `make_fn`'s
lambdas, `widen_fn`) come with function types in SH4c's later steps.
selfhost.rs prints `each OP ARR [START] fn(PARAMS) BODY` and
`make-fn fn(PARAMS) BODY`.

- The corpus gained `lambdas.fc` and `lambda_skips.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 625 files (287 skipped), 728 functions checked and 323
  skipped, 821 diagnostics, identical (722 checked on the first build
  that compiled, before the corpus grew); functions skipped for a
  method fell from 80 to 11, and for a lambda to 12.
- Forty-eight changes to the checker, each made alone, all failed the
  comparison in the end. Eleven survived until the corpus gained a case
  (one had first been aimed at an identical line elsewhere in the file).
  Nine changes to the skip rule all failed it; one had first been
  written so that it didn't compile, and one needed `lambda_skips.fc`'s
  receivers. All were reverted.
- Time, the 625 files in one process: Rust 122 ms, Fastc 76 ms,
  measuring different work as the third step explains.

### 12. SH4d, first step: declared failure

SH4d's first step comes before SH4c's last ones, as nothing in it needs
generics or function types. A function declaring its errors, `-> T
fails E | F`, is checked, and so are its calls, which `call_ty` gives
the type `T fails E | F`: only `?` and `catch` take one, and `expr`
refuses it anywhere else ("this can fail, so its result must be
handled"). fail.rs is ported for such a set: `allow_error` ("can't fail
with …", with the set it would need, or "doesn't fail, so it can't pass
on …"); `fail` (a record, a sum type or a caught union, member by
member); a function's `return` or last line raising a record or sum
type other than its result, and a function giving nothing whose last
line may raise; `?` on a call and on an optional (with both helps for a
function that doesn't return one); and `catch` in all its forms, a
fallback value, `e =>`, a jump (`return`, `fail`, `break`,
`continue`), `panic(…)` or a `match` whose arms all leave, and a block
that leaves, gives nothing, is a statement or ends with the value, with
every refusal (the block without a value, a `match` handler of block
arms giving nothing, `catch Item(…).name`, the name of an error `none`
doesn't carry, and the help when `catch e {` in a condition makes `e`
the fallback). A caught union is matched by its members (matching.rs's
`HPat::Member`, with exhaustiveness and "isn't one of these errors"). A
lambda can't leave by `?`, `fail` or `return` (the last, reachable since
SH4c's third step through a `match` block arm, was a gap of the port);
a failing function passed to an array method is refused, and one used
as a value is a failing function type over `try`.

An inferred `fails` still skips its function, and a call of it its
caller (it isn't "plain"): its set grows in rounds over every body, the
skipped ones included, which the port doesn't check (until §17).
selfhost.rs
prints `try`, `catch VALUE BIND HANDLER` and `member K PAT`.

- The corpus gained `failure.fc`, `failure_skips.fc` and
  `raw/tab_brace.fc`, which `fastc fmt` would rewrite: it holds the tab
  between `catch x` and `{` in a condition, so it is left unformatted
  in a directory of its own.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 628 files (287 skipped), 907 functions checked and 180
  skipped, 889 diagnostics, identical (880 checked and 841 diagnostics
  before the corpus grew); functions skipped for `fails` fell from 120
  to 7, and none is skipped any more for `catch`, `?` or `fail`.
- Sixty changes to the checker, each made alone, all failed the
  comparison in the end. Fifteen survived until the corpus gained a
  case, one of them twice (a block handler giving nothing outside a
  statement), and eight had first been written so that they didn't
  compile. Eleven changes to the skip rule all failed it; one needed
  the name of an error to end with its handler. All were reverted.
- Time, the 628 files in one process: Rust 102 ms, Fastc 84 ms,
  measuring different work as the third step explains.
- A name of a function used as a value is a reason to skip even where
  a local of that name shadows it (both sides); this only skips more.

### 13. SH4c, fourth step: function types

A function type in a signature or a `let` no longer skips its function,
nor does a call of a function with one, a call of a local, a lambda
anywhere, or the name of a function whose calls are checked used as a
value. lambda.rs's paths for values of function type are ported:

- A parameter of a function type that doesn't fail is specialized at
  each call (ADR 0007): `arg_for` gives it a lambda (`XLambdaArg`),
  `it`, a function's name, or a parameter of the caller passed on
  unchanged, and `call_param` calls it (`XCallParam`). Reordered named
  arguments leave function arguments in place.
- Anywhere else a function type is a value (ADR 0008): `make_fn` makes
  one where a function type is expected (in a `let`, a field, an
  argument, an element or a returned value), from a lambda, a
  function's name or a specialized parameter; `call_value` calls a
  local or a field holding one (`XCallFn`, `r.handler(req)` after
  the builtin methods and before UFCS). A value given for a specialized
  parameter is called through (`call_through`); one computed by an
  expression is computed once before it (`hoist`, bound by `expr_any`
  in an `XInline`); one failing with fewer errors than expected is
  widened (`widen_fn`, ADR 0054).
- A lambda of a failing function type may use `?` and `fail`, its
  errors limited to those its type lists ("this lambda can't fail with
  …"), and `?` on an optional can't leave a lambda.
- `named_fn` refuses a function taking a function ("can't be passed as
  one").

lambda.rs's `open_lambda`, whose errors decide a type parameter, and
fields of a type parameter, which may hold a function, wait for
generics. selfhost.rs prints `lambda fn(PARAMS) BODY`, `call-param F
ARGS` and `call-fn F ARGS`.

- The corpus gained `fn_types.fc`.

**Evidence (2026-12-15, the same container; informal):**

- Parity: 629 files (287 skipped), 991 functions checked and 121
  skipped, 961 diagnostics, identical (966 checked and 925 diagnostics
  before the corpus grew, after one fix: `each` takes a parameter
  passed on through `as_lambda`); no function is skipped any more for a
  function type, a lambda or a call of a local, those skipped for a
  method fell from 19 to 11, and those for a function's name as a value
  from 13 to 4.
- Fifty-three changes to the checker, each made alone: fifty failed the
  comparison in the end, thirteen of them only once the corpus gained a
  case, and two had first been written so that they didn't compile.
  Three survive, and are equivalent: the "found a lambda" refusal's
  guard against a function type, and the errors of an `it` lambda, are
  unreachable (`make_fn` takes every lambda a function type is expected
  for, and `implicit_it` never gets a failing result), and marking a
  parameter used changes nothing reported. Six changes to the skip rule
  all failed it. All were reverted.
- Time, the 629 files in one process: Rust 123 ms, Fastc 87 ms,
  measuring different work as the third step explains.

### 14. SH4c, fifth step: generic types and generic function bodies

A function with type parameters no longer skips itself, nor does
building a value of a generic type. The body of a generic function is
checked with its type parameters in scope, so their constraints decide
what it may do (`==` needs `Eq`, `<` `Ordered`, a hole `Show`, a key
`Hash`), as lib.rs does. record.rs's generic construction is ported:

- `expected_args` takes the type arguments the expected type gives;
  `check_order` checks `[]`, `{}`, `none` and constructors' names last;
  `field_value` lets a field whose type mentions an unknown type
  parameter say what it is ("the fields that share a type parameter
  must have the same type"); a spread is checked against the type once
  every argument is known, and a record of another type's fields bind
  them too.
- `constructed_ty` refuses a type argument still unknown ("can't tell
  what `T` is in this `Box`") or one missing a constraint ("`Keyed`
  needs `K` to be Hash, and float isn't"), for constructors with
  fields and for bare ones like `Nothing1`.
- A generic field default calls its copy for the type arguments
  (args.rs's `field_default`), numbered as generic.rs's `Instances`
  numbers them. Functions the dump skips reserve copies too, so both
  dumps print a copy as what it copies, `call inst fnD<ARGS>`, not by
  number.
- The port's `unify` gave no binding for a value already refused, so
  a second "can't tell what `T` is" followed; it now binds the unknown
  parameters to an error, as generic.rs's does.

The skip rule loses its `generic` reason on both sides. Calls of
generic functions (args.rs's bindings, `instance_for`, open error sets)
keep the reason `call`, for the next step.

- The corpus gained `generics.fc`.

**Evidence (2026-12-16, the same container; informal):**

- Parity: 642 files (289 skipped), 1112 functions checked and 64
  skipped, 1012 diagnostics, identical (1087 checked with generic
  bodies alone, 1093 with generic types, before the corpus grew, after
  one fix: the `unify` above); no function is skipped any more for
  type parameters or a generic constructor.
- Thirty-two changes to the checker, each made alone: thirty-one failed
  the comparison in the end, ten of them only once the corpus gained a
  case, and five had first been written so that they didn't compile.
  One survives, and is equivalent for the dumps: reserving a new copy
  for each generic default called, instead of reusing one, prints the
  same, as copies print by what they copy. Two changes to the skip rule,
  skipping generic functions or a generic type's constructor again on
  the Rust side, both failed it. All were reverted.
- Time, the 642 files in one process: Rust 112 ms, Fastc 78 ms,
  measuring different work as the third step explains.

### 15. SH4c, sixth step: calls of generic functions

The first step of ADR 0112's R1. A call of a generic function, by name
or by UFCS, binds its type parameters as args.rs's `call_resolved`
does: the receiver first, then the arguments in `check_order`, then
the type the call is expected to have (`bind_expected`, where `catch`
expects `T?`), tried once, when an argument can't say what its
parameter is. `lambda_binding` lets a lambda's body say what a result
type parameter is (`key: fn(T) -> K`); `instance_for` refuses a type
parameter nothing says ("can't tell what `T` is in this call to
`twice`", "say what `empty` produces", "say which type `T` is in this
call to `unused`") or one missing a constraint, and the call runs the
copy for its type arguments, printed as `call inst fnD<ARGS>`. A
generic function's name as a value is refused, as lambda.rs's
`refuse_fn_value` does.

The skip rule's `is_plain` no longer asks for no type parameters; it
asks, on both sides, that no parameter takes an open error set
(`f: fn() -> T fails E` with `E` a type parameter), whose arguments
add their errors to the set (SH4d's later steps). Overloaded functions
keep the reason `call`, for the next step.

Two gaps in the Rust checker were found and closed in the same batch:

- A default of a generic function's parameter whose type names a type
  parameter (`fill: [T] = []`) was refused ("unknown type `T`"):
  defaults.rs gave a function's hidden default functions no type
  parameters, though it gave a generic type's field defaults the
  type's. They now take the function's, and a call that leaves the
  argument out runs the default's copy for its type arguments, as
  field defaults do (args.rs, and decls.fc and bodies.fc in the port).
  `tests/golden/generic_defaults.fc` runs it.
- An argument that disagreed with its type parameter was reported up
  to three times (`twice(5)`: "argument 1 of `twice` is int, but it
  must be (T, T)", then "expected (T, T), found int", then "can't tell
  what `T` is"). The call is refused at the first, so it is now said
  once, and its help, "the arguments that share a type parameter must
  have the same type", is given only when the value fits the parameter
  alone, so that what it disagrees with is another argument.

One port bug was found by the corpus: `name(t, subst(t, …))` named the
type with the table as it was before `subst` interned the type it
returned (the call reads `t` first; value semantics give it the table
from before), and panicked on an index one past the end. Rust's `subst`
interns nothing. The port computes the type first.

- The corpus gained `generic_calls.fc`; `lambda_skips.fc`'s generic
  name is now refused on both sides.

**Evidence (2026-12-18, the same container; informal):**

- Parity: 661 files (294 skipped), 1186 functions checked and 60
  skipped, 1049 diagnostics, identical; all nine self-host scripts
  identical.
- Thirty-eight changes to the port, each made alone: thirty-seven
  failed the comparison, fifteen of them only once the corpus gained a
  case (most first had an expected type that bound the parameters
  before the path changed), and three had first been written so that
  they didn't apply or compile. One survives and can't be reached yet:
  the refusal of a block given to a type parameter needs `std.memory`,
  and both dumps skip files with imports. Two changes to the skip rule,
  dropping the open error set test on either side, both failed it. All
  were reverted.

### 16. SH4c, seventh step: calls of functions sharing a name

R1's second step. A call of a name several functions share (ADR 0058
section 4a) is checked as overload.rs's `call_overloaded` does: its
first argument, checked first and with no expected type, chooses the
function whose first parameter has its kind of type (`pick`, by
types.fc's `head`), and is made to fit it, or for a generic one must
unify with it (`chosen`); with every argument by name, the function
whose first parameter is named is the one called. A method call takes
the first function of the name that takes its receiver. A shared name
as a function value is refused ("`area` is a function for each of
Circle and Square, so it can't be one function value"), and so is a
type none of them takes ("no `area` takes int").

The skip rule's `plain` no longer asks that a name be declared once:
on both sides, a name is plain when every function of that name is.
Only calls of functions taking an open error set are still skipped
for being calls (SH4d's later steps).

Three misleading Rust messages were found and corrected in both
compilers. A call of a shared name handed its first argument on as if
it were a method call's receiver, so `area(c, 2.0)` said "`area` takes
0 arguments after the receiver, but 1 was given", `size(3, n: 4)` said
"`n` is the value before the dot", and an unknown label listed the
parameters without the first. args.rs's `Args` now carries `first`, the
receiver written as the first argument, and the messages count it:
"`area` takes 1 argument, but 2 were given", "`n` is given twice",
"its parameters are `n`, `by`". And when several functions call their
first parameter by the name given, the call no longer asks for the
first argument "by position or by name", which it was given: "`half`
needs its first argument by position: more than one `half` calls it
`x`". `tests/golden/err_overloads.fc` checks all four.

A port bug the shared names exposed: `param_default` looked a
default up as `__default_NAME__J`, but defaults.rs numbers the second
and later functions of a name `__default_NAME__NTH__J`, so a call
leaving out a later function's argument ran the first one's default.
It counts the functions of the name before it now; the corpus calls
such a default, which fails the comparison under the old lookup.

Two errors of the compiler build were printed twice once, while the
port refused a value read in a `mut` call's other argument; the same
refusals, made again in a copy of `compiler/`, printed once each with
both `check` and `build`, so it was not pursued.

- The corpus gained `overloads.fc`.

**Evidence (2026-12-18, the same container; informal):**

- Parity: 662 files (294 skipped), 1231 functions checked and 59
  skipped, 1078 diagnostics, identical; all nine self-host scripts
  identical.
- Twenty-nine changes to the port, each made alone (the last the old
  default lookup): twenty-eight failed the comparison, nine of them
  only once the corpus gained a case, and three had first been written so that they didn't compile.
  One was equivalent and dropped: `pick`'s test for a name not shared,
  which only shared names reach. Two changes to the skip rule, asking
  again that a name be declared once on either side, both failed it.
  All were reverted.

### 17. SH4d, second step: inferred error sets

A function written with a bare `fails` takes its error set from its
body. Rust checks the bodies in rounds (lib.rs `bodies`): each
`fail`, `?` or call that can fail with an error the set lacks adds it
(`allow_error` on an inferred signature) and marks the round as grown;
the next round truncates the diagnostics to those from before the
bodies and checks every body again with the larger sets, until a round
adds nothing. Instances found in one round are kept for the next. The
port does the same: `check_bodies` loops while `grew`, resetting the
diagnostics, the HIR nodes and the strings each round, and
`allow_error` writes the sorted set (`canonical_errors`) back into the
signature. So a function calling one declared later, a recursive
function and two that call each other all reach the sets Rust reaches,
and a declared `fails Bad` calling a later inferred function is
refused ("`declared` can't fail with Worse") only once the second
round has widened that function.

The skip rule no longer skips inferred functions. An inferred function
that is skipped for another reason has a set the dump can't know, so
it stops being plain, and so do the functions calling it; both dumps
recompute the names until no inferred function newly drops out (a
fixed point, in `bodies_dump.rs`'s `main` and `bodies_dump.fc`).

- The corpus gained `inferred.fc`: a chain of three inferred
  functions, one declared after its caller, sum variants, recursion,
  mutual recursion, one that never fails, `catch` and `match` over an
  inferred set, an inferred function as a `map` argument (its help
  lists `fails Bad | Worse`), and one skipped for a `region`, which
  takes its caller with it.

**Evidence (2026-12-18, the same container; informal):**

- Parity: 663 files (294 skipped), 1266 functions checked and 41
  skipped, 1082 diagnostics, identical; all nine self-host scripts
  identical.
- Six changes to the port, each made alone (no inference, an unsorted
  set, `grew` never set, one round, diagnostics not truncated, the
  bodies of an earlier round kept): all six failed the comparison,
  several only once the corpus gained a case. Three changes to the
  skip rule (no fixed point in either dump, the `fails` reason back in
  the port's): all three failed it. All were reverted.
- What still skips a function across the repository: method calls
  the port doesn't have yet (16), `panic` messages with holes (10),
  `region` (9), calls of skipped functions or of functions taking an
  open error set, next (5), explicit type arguments (1) and one
  constructor (1).

### 18. SH4d, third step: open error sets

A parameter `fn(…) -> T fails E`, `E` a type parameter of the
function, takes function values that each add their errors to `E`
(ADR 0058 slice 4). The port follows args.rs: such an argument, unless
it is a lambda whose parameter types aren't known yet, is checked with
no expected type, a lambda by `open_lambda`, whose body may fail with
any error (an `open` lambda set, which `allow_error` grows), and
unified with the parameter; `unify` now binds an error-set parameter
as generic.rs's `unify_errs` does, growing a binding already made, so
it takes `mut Types` to intern the set. Once every argument is
checked, each of these is widened to the whole set (`widen_fn`). The
skip rule no longer skips functions taking an open error set, so
nothing in SH4d is skipped any more.

Two refusals were poor in Rust, and both compilers changed:

- `check_order` checks lambdas after the other arguments (before `[]`,
  `{}`, `none` and constructor names), so `later(n => three(n)?, 4)`
  takes `S` from `4`; it was refused with "can't tell this lambda's
  type", as was `mapped(x => x * 2, xs)`. Golden
  `generic_lambda_order`.
- A lambda with the wrong number of parameters for an open error set
  says "argument 2 of `apply` takes a function of 1 parameter, but this
  one has 2", as for any function parameter (golden `err_error_sets`).

Rust's `open_lambda` added the errors of a body of failing type and
passed it on; `expr` refuses such a body first ("this can fail, so its
result must be handled"), so that code could not run, and both
compilers dropped it, with the sort `allow_error` already keeps.

- The corpus gained `open_errors.fc`: lambdas deciding the set, with
  `fail`, nested, written before the argument binding their parameter,
  or with nothing binding it; function values with fewer errors,
  none, a fixed member beside the parameter (`fails E | Denied`), two
  parameters in one set, a closed set in a generic parameter, a generic
  caller passing its own set on, and each refusal.

**Evidence (2026-12-18, the same container; informal):**

- Parity: 665 files (294 skipped), 1295 functions checked and 37
  skipped, 1100 diagnostics, identical; all nine self-host scripts
  identical.
- Nineteen changes to the port, each made alone: fifteen failed the
  comparison, two of them only once the corpus gained a case. One was
  equivalent (sorting the open set as it grows, which the end sorted
  again); three were the code found unreachable above, then removed.
  All were reverted.

### 19. SH4e design: module graphs

A file with an import or an export is checked as `fastc check` checks
it (`module_cli.rs`): as the root of its module graph, by
module_check.rs's `check_graph`, with one checker over every module and
each module's names switched in before its declarations and bodies are
read. 215 of the repository's files were skipped as `module`, about 70
of them importing no std module: `examples/modules`, the module
goldens and `compiler/`'s own sources.

**Loading.** Both dumps load a root's graph as the CLI does: the root is
the entry's folder (the repository has no `fastc.toml`, so no project
root or packages), std comes from `std/`, which the Rust compiler
embeds. The loaders are at parity (SH3c), so a graph that fails to load
prints `skip load`; its errors are the loader script's to compare.

**Skip rule.** Every module of the graph goes through the file rule
without its `module` reason; the first module, in graph order, with a
reason skips the graph with it (`skip builtin` for most std modules,
until SH4f). Symbol resolution (`module_symbols::resolve`, ported in
SH3c) and the type-name checks `check_graph` makes before collecting
stop at the first error, which the dump prints as the graph's only
diagnostic.

**One collector, two entries.** Rust's graph path collected types with
`collect_module_types`, which said less than `collect_types` for the
same errors ("a record needs at least one field" for "`T` has no
fields", no help for a field written twice, "type contains itself by
value" for "`T` contains itself, so it would be infinitely large",
"type `x` must start with an uppercase letter" for "type names start
with an uppercase letter"). The graph path now says what the single
file says, so the port's type collector serves both. `check_graph`'s
collection steps become a function (`collected_graph`) that
`check_graph` and the dump share, as `collected` is for one file.

**The port's state.** `C` and `B` held one source and one tree. They
gain one per module and a current module, switched as `check_graph`
switches its scopes (`fn_index`, `type_ids`, `ctors`, the qualified
`modules`); `FnDef` and `TypeDef` carry their module, and each
diagnostic its module, as Rust's `diagnostic_files` does. Function and
type numbers are the graph's (`ModuleIndices`): the prelude's type
first, then each module's types and functions in graph order.

**Output.** A graph prints `graph`, a `module I PATH` line per module,
then the declarations as for one file with graph-wide numbers, a
signature naming its module (`fn I M NAME …`), and each diagnostic its
module (`diag M START END …`), sorted by module, then start, as
`module_diagnostics` sorts them.

**Steps.** SH4e-1: graph-wide declarations (the decls dump). SH4e-2:
bodies over a graph: switching scopes per module, qualified names
(qualified.rs's `alias.f(…)`, `alias.Type`, `alias.Ctor`), the
exported functions a type's methods come from, and the refusals of
names a module doesn't export. std modules come with SH4f's `builtin`
marks and `extern` blocks, which nearly all of them use. (SH4e-2 was
split: qualified names and the refusals of unexported names became a
third step; section 21.)

### 20. SH4e, first step: declarations over module graphs

`compiler/check/graph.fc` is module_check.rs's `collected_graph`, the
steps up to the bodies: resolving the graph's symbols (SH3c's
`resolve`, with the loader's imports, groups expanded, in place of the
file's), numbering functions and types across the graph as
`ModuleIndices` does, each module's function, type and qualified scopes
(`visible_indices`, `module_scopes`), the checks of the type names each
module sees, `collect_module_types`, and the signatures and overload
groups with each module's scopes switched in. `check.decls` gained the
graph entry of its type collector (`type_table`, shared with the single
file's `collect_types`), qualified type names (`colors.Paint`) and
per-module diagnostics, deduplicated per module as Rust's `err` does.
`compiler/drivers/decls_dump.fc` loads a file with an import or an export as the
CLI does (`slice.fc`'s `load_graph`, from the entry's folder with the
CLI's limits) and prints it as section 19 says; it reads the std sources
from the files given after `--std`, which `self-host-decls.sh` passes
from `std/`, since Rust's are embedded.

Making the graph path say what one file says, as section 19 planned,
showed both paths wrong in places, fixed in Rust and the port together:

- A type parameter's error (an unknown constraint) in an imported
  module was reported in the importing file at an unrelated location:
  `collect_module_types` read every type's parameters in the last
  module's scope. Each type's are now read in its own module
  (`err_module_types`).
- One file accepted a function named like a constructor, which a call
  could never reach; a module graph refused it. Both refuse it now,
  at the function, with the graph's message (`err_ctor_function`). A
  case named like a type, two types sharing a case and a type named
  `InvalidUtf8` were "declared twice" in one file and specific in a
  graph; both now give the specific messages (types.rs's
  `lowercase_variant`, `case_clash` and `ctor_function`, shared by
  both paths), reported at the case in a type defined in the module.
- Two types defined in one module and sharing a case were told to
  import one of them as a module; that help now applies only when one
  was imported, and names the module as it is imported
  (`import modlib.flags`, not `import flags`; `err_module_case_clash`).
- The "did you mean" for an unknown type suggested every type of the
  graph, other modules' unimported ones included; it suggests only
  types in scope. For `alias.name` it suggested functions, types and
  constructors alike wherever written; it now suggests the kind wanted
  (qualified.rs's `Wanted`), and a function or case written as a type
  says so (`err_modules`).

Evidence:

- Parity: `self-host-decls.sh`, 692 files (258 skipped), identical
  types, signatures and 188 diagnostics, 62 module graphs among them:
  37 of the repository's (`examples/modules`, the module goldens and
  their `modlib`, and `compiler/` sources that import nothing outside
  their folder) and 25 of
  `tests/self-host/decls/graph`, a corpus of qualified and imported
  types, imported overloads, collection errors inside an imported
  module, resolve errors and each type-name refusal. 17 graphs print
  `skip load` on both sides: `compiler/`'s sources, whose imports
  resolve from `compiler/`, and the goldens of import errors, which
  the loader script compares.
- Mutations of `graph.fc`: 17 of 18 caught. The survivor maps an
  imported module's constructors wrongly; only bodies read them
  (`alias.Ctor(…)`), which SH4e's third step brings.
- The other self-host scripts and the single-file bodies are unchanged
  at parity.
- Time, the 692 files in one process, best of 5: Rust 879 ms, Fastc
  757 ms (informal; both load and resolve each graph per file).

### 21. SH4e, second step: bodies over module graphs

`compiler/check/bodies.fc`'s `check_graph_bodies` checks every function
of a graph that `collected_graph` (section 20) collected, in the
inferred-set rounds of section 17, switching in each function's module
as module_check.rs's `check_graph` does: its source, tree and line
table, and its function, type, constructor and qualified scopes
(`enter`). The Rust side moved its rounds loop into `graph_bodies`, so
that `check_graph` and the selfhost dump share it, and
`fastc_check::selfhost::graph_bodies` prints a graph's bodies in the
format of section 19: `fn M NAME …` or `fn M NAME skip R`, then the
diagnostics, with each module's skipped functions' left out.

What one file never needs, a graph does:

- **Defaults are found in the declaring module.** A parameter's or a
  field's default is a hidden function (`__default_scaled__1`) that
  args.rs's `link_defaults` looks up in its declaring module, so a
  call of an imported function or a construction of an imported type
  takes the default of that module, not a same-named one of the
  caller's. The port reads the callee's parameters in the callee's
  tree, counts same-named functions within its module, and looks the
  hidden function up there; `C.type_modules` gives each type's module.
- **A type's module gives its methods.** Each type's module's exported
  functions are its methods everywhere (lib.rs's `type_methods`, ADR
  0055 section 4), reached through arrays, optionals, maps and tuples
  (call.rs's `owning_modules`). The port has `C.type_methods` and
  `owning`, used where Rust uses them: method calls (refusing a method
  two modules own, and one the type's module and an import both name),
  the receiver hint of `returns_receiver`, `.sort()` on a place, the
  "has no method" list and the advice to flatten nested arrays.
  `returns_receiver` and `.sort()` now consider every function sharing
  the name, as Rust does, not only the first.

The skip rule (`slice.fc`) gains per-module names: a module's
functions, constructors and sum types are those in its scopes, and
`alias.x` (a field, a method or a call through a module imported
whole, unless a local of the same name hides it) is skipped as
`qualified`. A function with an inferred error set that is skipped
takes its name out of the plain names of every module, so its callers
elsewhere are skipped too. Qualified names (qualified.rs) are the third
step; std modules stay with SH4f, as section 19 says.

Evidence:

- Parity: `self-host-bodies.sh`, 762 files (293 skipped), 1,677
  functions checked (64 skipped), identical bodies and 1,201
  diagnostics. 86 graphs are checked, 338 of their functions
  (26 skipped, most of them for `qualified`) and 60 diagnostics:
  the repository's (`examples/modules`, the module goldens, `compiler/`
  sources importing within their folder) and 5 of
  `tests/self-host/bodies/graph`, a corpus of methods from a type's
  module, imported or not, through arrays, optionals and tuples;
  defaults of imported functions and types, with same-named ones in
  two modules; overloads, failure and inferred error sets across
  modules; the two conflict refusals; and a parameter named like a
  module alias.
- Mutations of `bodies.fc`, `graph.fc`, `slice.fc` and the dump:
  23 of 24 caught. The survivor prefers the visible function over the
  owned one when only one exists or both are the same, which can't
  differ: any other case is refused first.
- The declarations dump and the other self-host scripts are unchanged
  at parity.

### 22. SH4e, third step: qualified names

`bodies.fc` now checks the names a body reaches through a module
imported whole, as qualified.rs and call.rs do, whenever no local of
the alias's name hides it: `m.f(…)` calls the module's exported
function (`qualified_call`, through `call_overloaded` for a shared
name, shown as `m.f` in messages), `m.Circle(…)` builds one of its
types (`qualified_construct`, through `construct_of`, the single
file's `construct` given the type and case, so that two modules'
`Box`es stay apart and defaults come from the type's module), and
`m.Dot` is a fieldless case (`qualified_value`). Each refusal is
Rust's: a function, constructor or name the module doesn't export, with
the help of section 20's `not_exported_help` for the kind wanted, an
alias that isn't a module, a case that needs its fields, a function
used as a value, and a constructor written bare that only a module
imported whole exports (`ctor_elsewhere_help`).

The skip rule (`slice.fc` and `bodies_dump.rs`) no longer skips
`qualified` or `ctor`. `alias.f(…)` is skipped only as any call is:
`targs`, or `call` when `f` has an inferred error set the port skips.
The `ctor` reason, for a name bound like a constructor and a sum type's
name used as a value, turned out to be stale: both checkers resolve a
local before a constructor and refuse a sum type's name alike, so
dropping it changed no output, and the `sums` names went with it.

Two diagnostics were wrong for what qualified names reach, fixed in
Rust and the port together:

- `m.Dot(1)` was told to "write `Dot` without parentheses", though a
  bare `Dot` may not be in scope where `m.Dot` is written; it is now
  told to write `m.Dot` (`err_modules`).
- A sum type's name used as a value (`Mark.Dot`) said only "`Mark` is
  not defined"; its help now says that `Mark` is a type and names one of
  its cases (`err_case_type_value`).

Evidence:

- Parity: `self-host-bodies.sh`, 767 files (293 skipped), 1,726
  functions checked (47 skipped), identical bodies and 1,237
  diagnostics; 89 graphs, 383 of their functions checked (10 skipped,
  none for qualified names) and 91 diagnostics. No function in the
  repository is skipped as `qualified` or `ctor` any more; 47 remain,
  for `method` (std.bytes, `copy`, `to_str`, `through`), `panic-holes`,
  `region`, `call` and `targs`. The corpus gained
  `tests/self-host/bodies/graph/qualified.fc` (calls with overloads,
  names, defaults, generic and inferred-failing functions; two modules'
  types of one name; a local named like a module; every refusal) and
  `tests/self-host/bodies/ctor_fields.fc`.
- Mutations of `bodies.fc` and `slice.fc`: 23 of 25 caught. The two
  survivors can't change output: the fallback of `tag_of`, since a
  record's one case has its type's name, and the sum-type help reached
  by records, since a record's name is its constructor first.
- The other self-host scripts are unchanged at parity.

### 23. SH4f design, and its first step: `extern` blocks

SH4f ports the domain features: what the skip rule still keeps out of
the port, whole files at a time. Before it, 293 of the repository's
767 files were skipped: 119 for an `extern` block, 63 for syntax
errors (the parser goldens, compared by the parser and diagnostics
scripts), 45 for a type clause, 35 for a `builtin` mark, 20 that
don't load, 6 for an interface, 2 views, 2 databases and 1 module the
symbol pass refuses. Its steps go in the order that unlocks the most
files, each removing one reason from the skip rule on both sides:

1. `extern` blocks: handles, the C boundary types, C functions and
   constants, and calls to them (ADR 0042). Five std modules (io,
   fs, math, crypto, net) have nothing else to skip.
2. `builtin` marks: the std functions and types the checker knows by
   name (builtins.rs's `Known`), which the rest of std needs.
3. Type clauses: `sealed`, `opaque`, `literal`, `without`, `layout`,
   `table` and `json`.
4. Interfaces and their conformance.
5. Logs and the panic holes still skipped per function.
6. Regions, std.memory blocks and std.bytes methods.
7. JSON reading and writing, and `derive`.
8. Routes, guards and the API description.
9. SQL, databases, transactions and tables.
10. Views.

The functions still skipped one at a time (`method`, `panic-holes`,
`region`, `call`, `targs`) go with the step that ports what they use.

The first step ports extern_fn.rs. Collection (`decls.fc`) reads the
tree's `Extern` blocks: `collect_handles` registers each handle before
any type naming one is read (refusing a name declared twice, or a
representation that is neither a pointer nor an integer scalar), and
`collect_externs`, after the signatures, gives each C function and
constant its boundary types (`c_type`, with each of Rust's refusals:
`mut` only for a byte buffer, `out` only for a handle, `?` only on a
`cstr` or handle result, and Fastc's `int`, `float`, `str` and
buffers told what to write instead) and the libraries to link, sorted
and once each. A handle resolves as a type after the program's own
(`type_named`), drops, and is printed by its own name (`Types`'s
`handle_names`). In a graph, each module's handles are collected
before the graph's types and its C functions into a scope of its own
(`Scopes.externs`, switched in by `enter`): C functions are never
exported, but a handle's module's exported functions are its methods
(`handle_methods`, reached by `owning`).

Bodies (`bodies.fc`) check a C constant written as a name and a C
function called by position (`extern_call`, the new `XExternCall`):
a constant called, a wrong argument count (not counting `out`
parameters, whose handles come back after the result, in a tuple when
there are several), a named argument, and a `mut [byte]` argument that
isn't a `mut` local (`lent_buffer`). A handle has no equality, so
comparing values that hold one is refused, by `==` and by
`.contains()`, and a handle is no map key.

Both dumps print what collection made, after the overload groups:
`handle I NAME module=M repr=R int=B drop=F`, `extern I NAME[ const]
(KIND:C:TYPE, …) -> KIND:C:TYPE` (or `-`) and `links a,b`, and a body
prints a call as `extern-call I ARGS`.

Evidence:

- Parity: `self-host-decls.sh`, 772 files (259 skipped), identical
  types, signatures and 231 diagnostics, 112 graphs among them.
  `self-host-bodies.sh`, 772 files (259 skipped), 2,068 functions
  checked (81 skipped), identical bodies and 1,312 diagnostics; 112
  graphs (from 89: graphs importing std.io, std.fs, std.math,
  std.crypto and std.net now load), 655 of their functions checked
  (35 skipped) and 102 diagnostics. No file is
  skipped for `extern` any more; the repository's own files went from
  1,726 functions checked to 2,054. The corpus gained
  `tests/self-host/decls/externs.fc` (every boundary type and refusal,
  handles declared twice or holding a float, a builtin's name, a name
  declared twice, links repeated and out of order),
  `tests/self-host/decls/graph/handle_clash.fc` (a handle named like
  its module's type),
  `tests/self-host/bodies/externs.fc` (constants, `out` results, lent
  buffers, handle equality and keys, each call refusal) and
  `tests/self-host/bodies/graph/handles.fc` with `lib/conn.fc` (a
  handle's methods through optionals and arrays, two modules' handles
  of one name, and each module's C names its own).
- Mutations of `decls.fc`, `graph.fc` and `bodies.fc`: 45 of 45
  caught, 7 of them after the corpus grew for them (two modules'
  handles of one name, `out Db?`, a handle or a buffer as a constant's
  type, `[c_int?]`, a handle clashing with a type in a graph, and the
  arguments of a call with the wrong count).
- The other self-host scripts are unchanged at parity.

### 24. SH4f, second step: `builtin` marks

std declares what the compiler knows by marking it (ADR 0062 section
4): `builtin fn f(…) { … }` for a function std writes in Fastc,
`fn f(…) = builtin` for one the compiler writes, `builtin type` for a
type. builtins.rs resolves each mark to an identity through its
registry, and the port does the same (`resolve_builtins` in
`decls.fc`), after the externs in one file and after the overloads in a
graph, with each refusal: a mark outside std, one the registry doesn't
list (by std module, name and parameter count) or lists in the other
form, a type the registry doesn't know, and a registry entry a loaded
std module leaves unmarked. The registry itself is
`compiler/check/known.fc`, generated from builtins.rs and kept equal to
it, entry for entry and in order, by the test
`the_port_has_the_registry`. A body the compiler writes is a `panic`
saying so, as lib.rs makes it.

What a call of a known function means is the business of the step that
ports its domain, but std.json's calls come with this step, since
std.json is the one module marking functions that no later reason
skips:

- `scratch_mark()`, `scratch_push(x)` and `scratch_take(T, mark)`, the
  decoder's scratch stack (scratch.rs), are the builtins `ScratchMark`,
  `ScratchPush` and `ScratchTake`, with their refusals.
- `plain_end(s, at)` is the runtime's `Text(JsonPlainEnd)` unless its
  arguments are reordered.
- `encode` and the other writers fail only for a float, so a call
  writing a value that holds no float, nor a type parameter that may be
  one, is caught where it is made (derive.rs's `only_floats_fail`).

std.log's level functions are checked by log.rs, the fifth step's: in a
graph holding std.log, a call of `debug`, `info`, `warn` or `error` is
skipped as `call` (until section 27 ports them). Every other std module marking functions (std.http,
std.sql and its engines, std.memory, std.secret, std.uuid, std.action,
std.process through std.secret) is still skipped whole for its type
clauses, so the step that removes that reason (the third) must keep
their calls' checks out until it ports them or the step owning them
does.

The dumps print what marks resolved to, after the externs: `known I
IDENTITY` for each function and `known-type ID IDENTITY` for each
type. The registry's refusals only arise in a std module, which a
corpus can't add, so both dumps now take `--std FILE… --` (the Rust
one through `load_with_std`): `self-host-decls.sh` also compares
`tests/self-host/marks/registry.fc` with the fixture std of
`tests/self-host/marks/fixture_std` (a std.log and a std.secret that
disagree with the registry in each way it refuses), and
`self-host-bodies.sh` compares `tests/self-host/marks/scratch.fc` with
the shipped std, `tests/self-host/marks/json_calls.fc` appended to
std.json (each wrong call of the scratch stack).

Evidence:

- Parity: `self-host-decls.sh`, 781 files (246 skipped), identical
  types, signatures and 339 diagnostics; 11 more with the fixture std.
  `self-host-bodies.sh`, 781 files (246 skipped), 3,576 functions
  checked (104 skipped), identical bodies and 1,447 diagnostics; 9 more
  with the fixture std. No file is skipped for `builtin` any more:
  std.json (1,236 lines, 109 of its 110 functions) and std.log are
  checked, with every file importing only them. The corpus gained
  `tests/self-host/bodies/graph/json_calls.fc` (writers of values with
  and without floats, and of a type parameter),
  `tests/self-host/bodies/graph/logs.fc` (std.log's calls skipped, its
  functions checked; its calls are checked since section 27) and `tests/self-host/decls/builtin_marks.fc`
  (marks outside std, in a file without modules).
- Mutations: 37 of the port's branches mutated (marks read, the
  registry match on module, name and count, the form, the unmarked
  entries, types, the scratch stack, `PlainEnd`, the float-only
  writers, the `panic` body, the log rule, the dumps' lines); 36
  caught. The survivor takes the last matching entry instead of the
  first, which no registry can tell apart while none repeats, so
  `builtins.rs` now has a test that no entry repeats.
- The other self-host scripts are unchanged at parity.

### 25. SH4f, third step: type clauses

A type's clauses say what it gives up and what only its module may do
(ADR 0063, ADR 0068, ADR 0080 and ADR 0089). The port now reads them as
sealed.rs and json_options.rs do, with their messages and in their
order, in `decls.fc` (`declare_clauses`, after the builtin marks, in one
file and in a graph):

- `sealed` and `opaque` only on a record; the names `without(…)` lists;
  a `literal` type sealed, with a `str` field first and a default for
  every other field, and no type parameters.
- `json(…)`'s options: `omit_none`, `deny_unknown`, `case:`, `skip:`,
  `rename:`, `check:` (a function of the type's module, `fn f(value:
  T) -> str?`) and the field rules `visible:` and `writable:`, each
  naming a function of the module with its viewer type. Each field's
  key is worked out once (renamed, recased or skipped), as the JSON
  steps will read it.
- What a type gives up (`given_up`): its `without` bits; `Encode`,
  `Decode` and `Log` for an opaque type outside its module, unless std
  shows it; `Log` for a type with `visible:` rules; `Decode` for a sealed
  type without a `check:` outside its module. A bound a type parameter
  needs and a held type gives up gets sealed.rs's help naming the type
  and why (`missing_help`), for `Eq`, `Show`, the JSON halves and map
  keys.

In bodies (`bodies.fc`): building a sealed type, or looking into an
opaque one, outside its module (a constructor, `...`, `with`, a field
read or changed, a pattern with entries); std.sql's renamed `Other`
variant; a `Uuid` written as a string literal, read when compiling with
uuid_literal.rs's refusals; a `literal` type's text, refused with holes;
literal and `Secret` help where another type is expected; the viewer
checks of viewer.rs (a writer of a type with `visible:` rules needs its
viewer, of the type the rules take, and goes to the copy taking it; a
reader of one with `writable:` rules, likewise, and only for the body
itself); std.secret's `reveal`; std.http's task calls (task.rs); and
the literal checks of std.http's `cookie` (a `__Host-` cookie,
`partitioned` without `secure`). std's `Uuid` is shown and ordered, as
builtins.rs makes it, which SH4f's second step had missed.

`layout` and `table` stay skipped as `clause`: a record's bytes are the
sixth step's (with regions and std.memory), tables the ninth's. A graph
holding std.memory is skipped as `memory` until the sixth step, since
its `Block[T]` is a type of its own. std.http now loads, so functions
calling its route builders (`get` through `files`, `cors`,
`same_origin`, `through`, `flatten`, `mount`, `openapi` and `serve`) are
skipped as `call` in a graph holding std.http, as std.log's level
functions are, until the eighth step ports route.rs.

Porting it found a gap in the port's statements: an `if` whose `else`
is `if let` dropped that branch unchecked, since only an `If` node was
followed. It is followed now, with a corpus file
(`tests/self-host/bodies/else_if_let.fc`).

Merging ADR 0116 (constants, import aliases, typed lambda parameters
and patterns across modules) from main kept the port at parity: the
loader port's imports carry their aliases' spans, as module_decl.rs's
do, so the checker port binds an aliased name where Rust does; a
variant pattern falls back to the matched type's variants
(matching.rs's `pattern_ctor`); and an unknown name that is an imported
module's last segment gets the "imported as" help. Files declaring
constants are skipped as `constant`, and functions with typed lambda
parameters as `typed_lambda`, until the port reads them.

The dumps print what the clauses resolved to: `clauses ID` with
`sealed`, `opaque`, `literal` and the `without` bits for each type that
has one, and `json ID` with each field's key, the options and the
rules.

Evidence:

- Parity: `self-host-decls.sh`, 816 files (122 skipped: 66 syntax
  errors, 21 that don't load, 12 holding std.memory, 8 constants, 6
  interfaces, 3 views, 3 layouts, 2 databases, 1 module the symbol pass
  refuses), identical types, signatures and 507 diagnostics; 11 more
  with the fixture std. `self-host-bodies.sh`, 816 files (122 skipped),
  28,195 functions checked (2,322 skipped, for methods, calls, panic
  holes, type arguments, function values, SQL, transactions and
  regions), identical bodies and 1,747 diagnostics; 25 more with the
  fixture std, whose std.http now has `tests/self-host/marks/http_tasks.fc`
  appended (each wrong call of the task functions, which std.http keeps
  private), read through `tests/self-host/marks/http_graph.fc`. No file
  is skipped for `sealed`, `opaque`, `literal`, `without` or `json`, and
  every std module is checked, std.http, std.sql and its engines,
  std.uuid, std.secret and std.action among them. The corpus gained
  `tests/self-host/bodies/graph/clauses.fc` (with `lib/clauses.fc`:
  `Log` and `Decode` given up by opaque, ruled and held types, std's
  shown `Uuid`, `Other` matched on a type of the program),
  `tests/self-host/bodies/graph/uuid_secret.fc` (each refusal of a
  `Uuid` literal, a `Secret` where its value is expected),
  `tests/self-host/bodies/else_if_let.fc` and
  `tests/self-host/decls/literal_generic.fc`.
- Mutations: 50 of the port's branches mutated (what a type gives up
  and why, the traversal finding the type that gives it up, the
  clauses' refusals, the JSON options and keys, `Uuid` shown and
  ordered, building and looking refused, the renamed variant, the
  `else if let` fix, the viewer and reader checks, the task calls, the
  literal, `Uuid` and `Secret` help, `Uuid` text, `pattern_ctor`, the
  cookie checks, the "imported as" help, the route rule, the `json`
  skip and the dumps' lines). 16 survived the first run; each led to
  the corpus files above, and all 50 are caught. The mutation script
  now leaves `compiler/` out of what it compares: the dumps read the
  port's own sources too, so before, a mutation changed its own file's
  dump and counted as caught whatever it did.
- The other self-host scripts are unchanged at parity.

### 26. SH4f, fourth step: interfaces and operator constraints

Interfaces (ADR 0058, interface.rs) and the operator constraints the
compiler declares as interfaces (ADR 0120, operator.rs) are now in the
port, so no file is skipped for `interface` or `operator`.

In `decls.fc`:

- An interface's type is recorded as one (`type_iface`), has neither
  variants nor a constructor, and is refused where a value's type is
  needed. Its functions are read in its module's scope
  (`declare_interface`), with interface.rs's refusals: a function listed
  twice, a `fails` listing no error. The symbol table's `Def` says which
  types are interfaces, so a graph gives them no constructor either.
- A constraint naming an interface, or `Add`, `Sub`, `Mul`, `Div`, `Rem`
  or `Neg`, is kept on the type parameter, and two interfaces with a
  function of one name are refused. An operator's interface is declared
  when a constraint first names it, numbered as Rust numbers it:
  `usize::MAX - 8 + k` in Rust is `k - 9` in the port's 64-bit `int`,
  the same bits, which the dumps print unsigned.
- Conformance (`satisfies_all`): a type named with an interface-
  constrained argument in a declaration is checked once every function
  is known (`check_pending`, after the externs in one file and after the
  handle methods in a graph); one named in a body is checked where it
  is named, as main's interface.rs now does. A type satisfies an
  interface with the exported functions of its own module or those of
  the interface's module, with each of Rust's messages (two candidates,
  one not exported, one of another shape, none). An operator constraint
  is met by numbers that have the operator, or by the type's
  `fn add(T, T) -> T` (`find_operator`, which now lives here with
  `operator_problem`, so that both files use them); its function can't
  fail.
- `generic.rs`'s `unify` moved from `bodies.fc` to `types.fc`, which
  `decls.fc` imports, since finding an operator's function needs it.

In `bodies.fc`: `x.f(…)` on a type parameter calls its constraint's
function, through a copy for the type in place, with Rust's argument
checks and its hint when no constraint gives the method; `a + b` on one
constrained by `Add` does too. The port's list of copies records which
interface function a copy is for, and the dump prints it as Rust does,
`m{interface}.{function}<T>`. Generic calls and constructions check the
interfaces their type arguments need, after the bounds.

Merging main brought four checker changes that the port now has at
parity:

- std.par's calls (ADR 0117, par.rs): each work function is a lambda or
  a function's name, and a captured variable can't be changed or passed
  as `mut` inside a worker. What a worker may do is checked after
  specialization, outside SH4.
- Operators on records and sums across modules: the function is looked
  up in the type's module, and from elsewhere it must be exported.
- Qualified patterns (`shapes.Circle(r)`, matching.rs).
- std.json's `Refusal` result for `json(check: f)`. The registry copy
  (`known.fc`) gained std.par's functions, `read_refused`,
  `node_refused` and the `Refusal` type. The test keeping it equal to
  builtins.rs now reads each entry whatever the 100-column formatter
  does to its lines.

The decls dump prints `iface ID NAME module=M` with each function's
parameters, result and errors, and `impl IFACE.FN TYPE -> FUNCTION` for
each function a type satisfies one with.

Evidence:

- Parity, after merging main, whose website examples join the corpus:
  `self-host-decls.sh`, 1,178 files (160 skipped: 72 syntax errors, 23
  holding std.memory, 22 constants, 21 that don't load, 10 `layout` or
  `table` clauses, 6 views, 5 databases, 1 module the symbol pass
  refuses), identical types, signatures and 552 diagnostics; 11 more
  with the fixture std. `self-host-bodies.sh`, 1,178 files (160
  skipped), 40,264 functions checked (3,449 skipped, for methods,
  calls, panic holes, type arguments, function values, SQL, regions
  and transactions), identical bodies and 1,923 diagnostics; 25 more
  with the fixture std.
- Main's value-size limits (`slots.rs`), which its session ported to
  its own copy of `decls.fc` and `bodies.fc`, are merged into this
  port. Their refusal now runs in a graph's declarations too, after the
  check for types holding themselves, with each type's module. Rust's
  graph refusal of a type holding itself through a generic type said
  "type contains itself by value"; it now gives the one-file message,
  as the other graph messages do (`graph/self_held.fc`). std.par's
  `chunk:` on every map and `threads:` on every call are ported, with
  their refusals (`graph/par_threads.fc`), and `known.fc` has the new
  parameter counts.
- Mutations: 52 hand-written changes to the new code, 30 in `decls.fc`
  and 22 in `bodies.fc` (a function listed twice accepted, errors that
  fit any interface, a type's own module's private function ignored, a
  parameter after `self` not compared, an operator's function not
  recorded, an unsigned `-`, a positional `chunk`, a qualified
  pattern's suggestion dropped and others), are each caught by one of
  the two scripts. The corpus gained `interfaces_more.fc` and the
  graphs `conform.fc`, `patterns_more.fc` and `par_more.fc`, with
  their library modules, for the 19 that the goldens didn't catch.
- Writing the corpus found one evaluation-order slip in the port:
  `name(t, fail_of(t, …))` passed `t` before `fail_of` added the
  failing type to it, so `name` read a table one entry short. Fastc
  evaluates arguments left to right and passes values, so the first
  argument is the table as it was; the port now calls `fail_of` first.
  The checker accepts this shape, in which an argument reads a variable
  that a call nested in a later argument changes through `mut`; ADR
  0073's rule refuses it only between arguments of the same call.
- The other self-host scripts are unchanged at parity.

### 27. SH4f, fifth step: logs and panic holes

std.log's calls (ADR 0063, log.rs) and the holes of a `panic` message
are now in the port, so no function is skipped for `panic-holes`, and
a graph holding std.log no longer skips calls of `debug`, `info`,
`warn` or `error`.

In `bodies.fc`:

- `log_call`: a level's call takes one message, a string written out,
  and at most `event:`, a literal event name (`is_event_name`), with
  each of log.rs's refusals. A hole is a name or a field path, which is
  its field's key; it must be printable and `Log` (`loggable`: every
  value its path passes through, then the value itself, with log.rs's
  help naming the part to take out first). The event is the one named
  or the message's template, and calls writing one event in a module
  must write the same fields with the same types (`check_schema`,
  whose first site is kept from round to round as Rust keeps
  `log_events`). The call becomes `if enabled(level, module) then
  write(…) else skip()`. The module's name (`module_name`) and the call
  site (`site_text`) come from the module paths, which `C` now holds
  for a graph.
- `check_panic_holes`: the holes of a `panic` message written out must
  be `Log`, as a log line's.
- `assert`: Rust rewrites it in the parser (test_decl.rs) as `if cond
  {} else { panic(report) }`, the report holding the message, the
  asserted text and, for a comparison, both sides. A side that isn't
  pure (`pure`, now exported by the parser port) is bound once, in a
  scope of its own, to `_assert_left` or `_assert_right`. The port has
  no tree to rewrite, so it checks the same statements in the same
  order, and the sides it binds are checked as those names: `B` keeps
  the nodes renamed for the assert being checked (`renamed`), and
  checking one of them reads its local, as checking the name would.
  `set_stmt` became `set_named`, which binds a name to any node.
- `assert … fails` is still skipped, now as `assert-fails` on both
  sides, with its message walked first as Rust's skip rule does.

Both dumps print an enabled log call as `log-write LEVEL "EVENT"
"MODULE" "SITE" [PIECES] [KEY=VALUE …]`; the Rust dump printed it as a
later form before.

Porting the check found a gap in Rust's: an `assert`'s message is a
hole of the report, so the holes of a message written out reached the
panic report without being checked, and `assert ok, "card {card}"`
wrote a `without(Log)` value. log.rs's `check_panic_holes` now checks
a string written out in a hole hole by hole, and the port does the
same (ADR 0063, revision of 2026-12-22; golden `err_log`).

Evidence:

- Parity: `self-host-decls.sh`, 1,182 files (160 skipped), identical
  types, signatures and 552 diagnostics. `self-host-bodies.sh`, 1,182
  files (160 skipped), 41,427 functions checked (2,352 skipped, for
  methods, calls, type arguments, function values, `assert … fails`,
  SQL, regions and transactions), identical bodies and 1,979
  diagnostics; 25 more with the fixture std. Before this step: 40,264
  checked and 3,449 skipped.
- The corpus gained `tests/self-host/bodies/panic_holes.fc` (holes
  through types that aren't `Log`, messages with holes, sides bound and
  not, sides that can't be shown, a message that is nothing, and
  messages holding what the port skips), the graph `graph/log_calls.fc`,
  with `graph/lib/logs.fc` (each level, format specs, a key written
  twice, an event named and one taken from its message, a clash of
  fields in an imported module, whose site is named from the first
  module's folder, and every refusal), and `graph/logs_named.fc`
  (std.log's functions imported by name, called alone and with a
  receiver).
- Mutations: 35 hand-written changes, 33 in `bodies.fc` and 2 in
  `slice.fc` (a field path's values checked in the wrong order, a
  side bound when pure, the renaming dropped, a message's holes not
  walked by the skip rule, a receiver accepted, digits or capitals let
  into an event name, a field's value swapped, the module's file name
  kept whole, a site named by its full path and others), are each
  caught by the bodies script. The first run left four survivors, and
  a second two, each for want of corpus: the files above now hold the
  cases.
- The other self-host scripts are unchanged at parity.

### 28. SH4f, sixth step, first part: layouts and bytes

The sixth step is regions, std.memory, bytes and layouts. Its first
part ports what needs neither std.memory nor a region: record layouts
(ADR 0069), the byte-order methods, `[byte]`'s `to_str` and `.copy()`.
std.memory's blocks, with the linear check that each is used up, and
`region` are its next parts; a graph holding std.memory, and a function
with a `region`, stay skipped.

- `decls.fc`: `C` holds each type's `layout(…)` (`type_layout`, from the
  `Access` node's fifth child). `declare_layout` runs where Rust runs
  it, last in `declare_without`, with layout.rs's three refusals: a
  sum type, a generic record, and a field that isn't a number, `bool`
  or a layout record (at the field's type). `scalar_size`, `layout_kind`
  and `layout_of` are layout.rs's, `layout_of` giving a `Bytes` record
  of the layout, size, alignment and each field's offset and size.
- `bodies.fc`: `byte_write` (`write_le`, `write_be`, `push_le`,
  `push_be` on a place of a `mut` binding, before every other method,
  as Rust checks them), `byte_read` (`read_le`, `read_be` after the map
  methods), `byte_value` (what can be read and written: a number of
  more than one byte, or a layout record in little-endian order), `to_str` in
  `text_signature` (failing with the prelude's `InvalidUtf8`), and
  `copy_method` with `uncopyable` (handles, function values and blocks,
  through arrays, optionals, maps, tuples, error sets and the fields of
  declared types, each type visited once). The HIR gains
  `XWriteBytes`, and the builtins `Text(ToStr)`, `Copy` and
  `ReadBytes(Le|Be)`.
- The skip rules no longer skip a file for `layout(…)` (a `table`
  still is, until the SQL step) or a call of `copy`, `to_str` or a
  byte-order method; `through` waits for the routes step.

Both decls dumps print each layout record's bytes, `layout ID c|packed
size=N align=N [OFFSET:SIZE,…]`, from `layout_of`, so the offsets are
compared as well as the refusals; both bodies dumps print a write as
`write-bytes Le|Be PLACE [AT] VALUE`.

Porting `.copy()` found a gap in Rust's: its refusal of "opaque C
types" read `HType::opaque`, which ADR 0062 had begun setting for
every type declared `opaque`, so `.copy()` of std.auth's `Secret`, or
of any opaque record, was refused as holding "a function value". The
refusal now reads `HType::function`, the function values the compiler
makes, and an opaque record copies as any record does (ADR 0067,
amendment of 2026-12-22; golden `region`). Those function values
don't exist while bodies are checked, so the port has no such case.

Porting the writes found another: they were looked for only on a name,
so `packet.data.write_le(…)` and `rows[i].push_be(…)` were refused as
"`[byte]` has no method `push_le`", with the help "did you mean
`.push_be()`?". They now take any place of a `mut` binding, as `push`
does; the emitter evaluates the place's indices first, and copies an
array reached through a field or an element when it is shared, even
when its binding is unique (ADR 0069, amendment of 2026-12-22; golden
`layouts`). The port's `byte_write` takes the place as its `push_pop`
does.

Evidence:

- Parity: `self-host-decls.sh`, 1,186 files (159 skipped), identical
  types, signatures, layouts and 559 diagnostics.
  `self-host-bodies.sh`, 1,186 files (159 skipped), 43,255 functions
  checked (568 skipped, for type arguments, calls, function values,
  SQL, regions, transactions, views and the rest), identical bodies
  and 2,057 diagnostics; 25 more with the fixture std. Before this
  step: 41,427 checked and 2,352 skipped; `to_str` alone held back
  some 1,900 calls.
- The corpus gained `tests/self-host/decls/layouts.fc` (C's padding
  and none, nested layout records, every refusal),
  `tests/self-host/bodies/bytes.fc` (each read and write, on a binding
  and through fields, elements and map values, `to_str` with `?` and
  `catch`, `.copy()` of records, recursive types, opaque types, arrays,
  maps, tuples and optionals), `bytes_errors.fc` (every refusal of the
  byte-order methods, on places too, and of `to_str`) and
  `copy_errors.fc` (every refusal of `.copy()`).
- Mutations: 59 hand-written changes, 38 in `bodies.fc`, 17 in
  `decls.fc`, 2 in `slice.fc` and one in each dump (a field's sizes
  or padding wrong, `packed` aligned, a nested record's size taken
  from its alignment, a refusal dropped or let through, a field or
  element receiver ignored, a place's steps dropped, the byte order
  swapped, a single byte read, `to_str` not failing, a case of
  `uncopyable` left out, the layout skip kept and others), are each
  caught by the decls or bodies script. The first run left four
  survivors, each for want of corpus (a field receiver beside a local
  of the field's name, a receiver that isn't bytes, a read with three
  arguments, and a block's push): the files above now hold the first
  three, and the fourth, which needs std.memory, waits for the step's
  next part.
- The other self-host scripts are unchanged at parity.

### 29. SH4f, sixth step, second part: std.memory's blocks

The second part ports block.rs (ADR 0067 O6): `Block[T]` as a type of
its own, std.memory's four functions, and every refusal of a block
the checker makes while it checks a body. The check that each block is
used up exactly once on every path, linear.rs, runs on the checked
program after the bodies, as the ownership and region facts do; ADR
0112 counts it with them in SH5, and neither dump prints it. `region`
is the step's next part.

- `graph.fc`: std.memory's `Block` is known before the signatures are
  read, as `module_check.rs` knows it, so `Block[byte]` is a block and
  not a record.
- `decls.fc`: `resolve_type` is lib.rs's, refusing a type that holds a
  block inside an array, map, optional, tuple, function type or type
  argument (`held_block`, `refuse_held_block`); a field can't be a
  block. `block_type` checks `Block`'s one argument and that it is an
  integer, `float`, `bool` or a type parameter (`plain_element`).
- `bodies.fc`: `memory_call` (`alloc`, `free`, `to_array`, `size`,
  taken by position, `size` reading the layout's size), `.count()` as
  `BlockCount`, a block walked by `for (i, x) in b.enumerate()` through
  its own binding (and refused when it isn't held in one), and the
  refusals of a lambda using a block, a function that takes or gives
  one as a function value, and a block as a `mut` parameter. The
  builtins gain `BlockAlloc`, `BlockFree`, `BlockToArray` and
  `BlockCount`; `types.fc` gains `block_of`.
- The skip rules no longer skip a graph holding std.memory.

Evidence:

- Parity: `self-host-decls.sh`, 1,274 files (135 skipped), identical
  types, signatures and 584 diagnostics; 12 more with the fixture std.
  `self-host-bodies.sh`, 1,274 files (135 skipped), 46,800 functions
  checked (633 skipped), identical bodies and 2,123 diagnostics; 25
  more with the fixture std. Before this part, on the same tree but for the new corpus:
  1,270 files (171 skipped) and 46,433 functions.
- The corpus gained `tests/self-host/decls/blocks.fc` (each element
  type, `Block`'s arity, a block in each kind of written type) and
  `block_fields.fc` (a block in a field, alone and inside an optional,
  array or tuple, of a record and of a variant), and
  `tests/self-host/bodies/blocks.fc` (each function, a block's count,
  elements, walks and bytes, blocks taken, borrowed, generic and given
  back) and `blocks_errors.fc` (every refusal of `memory_call` and of
  a block in a lambda, a function value, an unbound walk, a `mut`
  parameter and a push). The fixture std.log declares a `builtin` type
  `Block`, which is a record there: only std.memory's is a block.
- Mutations: 45 hand-written changes, 25 in `bodies.fc`, 17 in
  `decls.fc`, 2 in `graph.fc` and one in `slice.fc` (a block not known, or known in any std module, the `memory`
  skip kept, each refusal dropped or let through, a written type's
  kind misnamed, an element type let in, `size` giving the alignment,
  a builtin swapped, the walk's own binding or count dropped, a span
  widened and others). The first run left seven survivors. Three were
  for want of corpus (`alloc` with three arguments, `Block[bool]`, and
  a `Block` declared by another std module), and the files above now
  hold them; a second run caught all three, three changes first
  written so that they didn't compile, and section 21's survivor.
  Four can't be reached by the port: `held_block`'s
  failing-result branch and `block_in_fn_value`'s are only reached at
  the top of a type, which the port never gives them (a function's
  result is its value type, its errors apart), and a field left a
  block once refused can't be seen, since a refused declaration stops
  collection. Section 21's survivor, the refusal of a block given to
  a type parameter, is reached and caught now that a graph holding
  std.memory is checked (golden `err_block_types`).
- The other self-host scripts are unchanged at parity.

### 30. SH4f, sixth step, last part: regions

While bodies are checked, `region name { … }` (ADR 0067 O5) is a block
whose name Rust keeps (stmt.rs's `Region`); `block_returns` and
`block_leaves` look through it, as the port's already did. What may
leave a region (region.rs's refusals: a value made inside it escaping,
a suspending call) is checked on the checked program, after the bodies,
with SH5's facts, as std.memory's linear check is (section 29); ADR
0112 counts the refusals there.

- `bodies.fc`: the HIR gains `SRegion`, its name kept in `strs`, its
  block checked as any block. Both bodies dumps print it as
  `region NAME` followed by its block.
- The skip rules walk a region's block instead of skipping its
  function.

This ends the sixth step: layouts, bytes, std.memory's blocks and
regions are checked at parity. The seventh is JSON and `derive`.

Evidence:

- Parity: `self-host-decls.sh`, 1,278 files (136 skipped), identical
  types, signatures and 584 diagnostics. `self-host-bodies.sh`, 1,278
  files (136 skipped), 46,870 functions checked (600 skipped),
  identical bodies and 2,125 diagnostics; 25 more with the fixture
  std. On the same tree before this part: 46,830 checked and 634
  skipped.
- The corpus gained `tests/self-host/bodies/regions.fc`: a region
  ending a function, a loop body (with `break`) and a match arm,
  nested regions, `fail` inside one, and `.copy()` out of one.
- Mutations: six hand-written changes, three in `bodies.fc`, two in
  `slice.fc` and one in the dump (the skip kept, a region's block not
  walked by the skip rule, `block_returns` or `block_leaves` not
  looking through a region, the name cut, the block printed at the
  region's depth), each caught by the decls or bodies script.
- The other self-host scripts are unchanged at parity.

### 31. SH4f, seventh step, first part: explicit type arguments

The seventh step is JSON and `derive`. Its calls name their types,
`json.decode[Order](text)`, as do std.process's `options_from[T]` and
the program's own generic functions, `empty[str]()`: 243 functions
were skipped as `targs`, the most of any reason. This part ports the
checking of explicit type arguments (ADR 0058), call.rs's and
args.rs's.

- `bodies.fc`: a call's type nodes are split from its arguments and
  resolved by `explicit_targs` into a `TArgs` record (the types, and
  the span from `[` to `]`; empty when none are written), which
  `call_overloaded` and `call_resolved` take, as Rust's `Args::targs`.
  `call` refuses a local that isn't a function called with them (it
  indexes) and type arguments given to anything but a function
  declared with `fn` (a constructor, a C function, a function value,
  `print`, an unknown name), as `qualified_construct` does for
  `m.Circle[int](…)`. `call_resolved` refuses the wrong number and a
  type that isn't an error for a parameter standing for errors, then
  binds the parameters to them. `method` passes them to a function
  reached by UFCS or through a module, skips the place methods,
  std.bytes' writes and interface methods when they're written, as
  Rust does, and otherwise refuses them, or reports an indexed field.
- The skip rules no longer skip a call for its type arguments. A table's
  key operation given one, `rows.get[Order](id)` (table.rs's
  `key_operation`), waits for the SQL step and is still skipped as a
  `method`.

Evidence:

- Parity: `self-host-decls.sh`, 1,283 files (136 skipped), identical
  types, signatures and 586 diagnostics. `self-host-bodies.sh`, 1,283
  files (136 skipped), 47,170 functions checked (355 skipped),
  identical bodies and 2,169 diagnostics; 25 more with the fixture
  std. Before this part: 46,870 checked and 600 skipped. The port
  matched on its first run over the existing corpus.
- The corpus gained `tests/self-host/bodies/targs.fc` (a call, a
  method by UFCS, nested and several type arguments, one the arguments
  can't decide, a parameter standing for errors), `targs_errors.fc`
  (each refusal: an indexed local and field, a function value, a C
  function, a constructor, `print`, an unknown name, the wrong number,
  a non-error for an error parameter named in a parameter only or in
  `fails` too, an unknown type, a builtin method, a function value
  field, an overloaded name, `push`, `push_le` and an interface
  method) and `graph/targs.fc` (a module's generic function, too many,
  and a module's constructor), and `graph/targs_shadowed.fc` (a C
  function and `print` given type arguments while an imported generic
  function shares their names).
- Mutations: 23 in the port and the skip rule, 22 caught by the
  bodies or decls script. Two of them survived the first run: a C
  function, and `print`, read as functions declared with `fn`. Both
  are caught since `graph/targs_shadowed.fc` was added. The survivor
  checks a table's key operation given one type argument
  (`db.insert[Book](…)`). The corpus has such calls, but only in
  functions already skipped for `sql` or `transaction`. The SQL step
  reaches it.
- The other self-host scripts are unchanged at parity.

### 32. SH4f, eighth step, first part: decimals

`decimal[P, S]` (ADR 0086) is checked as decimal.rs does: the type,
literals, widening, arithmetic, comparisons, rounding, division, fits
and every refusal. Units may need 38 digits, so the port keeps them as
decimal text. The rule that skipped a file mentioning decimals is gone;
std.json, std.http and std.time mention them, so it had skipped every
graph importing those. `tests/self-host/bodies/decimals.fc` is new.

- Parity: 1,517 files (167 skipped, 407 before), 60,160 functions
  checked (9,335 before).

### 33. SH4f, eighth step, second part: module constants

`compiler/check/constant.fc` ports constant.rs (ADR 0116): the order
constants are computed in, their arithmetic in each width with what
would panic refused, and a constant's name kept from locals, patterns
and assignments. `compiler/check/number.fc` holds the number helpers it
shares with the bodies. A `u64` is held as the `int` of its bits.
Collection of one file moved to graph.fc, which both kinds of
collection now share with the constants.

- The skip rule for `constant` is gone, and both decls dumps print each
  computed constant (`const I TYPE VALUE`).
- Writing the port's equality showed a bug in the Rust one: two decimal
  constants of one type never compared equal. Both are right now
  (golden `decimals`).
- Parity: `self-host-decls.sh`, 1,524 files (129 skipped: 88 syntax
  errors, 23 that don't load, 9 views, 8 databases, 1 with
  an import and a syntax error), identical types, signatures and 706 diagnostics.
  `self-host-bodies.sh`, 60,520 functions checked (599 skipped),
  identical bodies and 2,434 diagnostics; 25 more with the fixture std.
- The corpus gained `constants.fc`, `graph/const_use.fc` (with
  `const_lib.fc` and `const_base.fc`) and `graph/const_case.fc`.
- No mutations were run for these two parts.

### 34. SH4f, ninth step: typed lambdas and `assert … fails`

A lambda's written parameter types (ADR 0116) are checked, bind a
generic call's type parameters, and make a function value where no
function type is expected. `assert value fails [pattern] [, message]`
(ADR 0093) is checked as Rust's parser rewrites it, its report included:
what can't be logged is named by its type, and the error of a call given
a secret is never shown. Both skip rules are gone.

- Checking `assert_nested.fc` for the first time showed a bug in the
  port: an `assert` inside a side of another assigned to the outer one's
  side instead of binding its own. It binds its own now.
- Parity: `self-host-bodies.sh`, 1,526 files (129 skipped), 60,581
  functions checked (577 skipped), identical bodies and 2,491
  diagnostics; 25 more with the fixture std.
- The corpus gained `typed_lambdas.fc` and `assert_fails.fc`.
- Mutations: 13 in the port, 12 caught by the bodies script, one of them
  only since a case was added. The survivor skips an early return that a
  later check makes too, so it changes nothing.

### 35. SH4f, tenth step: routes and guards

Routes (ADR 0057), guards, CORS origins and `openapi` are checked as
route.rs, guard.rs and api.rs do: a pattern against its handler, where
each parameter comes from, the errors a table's routes have, the adapter
the compiler writes, and `.through(guard)` with its 401 and 403. A route
table in a `mut` variable is refused. The rules that skipped a module
using std.http's route functions, and any call of `through`, are gone.

- Functions imported under another name no longer skip their callers,
  which was the last rule giving `call`.
- `openapi(…)`'s document is written after bodies are checked, so both
  dumps print only that one is wanted. The clash check over whole
  tables (route_clash.rs) is such a later pass too (section 36).
- Parity: `self-host-bodies.sh`, 1,527 files (129 skipped), 61,406
  functions checked (124 skipped), identical bodies and 2,591
  diagnostics; 25 more with the fixture std. All but one of the skipped
  functions use SQL or transactions.
- The script counted a function named `skip` as skipped, so the skip
  counts before this section are too high; the functions checked and
  the comparison itself were right.
- The corpus gained `routes_refused.fc`.
- Mutations: 27 in the port, 26 caught by the bodies script, two of them
  only since a case was added. The survivor drops the report of two
  parameters reading one header, which two different names can't do.

### 36. SH4f, eleventh step: clashes in route tables

The first of the passes Rust runs once every body is checked:
`compiler/check/route_clash.fc` does what route_clash.rs does. It follows
each route table through names, `mount`, guards, `same_origin`, `cors`
and functions given tables, refuses a method and path routed twice or two
patterns matching the same paths, and stops at the same limits. A table
`openapi` can't follow is refused as api.rs does; the document itself
isn't written yet. The pass reads the checked bodies, so it is a module
of its own and `check_graph_bodies` gives back the checker's state.

- Both dumps run the pass after printing the bodies. The port has no
  body for a function it skips, so the Rust dump empties those first and
  neither side follows a table into one.
- Parity: `self-host-bodies.sh`, 1,532 files (130 skipped), 62,993
  functions checked (124 skipped), identical bodies and 2,683
  diagnostics; 25 more with the fixture std.
- The corpus gained `graph/route_clash.fc`, `route_doubled.fc`,
  `route_folders.fc` and `route_work.fc`.
- Mutations: 26 in the port, 23 caught by the bodies script, 8 of them
  only since cases were added. The other three change nothing: a
  recursive function's entry written as absent, an argument past the
  parameters, which was refused before, and a last statement that is an
  expression, which a function with a result doesn't have.

### 37. SH5, first step: copies of generic functions and types

`compiler/check/generic.fc` does what generic.rs does once the bodies are
checked: it makes each copy of a generic function that a compiled
function reaches, in Rust's order and with Rust's numbers, then gives each
use of a generic type a type of its own. It makes the refusals too:
copies that never end, copies or types past the program's limits, a value
too large in a copy, and nothing (unit) kept by one (unit_args.rs).

- Types are interned, so each is rewritten once for a copy, not once for
  each value.
- Both dumps go on to the copies when nothing is refused and no function
  is skipped. They print what changed: the declared functions and types
  that name a generic type, then every copy.
- Not ported in this step: the bodies derive.rs writes and the fields
  nothing reads (unread.rs); section 38 has them.
- Parity: `self-host-bodies.sh`, 1,540 files (131 skipped), 65,750
  functions checked (124 skipped), 1,051 programs built, identical bodies,
  copies and types, and 2,711 diagnostics; 25 more files with the fixture
  std.
- The corpus gained `copies.fc`, `copies_types.fc`, `copies_unit.fc`,
  `copies_earlier.fc` and `graph/copies_secret.fc`.
- Mutations: 42 in the port, 30 caught by the bodies script, 9 of them
  only since cases were added. Six of the others change nothing, or only
  how near a limit a program is. The other six show what no case reaches:
  exactly 1,000 copies, a million parts of type arguments, the ceiling on
  counting slots met in a copy, a copy's arguments held in one another,
  and nothing kept only by a function type or by a `Block`.

`compiler/` became a package with its own `fastc.toml` on 2026-12-31, its
large modules split. The dumps load a file from the folder of the nearest
`fastc.toml` now, so the port's modules are checked on their own too: at
1,577 files (117 skipped), 79,043 functions are checked at parity.

### 38. SH5, second step: the conversions the compiler writes

The copies of std.json's conversions (ADR 0056), a query's rows (ADR
0083), std.process's options (ADR 0099) and a property's generated values
(ADR 0101) have the bodies derive.rs writes. `derive.fc` writes them, with
`derive_encode.fc`, `derive_decode.fc` (rows too), `derive_direct.fc`
(the one-pass readers) and `derive_nodes.fc` (what they are made of);
`unread.fc` finds the fields nothing reads, and `generic.fc` then writes
the direct readers of their records again (ADR 0079). That is 982 + 211
lines of Rust for derive, 214 for unread.

- A body is written apart from the program, and then added to it: the
  copies it calls are reserved in the order it was written, which gives
  them Rust's numbers.
- A value used twice is two nodes, as Rust's clones are, so that a later
  pass can rewrite one of them.
- The two one-pass readers share the walk over an object's members.
- Neither dump has tests, so a fixture reaches `generate` by naming the
  import that a property test gives its file.
- Parity: `self-host-bodies.sh`, 1,590 files (117 skipped), 84,112
  functions checked (124 skipped), 1,115 programs built, identical bodies,
  copies and types, and 2,711 diagnostics.
- The corpus gained `graph/derive_{types,reads,rules,generate,options,rows,engines}.fc`.
- Mutations: 36 in the port, 33 caught, 7 of them only since cases were
  added. The other three change nothing a program can show: which of two
  engines' functions stands for both where each has its own, a key given to
  `sort_by` holding a record (the checker refuses it), and writing again a
  reader that was reserved and never built.
- The corpus showed that Rust built every field of a record decoded in an
  array, used or not; ADR 0079 has the fix, made in both compilers.

### 39. SH5, third step: functions as arguments and as values

The passes that leave no function type in the program: `specialize.fc`
copies each function that takes functions for those it is given (ADR
0007, point 5), `par_lift.fc` makes std.par's workers functions and checks
that each is worker-safe (ADR 0117), and `defunc.fc` lowers function
values to sum types with a dispatch function each (ADR 0008), and then
moves the dispatch of a request task to its call (ADR 0107 C2).
`captures.fc` finds the function values that read too much. That is 1,200
lines of Rust.

- **One text for equal functions.** Whether two lambdas are one decided on
  Rust's `{:?}` of them, and a copy's label in the generated C was that
  text's hash, which no other compiler could write. `hir_text.rs` now
  writes a text of its own for both, the one the dumps print, and
  `hir_text.fc` the same, so the C names will agree when the C generator
  is ported. The copies made are the same; their labels changed once.
- **Passes don't change a body.** Rust's rewrite a tree in place. The port
  makes the nodes that change again, and those above them, so a function
  a pass leaves alone costs no copy, and a copy shares what it can with
  its template. Lowering the types is the exception: it is the same for
  every function that holds the node.
- A lambda's node has where its body is written (`At`), which a panic in
  it names, and every function value its site, which a refusal names.
  Both are in the dumps.
- The dumps print the program after each pass: the functions and types it
  changed or added, calls by number. That also compares the numbers of
  generic copies, which were printed by what they copy.
- "Specializing `f` never ends" has the same message and help in a project
  as in one file.
- Parity: `self-host-bodies.sh`, 1,604 files (117 skipped), 88,887
  functions checked (124 skipped), identical bodies, programs after each
  pass and 2,756 diagnostics.
- The corpus gained `graph/passes_{copies,tasks,values,own,held,captured}.fc` and
  `graph/passes_{par,par_refused,par_captured}.fc`.
- Mutations: 82 in the port, 16 of them caught only since cases were
  added. What survives changes nothing a program can show (a nested `par`
  call is always lifted with the function around it; a callee's own
  result is refused first where it is called), or needs a 32-bit hash of
  zero, two equal hashes, exactly 64 nested copies or exactly 10,000
  values.

### 40. SH5, fourth step: effects, suspension and blocks

What the checker asks of the finished program. `effects.fc` finds what
each function may do and wait for, by itself and through its calls, and
refuses event handlers and client views that do too much (ADR 0076).
`suspension.fc` finds the functions that can reach std.time's `sleep`
and through which call (ADR 0107), and refuses the `sync` functions among
them. `linear.fc` follows each `std.memory` block along every path of a
function (ADR 0067, O6): freed or handed on once, never read after. That
is 1,400 lines of Rust.

- The states of a function's blocks are two short lists, the blocks in
  scope and what became of each, copied at each branch and joined after
  it. Rust keeps an ordered map for each.
- The dumps print, for each function compiled, its effects (its own, and
  with its callees'), the locals it reads, writes and defines, why it may
  suspend, each block used up, what is held at each way out, and what is
  owned at each call. The generator needs the last two to free blocks
  when a task is cancelled.
- Refusals come in the checker's order: handlers alone, then blocks, then
  `sync`. What `borrow` and `region` refuse, which the checker reports
  with the blocks, came with section 41. Transactions are left out of
  both dumps.
- `FASTC_FORCE_RESUMABLE` only changes the C made, so it is left for the
  generator.
- Parity: `self-host-bodies.sh`, 1,612 files (117 skipped), 91,541
  functions checked (124 skipped), identical bodies, facts and 2,836
  diagnostics.
- The corpus gained `graph/after_{effects,handlers,sync,blocks,blocks_refused}.fc`.
- Mutations: 69 in the port, 5 of them caught only since cases were
  added. What survives can't be reached by a finished program: function
  parameters and function values are gone by then, a lambda can't use a
  block, and a chain of calls to `sleep` has no cycle.

### 41. SH5, fifth step: who holds each value, and regions

What the generator may leave out, and the last refusals but those of
transactions. `own_tree.fc` lays a function out as the paths through it
and finds each local's last uses; `own_flow.fc` follows where a value may
go; `ownership.fc` works out every function's summary, callees first, and
refuses the `borrow` parameters that are more than read (ADR 0067, O1 and
O2b); `own_moves.fc` says which loops need no snapshot, which last uses
can be moved and which arrays reused (O2, O3, O4); `chains.fc` and
`pipeline.fc` which pipelines run as one loop (RI1, ADR 0018); and
`region.fc` what would outlive a region (O5).

- The dumps print what `fastc explain resources --facts` does for every
  function compiled, then each parameter's first change and invalidating
  call, and each use by its statement, its place there and its loop.
- Rust finds a fact again by a node's address. The port finds it by the
  node's number, and its checker shares a node between two places now and
  then (a tuple unpacked into an existing name and a new one). `unshared`
  in `generic.fc` gives each place its own before the facts are found,
  and the dump tells of any it missed.
- Live locals are sets of 64-bit words, as in Rust.
- Every limit is Rust's: 256 levels, 65,536 uses, 4,096 locals and 64
  passes over functions that call each other. The parser stops at 128
  levels, so the first isn't reached from source.
- Parity: `self-host-bodies.sh`, 1,623 files (117 skipped), 96,857 functions
  checked (124 skipped), identical bodies, facts and 2,899 diagnostics.
- The corpus gained `graph/after_{held,chains,region,region_refused}.fc`.
- Mutations: 173 in the port. What survives was read by hand: it changes
  nothing a program can show, such as a test another function repeats,
  a local that can't be assigned, two copies' refusals of one place,
  which are reported once anyway, or a limit no program here reaches.

### 42. The C generator, first step: types

ADR 0112's R2 begins: `compiler/emit/` ports `crates/emit_c`, a part at a
time, and writes the same bytes. This step is what a program's C starts
with: the C names, struct definitions, descriptors, helpers (release,
retain, equality, order, zero values, layout codecs) and prototypes.

- `check/program.fc` runs the whole checker port in `check`'s order and
  gives the finished program. It adds what only a program to compile
  needs: `main`'s signature, "never fails", and each module's key in its
  functions' names.
- The Rust side of `self-host-emit.sh` is the real checker's program
  (`check`, `check_modules`), not a dump's copy of its passes. A refused
  program's diagnostics are compared too, but for one refused twice, for
  two copies of a function, which the port says once.
- Unnamed types (`opt0`, `tup3`) are numbered by first use, as in Rust, so
  the order of every step shows in the text. The function bodies aren't
  written yet; the dump names each local's type in their place.
- Parity: `self-host-emit.sh`, 1,633 files (171 skipped, 356 refused),
  identical. The corpus gained `tests/self-host/emit/types.fc`.
- Mutations: 52 in the port. Those that survive change nothing: a
  specialized copy is never numbered 1, a type that isn't counted has no
  counted part, a float's width isn't read, and only a local's name, not
  a parameter's, holds a `.`.

### 43. The C generator, second step: functions

The port writes a program's whole C, each statement and expression as it
stands. What the optimizations change comes next, one at a time.

- `emit/gen.fc` writes functions and is one file, as `bodies.fc` is:
  each part writes the parts inside it, and imports can't go round in a
  circle. The rest is beside it: `keyed.fc` (a `match` on many keys),
  `frame.fc` and `frame_c.fc` (stackless frames, ADR 0107), `writers.fc`
  (functions writing into a caller's text), `par.fc` (std.par's work),
  `extern.fc` (C functions and handles) and `heap_free.fc`.
- `EmitOptions::plain`, off for every build, leaves out the rewrites of
  the Rust generator that no other option turns off: merged statements,
  histograms, narrow arrays, appends sized ahead and fused reductions.
- `check/openapi.fc` writes the documents `openapi` asks for, which are
  part of a program's C.
- The comparison leaves out the text of std's C files and the compiler's
  version.
- Parity: `self-host-emit.sh`, 1,652 files (171 skipped, 356 refused),
  5,260,450 lines of C, identical.
- The C of the 205 goldens that need none of std's C files was compiled
  and run: each prints what its golden says.
- The corpus gained `tests/self-host/emit/{code,extern,frames,heap_free,
  openapi,tables}.fc`, written from the lines of the port no program ran.
  What no program reaches yet: the preprocessor lines, `do` loops and C
  arrays `frame_c.fc` reads, which only optimized code has.
- Mutations: 120 random ones in the port. 25 passed the goldens and
  fixtures; the fixtures grown since or the other files catch 13, and the
  rest, read by hand, change nothing a program can show: a guard against
  an index past the end, a number read as two tokens, a shortcut, or a
  case the checker refuses.
- Found on the way: a route whose handler takes a `[byte]` body and
  returns nothing made C that didn't compile (fixed in both checkers).

### 44. The C generator, third step: optimizations

The port writes the C a build writes: each rewrite of the Rust generator
is on, as `fact_use.rs` sets them without research switches.

- What needs no expression written is beside `gen.fc`: `interval.fc`
  (what a value lies in), `views.fc` (functions that only look at a
  text), `loops.fc` (what a range loop relies on once one test passes),
  `affine.fc`, `noalias.fc` and `nest.fc` (its indices, its `restrict`
  pointers and a nest of two), `pipeline.fc` and `vector.fc` (reductions
  in one loop) and `symbolic.fc` (sums known without their loop). Each
  names the Rust file and the ADR that explain its rules.
- The Rust proofs hold addresses of HIR nodes. The port's are node
  numbers, and a local that stands for a value is its number below zero.
- Where the Rust planner sums periods in 128 bits, the port splits the
  sum so that each part fits an `int`; the answer is the same. Both now
  give up on a polynomial once a coefficient doesn't fit one.
- `EmitOptions::plain` is gone. What is left of it, `no_entry`, writes a
  program without `main` for the comparison.
- Parity: `self-host-emit.sh`, 1,665 files, identical
  (6.7 million lines; 171 files are skipped by the rules of §42).
- Not compared: `tests` mode, std.log's build settings, the comments
  `fastc explain resources` reads, and the research switches' other
  settings.
- The corpus gained `tests/self-host/emit/{loops,pipelines,symbolic}.fc`,
  with each form the rewrites take, and `near_misses.fc`, with ones that
  only look alike.
- 200 random breaks of the eight proof files: 151 caught at once, 20 more
  by `near_misses.fc`, written for them. Of the 29 left, those read by
  hand change nothing (a depth limit, a map's value where only its keys
  are read) or test for what the checker's own copy of the rule already
  refused; a few guard shapes that no program in the corpus has.
- Found on the way, both in the Rust generator: a last use inside a tuple
  was copied, not moved, as the tuple's items were cloned and the proofs
  are kept by address; and a loop writing two arrays, each at two forms of
  index, was written in an order that changed from run to run
  (`crates/emit_c/tests/generated_text.rs`).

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
