# ADR 0008: Functions as values

- **Status:** Proposed. Accept before phase 6, whose router is the first
  program that needs it.
- **Date:** 2026-12-06

## Context

ADR 0007 lets a function be passed to a parameter and nothing else. A
router wants a table of handlers, an event loop wants a callback per
connection, and a library wants a strategy argument it keeps for later. All
of these store a function.

Helix stored functions as runtime closures. Its JIT compiled a loop only if
it could name the function called inside it, so a loop calling a function
value ran in the interpreter: 72× slower than inlining (Helix ADR 0026).
Helix found this after its libraries were written. It chose to specialize at
the call site but never built it.

fastc compiles the whole program to one C file, so it knows every lambda
and every named function that can become a value of a given function type.

## Decision

1. **`fn(A) -> R` is a type like any other.** It can be a variable, a
   field, an array element, a tuple part, an optional or a return value. A
   lambda or a function name becomes a value of that type wherever one is
   expected.
2. **Defunctionalized, not a pointer.** For each function type, the
   compiler lists every lambda and named function the program turns into
   that type. A value is a tag naming one of them, plus the values that
   lambda reads, stored like a sum type's variant fields. Calling a value is
   a `switch` on the tag whose cases are direct calls with the body
   inlined, which the C compiler can see through.
3. **Known calls stay direct.** Where the value is known at compile time (a
   lambda passed straight to a parameter, ADR 0007), there is no tag: the
   call is specialized as it is today. The tag only exists for values that
   are stored.
4. **Captures are copied when the value is made**, and are read-only, as in
   ADR 0007. A function value is a value: copying it never shares changes.
5. **No `==` and no ordering on functions.** `print` shows the type, such as
   `fn(int) -> int`.
6. **A function type can contain itself** through a capture (a handler that
   keeps the next handler). Such a capture is held behind a reference count,
   as an array is, so the type has a size.

## Rejected alternatives

- **Function pointer plus environment** (C, Rust's `dyn Fn`, Go). It's the
  general answer, but no call through it can be inlined, and that cost is
  Helix's 72×.
- **Specializing only, never storing** (ADR 0007 forever). A router would
  have to be one big `match` written by hand, and library authors would
  learn the same lesson Helix's did: callbacks are a trap.
- **Guarded indirect calls** (Helix ADR 0026, option c): a pointer call plus
  a check that it's the expected function. It needs one calling convention
  shared by every specialization, and Helix judged it the most fiddly
  option.

## Consequences

- The set of functions behind a type is closed per program. That holds
  while the program compiles to one C file; separate compilation (roadmap
  phase 3 measures whether it's needed) would need an ADR revisiting this.
- A call through a value with many possible functions is a large `switch`.
  The exit check measures it: a router dispatching to 20 handlers, and a
  kernel calling a stored function in its inner loop, must each stay within
  1.2× of the same code with direct calls.
- Code size grows with the number of lambdas per function type, not with
  the number of calls.
