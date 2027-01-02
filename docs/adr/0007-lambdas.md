# ADR 0007: Lambdas

- **Status:** Accepted. Point 3 ("they don't escape") is superseded by
  [ADR 0008](0008-function-values.md), accepted 2026-12-12.
- **Date:** 2026-12-06

## Context

`map`, `filter`, `reduce` and `sort_by` need functions as arguments. Helix
measured calling a function passed as a value at 72× the cost of inlining
it (Helix ADR 0026), and a C function pointer doesn't inline. Design §4
fixes the syntax and §7 asks for specialization at each call.

## Decision

1. **Syntax:** `x => x * 2`, `(acc, x) => acc + x`, and `it` for exactly one
   implicit parameter: `xs.filter(it > 0)`. Two or more parameters are
   always named. A lambda's body is one expression; anything longer is a
   named function.
2. **Where they go:** a lambda, or the name of a function, is only an
   argument to a parameter of function type: a builtin's
   (`map`, `filter`, `reduce`, `any`, `all`, `find`, `sort_by`) or a user
   function's, written `f: fn(int) -> int`.
3. **They don't escape.** A function-typed parameter can be called, or passed
   on to another function-typed parameter, and nothing else: it can't be
   stored in a variable, field or array, or returned. Storing functions is a
   later ADR (a router can `match` on the path meanwhile).
4. **Captures are read-only.** A lambda reads the variables around it and
   can't assign to them. It can't use `?`, `return`, `break` or `continue`:
   control never leaves a lambda except by its value or a panic.
5. **Compilation:** every call that takes a lambda is specialized. A builtin
   becomes a loop with the lambda's body inlined in it. A user function is
   compiled once per distinct function argument, with the lambda's captured
   values passed as hidden parameters; recursion that passes the same
   function on reuses that copy. The copies' size together is bounded,
   counting what each call passes, also to a copy that is there
   (`COPY_TEXT` in `crates/check/src/specialize.rs`). No closure or function pointer exists at
   run time.

```
fn twice(x: int, f: fn(int) -> int) -> int = f(f(x))

limit = 10
small = xs.filter(it < limit)
total = xs.reduce(0, (acc, x) => acc + x)
by_score = players.sort_by(p => (-p.score, p.name))
y = twice(3, it + limit)
```

## Rejected alternatives

- **Closures as runtime values.** Every call through a pointer; Helix's 72×.
- **Mutable captures.** An inlined builtin could allow them, but a
  specialized user function receives its captures by value, so the rule
  would depend on the callee. A `mut` accumulator is `reduce` or a loop.
- **Block bodies with `return`.** Whether `return` leaves the lambda or the
  function around it is a question every reader would have to answer.

## Consequences

- Code size grows with the number of distinct lambdas passed to a user
  function, as with C++ templates. Builtins inline exactly once per call.
- The compiler gains a specialization step: instances are keyed by
  (function, function arguments).
