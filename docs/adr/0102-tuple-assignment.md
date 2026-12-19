# ADR 0102: Assigning tuples to existing variables and places

- **Status:** Implemented 2026-12-15; Preview since 2026-12-18
  (`tuple_assignment`, ADR 0070 batch 3; see the revision at the end)
- **Date:** 2026-12-15
- **Builds on:** ADR 0005 (tuples and destructuring: "fastc declares by
  `=`"), ADR 0073 (`mut` parameters, whose callers' variables are places
  too), ADR 0067 (the ownership facts: O3's moves at the last use).

## Context

`(a, b) = pair` only declares. Every name on the left must be new, so a
statement that updates two variables together can't be written:

```fastc
mut a = 0
mut b = 1
(a, b) = (b, a + b)        # error: `a` is already declared
```

Today it takes a temporary and as many lines as variables:

```fastc
next = a + b
a = b
b = next
```

and swapping two array elements takes three lines and a name:

```fastc
t = xs[i]
xs[i] = xs[j]
xs[j] = t                   # (xs[i], xs[j]) = (xs[j], xs[i]) is refused:
                            # "can't unpack into this"
```

The self-hosted checker (ADR 0097) met this many times: a function that
returns two results into variables the caller already holds,
`(x, y) = operands(…)`, has to bind new names and copy each back
(`(x0, y0) = operands(…)`, `x = x0`, `y = y0`). The same shape appears in
every iterative algorithm (Fibonacci, Euclid's `(a, b) = (b, a % b)`,
two-pointer scans, state machines returning a new state and an output),
and in every sort that swaps elements. The workaround is error-prone: the
order of the copies matters, and getting it wrong reads one updated
value where the old one was meant, which nothing reports.

Two related gaps sit beside it:

- Names unpacked from a tuple can't be declared `mut`: `mut (a, b) = …` is
  a syntax error, so `mut a = 0` and `mut b = 1` take a line each before
  the loop that updates them together.
- The left side of a single assignment may be a variable, `xs[i]`,
  `m[k]` or `p.field` (and deeper paths), but the left side of a tuple
  assignment only names and `_`.

## Decision

### 1. Each part means what a single assignment would

`(t1, t2, …) = value` assigns each part of `value` to the target in the
same position, and **each part follows the rule of `target = part`**:

- a **new name** declares it (immutable, as `x = 1` does);
- an **existing name** assigns it, and must be `mut` (or a `mut`
  parameter, ADR 0073);
- **`_`** discards the part;
- a **place** (`xs[i]`, `m[k]`, `p.field`, and deeper paths such as
  `grid[i][j]` or `line.a.x`) assigns it, and its root must be `mut`;
- a **tuple** of targets unpacks the part further, at any depth.

So a statement may mix declarations and assignments, as a single `=`
does depending on the name. The value given to each target is fitted to
the target's type exactly as in a single assignment: an integer literal
takes a fixed width, a `T` is wrapped as a `T?`, and `none` needs an
optional target.

```fastc
mut a = 0
mut b = 1
for _ in 0..10 {
    (a, b) = (b, a + b)
}
(q, r) = (n // d, n % d)              # both new
(xs[i], xs[j]) = (xs[j], xs[i])       # swap two elements
(p.x, p.y) = (p.y, p.x)
(state, out) = step(state, input)     # state exists, out is new
(_, m["last"]) = pair
```

### 2. Every value is evaluated before anything is assigned

The statement runs in three phases, so no target sees a part assigned
earlier in the same statement:

1. The operands of each place on the left (its index and key
   expressions), left to right, as `xs[f()] = g()` evaluates its index
   first today.
2. The right side. When it is a tuple written out, `(e1, e2, …)`, each
   part is evaluated left to right into a temporary; no tuple value is
   built. Otherwise the value is evaluated once.
3. The assignments, left to right.

`(a, b) = (b, a + b)` therefore reads the old `a` and `b`, and
`(xs[i], xs[j]) = (xs[j], xs[i])` swaps. A name declared by the
statement is not in scope in its own left-side operands or right side:
in `(i, xs[i]) = (1, 2)` with `i` new, `xs[i]` refers to an `i` that
doesn't exist yet and is refused as undefined; with `i` existing, it is
the old `i`. A failing index or key in phase 3 (an index out of range)
panics as `xs[i] = v` does; assignments before it have happened.

This is Go's rule for tuple assignment (operands first, then
assignments left to right), and matches what the single assignment does
already.

### 3. Types flow from the targets into a written-out tuple

When the right side is written out as a tuple of the same shape, each
part is checked with its target's type as the expected type (nothing is
expected for a new name or `_`), so `(a, opt) = (1, none)` works with
`opt: int?`. Otherwise the value's type must be a tuple of the same
shape, and each part is fitted to its target as above, so
`(count, maybe) = pair()` may wrap an `int` into `int?`.

### 4. `mut (…) = value` declares mutable names

`mut` before a tuple of names declares every name in it mutable:

```fastc
mut (a, b) = (0, 1)
```

Every name must be new and every target a name, `_` or a tuple of them;
a place or an existing name is refused, as `mut x = …` refuses an
existing `x`.

### 5. What is refused

| Code | Message | Help |
|---|---|---|
| `(a, a) = (1, 2)` | `` `a` is assigned twice in one statement `` | each name appears once on the left |
| `(a, b) = …`, `a` not `mut` | `` `a` is immutable `` | (as a single assignment's) |
| `mut (a, b) = …`, `a` exists | `` `a` is already declared `` | `` `mut (…) = …` declares new names; drop `mut` to change `a` `` |
| `mut (xs[0], b) = …` | `` `mut` declares names; `xs[0]` isn't one `` | drop `mut` to assign to it |
| `(a, b) += (1, 2)` | `` `+=` doesn't unpack tuples `` | `` write `(a, b) = (a + 1, b + 2)` `` |
| `(f(), b) = …` | can't unpack into this | the left side lists names, `_`, `xs[i]`, `m[k]`, `p.field` or tuples of them |
| shape mismatch | a tuple of 2 can't match (int, int, int) | (unchanged) |
| `(a, b): (int, int) = …` | (unchanged: names unpacked from a tuple can't be given types) | |

Patterns that can fail stay refused in this position (ADR 0005 §4);
`match` tests a value. `for (k, v) in …`, lambda parameters and `match`
patterns always declare: only the statement form assigns.

### 6. Lowering

The checker lowers the statement to existing HIR, so the C emitter, the
ownership facts and every later pass see ordinary statements: hidden
locals for the place operands and the parts (or one for the whole
value), then a `let`, an assignment or a place assignment per target.
`(a, b) = (b, a + b)` becomes

```text
let t0 = b
let t1 = a + b
a = t0
b = t1
```

and a swap of two strings or arrays should move each value at its last
use (O3) rather than copying it: `fastc explain resources` will show
it, and a resources fixture records it.

### 7. Syntax tree

`StmtKind::Destructure` gains `mutable: bool` for `mut (…) =`. A left
side holding a place parses as a new `StmtKind::TupleAssign { target:
Expr, value: Expr }`, whose target is the tuple expression; one of only
names and `_` stays a `Destructure` with its pattern, so `for`, `match`
and lambda patterns are unchanged. The checker builds one target tree
from either and checks it by section 1. The Fastc parser
(`compiler/syntax/parser.fc`) gains the same: a `Destructure` node whose
`value` is 1 after `mut`, and a `TupleAssign` node, kids `[target,
value]`. The formatter works on tokens and needs no change beyond
`mut (` keeping its space.

## Rejected alternatives

- **Python's order: the right side first, then the targets' operands.**
  It differs from `xs[f()] = g()`, which evaluates the index first, so a
  one-part tuple assignment would evaluate in a different order from the
  same single assignment.
- **Assignments in the order the right side finishes.** Not a rule a
  reader can apply.
- **Refusing a mix of new and existing names** (Go's `:=` needs one new
  name, Rust's destructuring assignment allows none). fastc already
  declares or assigns by name with one `=`, so a mix follows from
  section 1; refusing it would make the tuple form the one place where
  `=` doesn't decide by name. A misspelt existing name declares an
  unused immutable name, which the unused-name error reports, as it
  does for `x = …` today.
- **A `swap(a, b)` builtin.** Covers one shape of the many above, needs
  `mut` arguments that can be places, and adds a name.
- **Building a tuple and unpacking it** for a written-out right side.
  Correct, but it allocates a tuple value per statement; parts in
  temporaries give C scalars it can keep in registers.
- **A keyword for declaring vs assigning** (`let`, `set`). fastc declares
  by `=` (ADR 0005).
- **Compound tuple assignment** (`(a, b) += (1, 2)`). Rare, and it hides
  two operators behind one; written out it is one line.

## Consequences

- `(a, b) = (b, a + b)`, swaps and multi-result updates are one line,
  with no temporaries and no ordering to get wrong.
- The checker's destructuring code becomes the general statement; the
  C emitter, ownership facts, bounds elimination and fusion see only
  existing HIR and are unchanged.
- The self-hosted ports gain two parse-tree shapes (the parser port and
  the SH4 skip rule, which skips both as `destructure` until the bodies
  port handles them), and can then use the feature themselves: the
  `(x0, y0)` copies in `compiler/check/bodies.fc` go.
- Experimental (`tuple_assignment` in `docs/capabilities-v1.json` and
  `docs/stability.md`) until it has been used outside the compiler (met 2026-12-18:
  see the revision at the end).

## Completion record (2026-12-15)

Done as planned, with these details:

- The checker's code is `crates/check/src/tuple_assign.rs`, beside
  `unpack.rs`; `set_target` and `place_target` were split out of
  `stmt.rs` so a part and a single assignment share their checks. Hidden
  locals hold each place operand (`operand`) and each part (`part1`,
  `part2`, …, numbered so `fastc explain resources` tells them apart).
  An integer literal operand is not held.
  A written-out part given to `_` is evaluated as a statement in its
  turn and held by nothing (a held one was an unused C variable, which
  the strict build refuses).
- `(a, b) = (b, a)` on two strings moves all four values and copies
  nothing (`tests/ownership/swap.fc`, its `.facts` and `.resources`).
  Writing that fixture showed `fastc explain resources` describing a
  release made by reassignment as "end of `a`'s scope", and counting
  moves of a value the variable no longer held ("nothing to release on
  paths that moved it" at the end of a scope where it held a new
  value). It now says "`a` takes a new value: its old one ends" and
  counts only moves of the value released; `crates/cli/tests/regions.rs`
  expected the old text for one such release and was corrected.
- Golden: `tuple_assign.fc` (Fibonacci, Euclid, swaps of ints, strings,
  array elements, record fields and map keys, mixed new and existing
  names, nested tuples, `mut (…)`, an `int` into an `int?` and a literal into a `byte`, and the
  evaluation order shown by prints), `err_tuple_assign.fc`,
  `err_tuple_assign_mut.fc` and `err_tuple_assign_syntax.fc` (every
  refusal in section 5).
- Self-hosted: `tests/self-host/parser/tuple_assign.frag` checks the
  Fastc parser's `TupleAssign` and `mut` `Destructure` nodes and its
  errors against Rust; `compiler/check/bodies.fc` uses the feature for
  `(x, y) = operands(…)`.
- The formatter keeps `mut (a, b)` with no change.
- Not affected: the C emitter and runtime (the statement lowers to
  existing HIR), the VS Code grammar (no new token or keyword), `fastc
  docs` (no API), the website's generated copies of the capabilities
  (regenerated at release). The repository-wide search found no advice
  to work around the gap outside this ADR and no temporary-variable
  swaps in examples, recipes or std.

## Completion plan (language change contract)

As planned before implementing:

- Parser (`stmt.rs`), AST, `structure.rs`, `testing.rs`, `ui/exprs.rs`;
  checker (`unpack.rs`, `stmt.rs`); parse dump; Fastc parser port and
  `scripts/self-host-parser.sh` fragments; SH4 skip rule on both sides;
  formatter check on `mut (`.
- Golden tests: a runnable program (Fibonacci, Euclid, swaps of ints,
  strings and array elements, map keys and record fields, mixed new and
  existing names, nested tuples, `mut (…)`, evaluation order shown by
  prints), and an error file with every refusal in section 5; a
  resources fixture for the string swap.
- Docs: language spec (tuples), `docs/design.md` §5, ADR 0005 (a pointer
  to this ADR), `docs/agent-quickstart.md` and the embedded agent guide,
  capabilities and stability, CHANGELOG, roadmaps; a repository-wide
  search for "already declared" advice and `(x0, y0)`-style workarounds.
- Not affected, to be confirmed: the VS Code grammar (no new token or
  keyword), the C emitter and runtime (HIR only), `fastc docs` (no API).

## Revision, 2026-12-18: used outside the compiler; Preview (ADR 0070 batch 3)

Consequences made the feature experimental "until it has been used
outside the compiler". The owner chose to meet that condition by using
it: `examples/basics/tuples.fc` computes a greatest common divisor
(`(a, b) = (b, a % b)`), a Fibonacci number (`(a, b) = (b, a + b)`) and
swaps two array elements (`(xs[0], xs[2]) = (xs[2], xs[0])`), each an
assignment to existing `mut` names or places. It is `fastc examples
tuples`, checked and run by `crates/cli/tests/embedded_examples.rs`
and `examples/check.sh`. The condition is met.

Exit checks, from the completion record above, each met:

- Positive: Fibonacci, Euclid, swaps of ints, strings, array elements,
  record fields and map keys, mixed new and existing names, nested
  tuples, `mut (…)`, an `int` into an `int?` and a literal into a
  `byte`, in debug and release (`tests/golden/tuple_assign.fc`).
- Negative: every refusal of section 5 (`tests/golden/err_tuple_assign.fc`,
  `err_tuple_assign_mut.fc`, `err_tuple_assign_syntax.fc`).
- Boundary: the three phases shown by prints and the old `i` indexing
  (`tuple_assign.fc`); an index out of range in phase 3 panics after
  both values were evaluated, as `xs[i] = v` does
  (`tests/golden/panic_tuple_assign.fc`, exit 101).
- Resources: a string swap moves four values and copies nothing
  (`tests/ownership/swap.fc`, `.facts`, `.resources`).
- Formatter: `crates/syntax/tests/fmt_constructs.rs`
  `tuple_assignment_and_mut_parameters`. It keeps the gap after `mut`
  as written, so `mut (a,b)` becomes `mut (a, b)` and `mut(a, b)` stays.
- The self-hosted parser: `tests/self-host/parser/tuple_assign.frag`.
