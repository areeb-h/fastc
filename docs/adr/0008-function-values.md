# ADR 0008: Functions as values

- **Status:** Accepted 2026-12-12, after a revision for the compiler as
  it is now (see "Revised"). Slice 1 implemented (experimental); see
  "Implementation status".
- **Date:** 2026-12-06

## Context

ADR 0007 lets a function be passed to a parameter and nothing else. A
router wants a table of handlers, an event loop wants a callback per
connection, and a library wants a strategy argument it keeps for later. All
of these store a function. `std.http` (ADR 0046) takes one handler for
that reason, and its route-table design waits on this ADR.

Helix stored functions as runtime closures. Its JIT compiled a loop only if
it could name the function called inside it, so a loop calling a function
value ran in the interpreter: 72× slower than inlining (Helix ADR 0026).
Helix found this after its libraries were written. It chose to specialize at
the call site but never built it.

fastc compiles the whole program, std modules included, to one C file, so
it knows every lambda and every named function that can become a value of
a given function type.

## Decision

1. **`fn(A) -> R` is a type like any other.** It can be a variable, a
   field, an array element, a tuple part, an optional, a map value or a
   return value. A lambda or a function name becomes a value of that type
   wherever one is expected. Function types are structural:
   `fn(int) -> int` is the same type in every module.
2. **Defunctionalized, not a pointer.** For each function type, the
   compiler lists every lambda and named function the program turns into
   a value of that type. A value is a tag naming one of them, plus the
   values that lambda reads, stored like a sum type's variant fields.
   Calling a value is a `switch` on the tag whose cases are direct calls,
   which the C compiler can inline.
3. **Known calls stay direct.** Where the value is known at compile time (a
   lambda passed straight to a parameter, ADR 0007), there is no tag: the
   call is specialized as it is today. The tag only exists for values that
   are stored. A stored value passed to a function-typed parameter gives
   that function one more specialization, which calls through the tag.
4. **Captures are copied when the value is made,** and are read-only, as
   in ADR 0007. A function value is a value: copying it never shares
   changes. Captured values are reference-counted like a record's fields,
   so a stored handler that captures a `Db` keeps that connection open for
   as long as the handler lives, and closes it after.
5. **No `==`, no ordering and no hashing on functions,** nor on any type
   holding one, as with handles (ADR 0042): a record with a function field
   can't be compared or be a map key. `print` shows the type, such as
   `fn(int) -> int`.
6. **A function type can contain itself** through a capture (a handler that
   keeps the next handler). Such a capture is held behind a reference count,
   as an array is, so the type has a size.
7. **Function values can't fail or suspend, in this ADR.**
   - Function types have no `fails` clause today. A function written
     `-> R fails E` can't become a value; a handler reports failure in its
     result, as `std.http` handlers do. Failing function types are a later
     ADR, because `?` through a stored call must name its error types.
     (ADR 0054 added them on 2026-12-12.)
   - A function the checker infers may suspend (concurrency contract) can't
     become a value, with an error naming the function, until the
     suspension model says how a call through a tag suspends.
8. **Exports.** An exported function may take or return a function value,
   and an exported record may hold one. A module's interface key encodes
   function types structurally, so changing a handler's type rebuilds its
   users.

## Revised

The 2026-12-06 text predates handles, modules, std modules, typed
failure and inferred suspension. This revision adds:

- map values and structural identity across modules (point 1);
- what a stored value passed to a parameter compiles to (point 3);
- reference-counted captures, and that they keep handles open (point 4);
- refusing `==`, ordering and hashing on types holding functions (point 5);
- no failing or suspending function values yet (point 7);
- exports and interface keys (point 8).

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
- **Failing function values now.** `fn(A) -> R fails E` would let a handler
  use `?`, but every call through a value would then need its error set
  known where the value is made. `std.http` doesn't need it, so it waits
  for a workload that does.

## Consequences

- ADR 0007's third point ("they don't escape") is superseded when this is
  accepted. ADR 0007's status will say so, and its text stays as written.
- The set of functions behind a type is closed per program. That holds
  while the program compiles to one C file; separate compilation would
  need an ADR revisiting this.
- A call through a value with many possible functions is a large `switch`.
  The exit check measures it: a router dispatching to 20 handlers, and a
  kernel calling a stored function in its inner loop, must each stay within
  1.2× of the same code with direct calls.
- Code size grows with the number of lambdas per function type, not with
  the number of calls.
- Implementation comes in slices, each with goldens under the sanitizers:
  values in locals, fields, arrays, optionals and returns first; then
  self-containing types (point 6); then exports across modules. Tooling
  (`fastc agent`, the capability manifest, the VS Code grammar) changes
  with the first slice.

## Implementation status

Slice 1, 2026-12-12 (experimental):

- `fn(A) -> R` is a type anywhere: locals, fields, arrays, maps, optionals
  (written `(fn(int) -> int)?`, since `fn(int) -> int?` returns `int?`)
  and returns. A lambda or a function's name becomes a value where that
  type is expected, and `f = double` also works.
- A call through a value goes through a name or a field: `f(x)`,
  `r.handler(x)`. Calling any other expression (`make()(x)`) is a parse
  error whose help says to bind it first.
- `crates/check/src/defunc.rs` lowers values after specialization. Each
  function type becomes a sum type with one variant per distinct lambda,
  holding what the lambda reads, and a dispatch function that matches on
  the variant and runs the lambda's body in place. The emitter compiles
  that match as a C `switch`. Function values print as their type
  (`FcType.opaque`).
- Point 3: a value passed to a function parameter specializes it once,
  calling through the value. A value computed by an expression
  (`apply(greeter("hi"), x)`) is computed once, before the call. A
  function parameter that is stored (`Route(path, handler)`) is stored as
  the value passed, not wrapped again.
- Refused: `==`, ordering and map keys on types holding functions;
  functions that can fail as values; a module's function as a value
  (`x => m.f(x)` instead); a function holding a value of its own type,
  like `x => f(x) + 1` with `f: fn(int) -> int` (point 6, slice 2); and,
  in the experimental timer pipeline, the only place a call can suspend,
  a function value that may suspend (point 7).
- Generated names can't meet a program's own: the sum types are
  lowercase (`fcfn0_t`) where user types start uppercase, and the
  dispatch functions take a prefix no function of the program starts
  with.
- Tests: `tests/golden/fn_values.fc` under ASan, UBSan and the leak
  tracker, plus release; `err_fn_values` and `err_fn_self` for refusals.

Informal measurements, not the exit check: gcc, release, one WSL2 machine,
best of three runs. A kernel calling a stored function 200M times takes as
long as with direct calls (0.58 s against 0.58 s). A router picking one of
20 handlers from a 4096-entry pseudo-random key list, 100M times: 0.75 s
through `[fn(int) -> int]`, 0.66 s through the same table holding ints
and a `match` of direct calls (1.14×), and 0.59 s with the `match` and no
table (1.28×). The exit check still needs its script in `bench/`, with gcc
and clang.

Next: slice 2 (self-containing function types, point 6), then slice 3
(exports with interface keys, point 8).
