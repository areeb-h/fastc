# ADR 0075: Values from `match` block arms, and `xs.truncate(n)`

- **Status:** Accepted 2026-12-14; implemented; Preview since
  2026-12-18 (`match_block_values` and `array_truncate`, ADR 0070
  batch 3; exit checks below)
- **Date:** 2026-12-14
- **Builds on:** ADR 0067 (ownership facts, O6 blocks), ADR 0072 (SH2b,
  the self-hosted parser, which found both gaps)

## Context

Writing SH2b's statement parser in Fastc hit two gaps, and the owner's
direction was to fix them in the language, not around them:

1. **A `{ block }` arm made a `match` a statement.** A function that
   decides a value with a few lines of work in one arm,

   ```
   fn pure(p: Parser, id: int) -> bool {
       n = p.nodes[id]
       match n.kind {
           Hole => pure(p, kid(p, n, 0))
           Array | Tuple => {
               mut i = 0
               while i < n.count and pure(p, kid(p, n, i)) {
                   i += 1
               }
               i == n.count
           }
           _ => false
       }
   }
   ```

   was refused with "expected bool, found nothing". It had to be
   rewritten as a chain of `if`s, or a helper function per arm. A
   function body already gives its last line; an arm's block did not.

2. **An array could only shrink one `pop()` at a time.** The parser
   drops the children a failed statement left on its stack, and the
   node builder drops the children it has taken: both were loops of
   `pop()`, one call and one copy-on-write check per element.

## Decision

### 1. A block arm gives its last line

A `match` used as a value (bound, passed, returned, a function's last
line, a lambda's body) may have `{ block }` arms. A block arm runs its
statements, then gives the value of its last line, which must be an
expression; names declared in the block are in scope there. All arms
give one type, as before.

An arm may instead leave: its last statement is `return`, `fail`,
`break` or `continue`, or `return`/`fail` on every path. It gives no
value, like an arm that panics.

```
label = match x {
    0 => "zero"
    n if n < 0 => {
        neg = -n
        "minus {neg}"
    }
    _ => {
        if x > 100 {
            return "big"
        }
        "small"
    }
}
```

What stays as it was: a `match` written as a statement on its own line
ignores its arms' values, block or not, so no existing program changes
meaning. So does a `match` where nothing is expected (`-> ()` context)
one whose arms all leave (a `catch` handler's `match` returning from
every arm), and one with a block arm that ends without a value: it gives
nothing,
and binding it is refused with

```
error: this `match` gives no value, so it can't be bound to a name
help: a `{ … }` arm gives its last line: end each with the value it gives, or leave with `return`, `fail`, `break` or `continue`
```

**Ownership.** The HIR gains `HArmBody::Valued(block, value)`. The
value is computed in the block's scope, before the block's locals are
released, so it may move a local declared in the block out
(ADR 0067's facts see the block's statements, then the value). A
`std.memory` block made in the arm must be freed or handed on before the
arm ends, as at the end of any scope; a `match` still can't choose a
block (ADR 0067 O6).

ADR 0067 noted that a block arm was the only statement an expression
could hold, and that it gave no value, so it could never sit in a map
key. Now it can: `m[match k { A => { t = make(); t } … }] = v`. Ownership
lowering visited a place assignment's value before its key and indices,
while the C evaluates the key and indices first; with statements in the
key, a move there could have been judged against the wrong order. The
lowering now visits the indices and key, then the value, then the
assigned local: the C's order (`crates/check/src/ownership/lower.rs`).

### 2. `xs.truncate(n)`

`xs.truncate(n)` keeps the first `n` elements of a `mut` array place
(`xs`, `p.items`, `grid[1]`) and releases the rest; `n` at or above the
count changes nothing, a negative `n` panics ("truncate() to a negative
count"). It copies a shared array first, as every array change does.
Refused like `push`: on an immutable variable, on a value that isn't a
variable, or with an argument that isn't one `int`. `fastc docs array`
lists it, `count: int` returning nothing, mutable.

## Evidence (2026-12-14)

- `tests/golden/match_block_values.fc`: valued arms in a function's
  last line, a binding, a loop with `continue` arms, nested matches, a
  lambda, a map key, an arm that makes, uses and frees a `std.memory`
  block, and a statement `match` whose arm values stay unused. Debug
  (sanitizers, leak tracker) and release builds print the same.
- `tests/golden/err_match_block_values.fc` (no value; two types) and
  `err_match_block_leak.fc` (a block left in an arm).
- `tests/golden/array_truncate.fc` (owned elements, a shared copy left
  unchanged, a field and an element as places, the negative panic) and
  `err_array_truncate.fc`.
- `examples/types/match_values.fc` (`fastc examples match-values`, run by
  `examples/check.sh` and the embedded-examples test) shows both, with
  the refused form in a comment.
- The self-hosted parser uses both: `compiler/parse_dump.fc`'s `pure`
  is the `match` above, and `compiler/syntax/parser.fc` truncates its
  stack. Parity with the Rust parser holds (ADR 0072, section 8).

## Not decided here

- `if c { a } else { b }` as a value with statements in its branches
  (today `if c then a else b` takes expressions).
- Cleanup that runs however a function is left (a `defer`): the
  self-hosted parser restores its nesting depth where it recovers from
  an error instead.
- Choosing a `std.memory` block with `match` or `if`.

## Consequences

- One rule for blocks that give values: a function body and a `match`
  arm both give their last line.
- One more HIR arm kind every analysis walks: the ownership lowering
  and flow, linear blocks, effects through the shared visitor, and the
  runtime capability check.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its Evidence section,
each is met.

**`match_block_values`:**

- Valued arms in a function's last line, a binding, a loop with
  `continue` arms, nested matches, a lambda, a map key, and a statement
  `match` whose arm values stay unused, the same in debug (sanitizers,
  leak tracker) and release (`tests/golden/match_block_values.fc`;
  `examples/types/match_values.fc`, `fastc examples match-values`, run
  by `crates/cli/tests/embedded_examples.rs`, uses no experimental
  feature).
- Refusals: an arm giving no value and arms of two types
  (`tests/golden/err_match_block_values.fc`).
- Ownership: the value worked out in the arm's scope before its locals
  are released, and a map key holding a block arm evaluated before the
  value (`match_block_values.fc`); the language spec's `catch` block
  handlers (ADR 0082) lower the same way (`tests/golden/catch_blocks_core.fc`).
- The formatter indents a valued arm's block:
  `crates/syntax/tests/fmt_constructs.rs` `valued_match_block_arms_and_jump_arms`.
- **Part of another item:** the arm that makes and frees a `std.memory`
  block, in `match_block_values.fc` and `err_match_block_leak.fc`, is
  owned blocks' part (ADR 0067 O6) and follows `owned_blocks`' level.

**`array_truncate`:**

- Owned elements released, a shared copy left unchanged, a field and an
  element as places, `truncate(0)` and a count past the end
  (`tests/golden/array_truncate.fc`).
- A negative count panics with "truncate() to a negative count", exit
  101, in both profiles (`array_truncate.fc`'s `.code` and `.stderr`).
- Refusals: an immutable variable, a value that isn't a variable, an
  argument that isn't one `int` (`tests/golden/err_array_truncate.fc`).
- Evaluation order: a place's index, then the count
  (`tests/golden/evaluation_order.fc`, and the language spec's rule
  that a receiver comes before its arguments).
- No formatter test: a method call has no syntax of its own.
