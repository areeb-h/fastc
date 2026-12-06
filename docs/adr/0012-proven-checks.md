# ADR 0012: Checks the compiler proves can't fail

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Every overflow, bounds and NaN check stays in fastc's programs; the
compiler only drops a check where it proves the check can't fail, so the
program behaves exactly as with it. Bounds checks in range loops and
`n - 1` after `n < 2` already work this way.

k5 (Monte Carlo pi) runs at 1.98× C. Its loop is

```
if x * x + y * y < 1.0 {
    hits += 1
}
```

and the branch is taken at random, 78% of the time. C compilers turn it
into a branch-free add, but only when nothing else happens inside it.
fastc's `<` checks for NaN on its false path, and `hits += 1` checks for
overflow, and either check keeps the branch. Measured by editing the
generated C: removing either check alone changes nothing (0.50 s);
removing both gives C's time (0.26 s).

Moving the NaN check out of the branch (always test for NaN, then
compare) made k5 41% faster and k2 6% slower: gcc then compares twice per
iteration of k2's loop. So the checks must go where they provably can't
fire, not move.

## Decision

1. **A float comparison whose operands can't be NaN is a plain C
   comparison.** The compiler bounds |v| for a float expression:
   - a literal is its own bound; `n.to_float()` is at most 2⁶⁴;
   - `-a` keeps `a`'s bound; `a + b` and `a - b` add the bounds; `a * b`
     multiplies them; `a / c` with a nonzero literal `c` divides by |c|;
   - an immutable local has its value's bound;
   - anything else (a call, a mutable local, division by a variable) has
     none.

   Rounding is monotonic, so a value never exceeds its bound computed in
   floats. A finite bound means every step was finite arithmetic, which
   can't make NaN; then `<`, `<=`, `>` and `>=` need no check.
2. **A counter in a range loop is checked once, before the loop.** In
   `for i in a..b` (or `a..=b`), an `int` local declared before the loop
   whose only changes inside it are `x += k`, with `k` a positive literal,
   grows by at most K per iteration, where K is the sum of those `k`s. If
   the loop has no inner loop, a test before it (`x + K × iterations`
   fits in an `int`) chooses a copy where those additions are plain.
   This shares the copy, and its rules, with hoisted bounds checks: no
   calls in the loop, and one guard.
3. **The other copy keeps every check**, so when the test fails the
   program still panics exactly where it would have.

## Rejected alternatives

- **Always checking NaN before comparing.** It makes k2 6% slower with
  gcc, which doesn't merge the two compare instructions (clang does).
- **Interval analysis for every int and float.** It would prove more, but
  it's a large pass, and no benchmark needs more than these two rules yet.
  A new rule comes with the benchmark that needs it.
- **Wrapping or unchecked counters.** A counter that overflows is a bug
  fastc reports; the guard keeps it reported.

## Consequences

- k5's loop compiles to the same branch-free code as C's.
- The proofs are in the emitter (`emit_c/src/facts.rs`, `bounds.rs`), next
  to the other dropped checks, and a golden pins each: a comparison of
  bounded values, a counter that fits, and a counter whose guard fails and
  still panics at the right line.
