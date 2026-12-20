# ADR 0073: `mut` parameters

- **Status:** Accepted 2026-12-14; implemented; Preview since
  2026-12-18 (`mut_parameters`, ADR 0070 batch 3; exit checks below).
- **Date:** 2026-12-14
- **Builds on:** ADR 0067 (the ownership facts; O2b's `borrow`, the other
  parameter mode written after the colon; O5's regions; O6's blocks), ADR
  0042 (C interop's `mut [byte]`, the same word for "the callee writes
  the caller's variable"), ADR 0072 (the parser that needs it).

## Context

Parameters are immutable. A function that changes state takes it and
returns it changed:

```fastc
fn add_node(p: P, n: Node) -> R {
    mut q = p
    q.nodes.push(n)
    R(q, q.nodes.count() - 1)
}
```

ADR 0072 measured what that costs a recursive-descent parser, whose
state (position, node array, diagnostics) passes through every
function. The parameter is borrowed, so `mut q = p` retains it, the
array inside is shared, and `push` copies it: every node added copies
every node before it. On a parser of `1 + 2 + …` with that shape,
2026-12-14 in this container:

| tokens | threaded state | `mut` parameter |
|---|---|---|
| 5,000 | 121 ms | 4 ms |
| 10,000 | 722 ms | 4 ms |
| 20,000 | 3,584 ms | 4 ms |
| 40,000 | 26,994 ms | 6 ms |
| 1,000,000 | not run | 31 ms |

(Wall time with process start; the threaded column grows by 5 to 7.5
times per doubling.) `fastc explain resources` names the cause: "`p` is
borrowed from the caller, so keeping it takes a reference of its own",
and records are never moved at their last use (O3 moves strings, arrays
and maps). This is not particular to compilers: any Fastc program that
passes a growing structure through functions pays it.

Two fixes were considered:

1. **Owned parameters inferred by the optimizer** (Lean 4's and Koka's
   "functional but in place"): a parameter the callee keeps or changes
   is passed owned, the caller hands it over at its last use, and the
   callee changes it in place. Source stays purely value-based. But it
   changes the calling convention at every call, function value,
   specialized copy and continuation, and the speed depends on a proof
   the programmer can't see: a later edit that adds one more use of the
   argument silently brings the copies back.
2. **A parameter that is the caller's variable**: Mojo's `mut` argument
   convention, Swift's `inout`. Explicit, predictable, no reliance on a
   proof, and a small change to the compiler.

## Decision

**`name: mut T` makes the parameter the caller's `mut` variable.** The
function reads and changes it (fields, elements, `push`, assigning a
whole new value), and the caller sees the result when the call returns,
including changes made before the function fails.

```fastc
fn add(p: mut Parser, node: int) -> int {
    p.nodes.push(node)
    p.pos += 1
    p.nodes.count() - 1
}

mut p = Parser(0, [])
add(p, 7)
```

1. **The argument** is a `mut` variable of the caller written as a
   plain name, or a `mut` parameter passed on. Method syntax works
   (`p.add(7)`). There is no mark at the call: like C interop's
   `mut [byte]`, the declaration says it, and the checker requires a
   `mut` variable, so a reader knows a non-`mut` binding never changes.
2. **Values stay values.** Only the variable passed changes. A copy
   taken before the call keeps what it had: the shared storage is
   copied when it is changed, as for any `mut` variable.
3. **Exclusive.** No other argument of the same call may hold a value
   that shares storage with the variable (`both(xs, xs)` is refused), so
   the callee never sees one value through two names. An argument that
   reads the variable into a scalar (an integer, a float, a `bool`, a sum
   type without fields) shares nothing: it is computed before the call,
   so `push(p, parse(p)?)` and `error(p, p.pos)` are allowed (amended
   2026-12-14, found by the SH2a parser; ADR 0072). Arguments and
   operands are read left to right, so an earlier one sees the variable
   from before a later one changes it: `pair(xs.count(), grow(xs))`,
   `p.text.byte_at(advance(p))` and `abs(n) + bump(n)` read `xs`,
   `p.text` and `n` before the call that changes them (fixed the same day: the C emitter used to read plain values after
   calls; `tests/golden/mut_params_order.fc`).
4. **Refused**, each with a help line:
   - an argument that isn't a variable (`add(b.items, 1)`, a literal) or
     a variable that isn't `mut`;
   - a lambda changing a captured variable ("a lambda can't change
     `xs`", as for `push`);
   - a function with a `mut` parameter used as a function value;
   - inside a region, a variable older than the region: what the callee
     stores in it would be freed with the region (O5's message);
   - `mut` with a default, on a record field, in an interface's
     function, on an `async fn`, and on a `Block[T]` (O6's blocks are
     used up exactly once; take one and return it).
5. **Generated C.** The parameter is a pointer, `Parser_t *p`, read and
   written as `(*p)`; the argument is `&p`. Nothing is retained or
   copied for the call.
6. **Facts.** A `mut` argument is a change to the caller's variable:
   the flow analysis marks it mutated at the call, O2's loops treat it
   as a write to the array a loop walks, O3 never moves it there
   (`` `p` is given to a `mut` parameter, which changes it in place ``),
   and the region check treats it as a change. The existing emitter
   proofs need no change: facts about scalars hold only for non-`mut`
   locals, and the array proofs give up at any call.
7. **Tooling, same batch:** `fastc symbols --json` gives each parameter
   `"mut": true|false`; `explain resources`, `--facts` and `--json` mark
   the parameter (`param p: read, mutated (mut)`); the agent quickstart
   has a section with an example and the refusals; capabilities and
   `stability.md` list `mut_parameters` as experimental (Preview since
   ADR 0070 batch 3); `fastc fmt`
   keeps the word. `mut` is already a keyword, so the editor grammar
   already highlights it.

## Validation (2026-12-14)

- Golden: `mut_params` (scalars, records, strings, maps, generic arrays,
  method syntax, reordered named arguments, passing on, swap, a failing
  call, a region, a loop, copies keeping their values), run in debug
  (AddressSanitizer, UBSan, leak tracker) and release builds;
  `err_mut_params`, `err_mut_param_region`, `err_mut_param_syntax` and
  `err_mut_param_block` for each refusal.
- The parser experiment above, with `fastc explain resources` showing 0
  retains in the parser's functions (4 before), and a clean debug run.
- The workspace tests: see the commit that lands this ADR for the run.

## Not decided here

- Fields and elements as arguments (`add(b.items, 1)`): needs
  exclusivity per path, not per variable.
- `mut` results, locals that alias a variable, and lifetimes.
- Owned parameters inferred by the optimizer (option 1). They remain
  worth measuring for code that doesn't use `mut`.
- **Stack overflow.** The experiment's recursive `eval` over a
  million-deep tree crashes with a segmentation fault and no
  diagnostic, in any build: Fastc has no recursion depth check. That is
  older than this ADR and needs its own. (Update 2026-12-19, next-batches
  6.8: release and `--fast` builds now end with `panic: stack overflow`
  and exit status 101, runtime/src/stack.c; there is still no depth
  limit, and debug builds report it through AddressSanitizer.)

## Consequences

- Functions can change caller state at the cost of a pointer, so a
  compiler, an interpreter or a simulation can be written in Fastc
  without copying its state on every change.
- One more thing a reader must know: a call may change a `mut` variable
  passed to it. Only `mut` variables can be, and the parameter says so.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its Validation section
and decision items 1–7, each is met:

- **Behaviour in debug (sanitizers, leak tracker) and release:**
  scalars, records, strings, maps, arrays, method syntax, reordered
  named arguments, passing on, swaps, a failing call whose changes the
  caller sees, a region and a loop, with copies keeping their values
  (`tests/golden/mut_params.fc`).
- **Order (item 3):** arguments and operands read left to right, scalars
  computed before the call (`tests/golden/mut_params_order.fc`).
- **Each refusal of item 4 has its message and help:**
  `tests/golden/err_mut_params.fc` (a literal and a field as the
  argument, a variable that isn't `mut`, two arguments sharing storage,
  a lambda's capture, a function value, an `async fn`, the last added
  in this revision), `err_mut_param_region.fc` (a variable older than
  the region), `err_mut_param_syntax.fc` (`mut` on a record field, with
  a default, in an interface's function)
  and `err_mut_param_block.fc` (a `Block[T]`).
- **The formatter keeps the word:** `crates/syntax/tests/fmt_constructs.rs`
  `tuple_assignment_and_mut_parameters` (`p:mut P` → `p: mut P`).
- **Tooling of item 7:** `examples/ownership/mut_parameters.fc`
  (`fastc examples mut-parameters`, run by
  `crates/cli/tests/embedded_examples.rs`).
- **Dependencies:** none on an experimental feature. The generic
  `push_both[T]` case in `mut_params.fc` is generics' part, and the
  `Block[T]` and function-value refusals only refuse; `fastc symbols`'
  `"mut"` key follows that command's level.
- **Not covered, as before:** recursion depth ("Stack overflow" above)
  is older than this ADR and not part of `mut` parameters.
