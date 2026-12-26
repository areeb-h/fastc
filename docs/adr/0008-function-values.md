# ADR 0008: Functions as values

- **Status:** Accepted 2026-12-12, after a revision for the compiler as
  it is now (see "Revised"). Slice 1 implemented (experimental); see
  "Implementation status". Exit benchmark met 2026-12-18, slices 2 and 3
  deferred (see "Revision, 2026-12-18"). Preview since 2026-12-19
  (ADR 0119, ADR 0070 batch 5).
- **Revised by:** ADR 0133 section 4 (2026-12-26): a module's function is
  a value, and the value of any expression can be called.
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
and clang. (Superseded: the revision of 2026-12-18 below is the exit
check, on another machine and with other handlers.)

Next: slice 2 (self-containing function types, point 6), then slice 3
(exports with interface keys, point 8). (Both deferred by the revision
of 2026-12-18.)

## Revision, 2026-12-18: the exit benchmark, met

**The check.** `bench/function_values/run.py` (method in its README)
builds each program with GCC and with Clang through `fastc build`, checks
that the programs of a group print the same answer, and times 30 rounds,
pinned to one CPU. A verdict is met when the 95th percentile of the
per-round ratios is at most 1.20, missed when the 5th is above it, and
inconclusive otherwise. The kernel is 200M calls of `k.step(…)`, a
field chosen at run time from three functions, against `step` called by
name. The router is 100M requests over a fixed-seed 4096-entry key
sequence, one of 20 handlers each, through a `[fn(int) -> int]` indexed
by the key, against the plain `match` on the key calling the handlers by
name. The owner chose that baseline over a table of ints and a `match`,
which reads memory as the array of values does.

**Results**, on a 4-vCPU Intel Xeon at 2.10 GHz (KVM guest, Linux
6.18.44, shared: load average 8 to 18), GCC 13.3.0 and Clang 18.1.3, at
`10ec997`. Median of the round ratios, wall time, with the 5th–95th
percentile; CPU time agrees (`docs/performance/2026-12-18-function-values.md`,
raw samples beside it):

| | GCC | Clang |
|---|---|---|
| kernel | 0.99 (0.92–1.10) met | 0.99 (0.95–1.04) met |
| router | 0.96 (0.90–1.06) met | 1.05 (0.99–1.15) met |

Before `10ec997` the router missed under Clang: 1.18 (1.11–1.34) in wall
time, 1.18 (1.15–1.21) in CPU time, measured the same way. `perf` doesn't
run on this kernel, so there are no cycle counts.

**What changed to meet it.** The router's `switch` was already a jump
table inlined into the loop. What it added to the plain `match` was one
dependent load before the indirect jump: the key, then the value's tag,
then the table, against the key, then the table. With 20 handlers in a
random order nearly every jump is mispredicted, and the processor waits
on that chain each time. So, extending point 2:

- A function type with five or more functions (where GCC and Clang build
  jump tables, `defunc::ENTRY_VARIANTS`) gets an entry function per
  function from the checker, running that function's body alone. Its
  values keep, beside the tag, a pointer to their entry, set by the
  variant's constructor and nowhere else, and its dispatch function calls
  through that pointer. The tag stays what the runtime reads to print,
  copy and release a value.
- This is not the rejected "function pointer plus environment": the set
  of functions is still closed and known, a value is still a tag and the
  values its function reads, and where the C compiler sees which value it
  is, the call is direct and inlined. A type with four or fewer functions
  keeps the `switch`, which the C compiler can lift out of a loop (a
  pointer call measured 1.09× there, informally). A type whose dispatch
  is compiled as a stackless frame (ADR 0107), or has an `__into`
  version, keeps the `switch` too.
- A dispatch `switch` naming every variant, and an entry's match on its
  own variant, end in `default: __builtin_unreachable();`, since only
  the lowering makes these values. It traps under the sanitizers. As
  code in `crates/emit_c` that leaves out a check (the C compiler's range
  check before the jump table), it needs the security review of
  `docs/security-guidelines.md` section 8 before merging to `main`.
  (Superseded by the hardening below: the default now traps.)
- Programs without function values get the same C.
- Tests: `tests/golden/fn_values_entries.fc` (five or more functions of a
  type, capturing, returning nothing and failing, and a four-function
  type beside them), `crates/emit_c/tests/function_dispatch.rs`.

**Slices 2 and 3 are deferred**, not part of the first Preview:

- Slice 2, point 6 (a function type containing itself through a
  capture) needs a capture held behind a reference count, a new layout
  for the lowered sum type and its runtime release. No workload measured
  so far needs it: a router, a callback table and a strategy argument
  don't. Until it lands, such a lambda is refused with a message naming
  point 6 (`err_fn_self.fc`).
- Slice 3, point 8 (exports with interface keys) depends on the module
  contract, which ADR 0070 leaves experimental pending its own audit.
  Exported functions already take and return function values, since the
  program compiles to one C file. What waits is a module's function as a
  value, refused with a help naming `x => m.f(x)`, and interface keys
  that encode function types, which nothing verifies yet.
- Both refusals are settled behaviour: a program that compiles now keeps
  compiling when they land.

With the exit check met, `function_values` is eligible for Preview
(ADR 0070, section 5). Its level in `docs/capabilities-v1.json` and
`docs/stability.md` doesn't change here: the promotion is its own batch.

### Hardening after the security review, 2026-12-18

The review of `10ec997` found no Fastc program that makes a function value
with a tag no function has or an entry that isn't its tag's, and
recommended hardening, which `8ad24e0` does:

- The default of a dispatch `switch` naming every variant, and of an
  entry's match on its own parameter (only that match, of the entry's
  own type), is `FC_FN_TAG_INVALID` (`runtime/include/fastc/rt.h`): in
  debug builds a panic saying an invalid function value tag was reached,
  a compiler bug, with the location and the C function; in release
  builds `__builtin_trap()`, which keeps one compare and branch before
  the jump table instead of leaving the range check out.
- In debug builds the dispatch of a type holding its entry first checks
  that the stored entry is its tag's entry (a table of the entries by
  tag), so a tag out of range, another function's entry and a NULL entry
  each panic with the location. Release builds call through the entry
  unchecked, as before: no release cost.
- A type holding its entry gets an entry for its zero value
  (`fcfnN_zero_entry`), which panics and is never called; the zero values
  of the type, and of records, sums (in their first variant) and tuples
  holding it inline, hold it, and an unwound resumable function returns
  its type's zero value rather than zeroed bytes. So no value the
  compiler makes holds a NULL entry.
- Tests: `crates/cli/tests/function_entries.rs` (generated C changed
  before compiling, to show each debug panic and the release trap; a
  dispatch that can suspend keeping its `switch`; a value held across
  each cancelled resume point; one entry type captured by another),
  `crates/emit_c/tests/function_dispatch.rs` (the check, the zero values,
  separate translation units holding no entries).

**The bound still holds with the trap** (`bench/function_values/run.py
--runs 30`, the same machine, pinned to CPU 3, load average median 8.6,
at `8ad24e0`; wall time, 5th–95th percentile; CPU time agrees,
`docs/performance/2026-12-18-function-values.md`):

| | GCC | Clang |
|---|---|---|
| kernel | 1.00 (0.94–1.04) met | 1.01 (0.98–1.09) met |
| router | 0.96 (0.88–1.00) met | 1.05 (0.96–1.10) met |

So the trap is kept; `__builtin_unreachable()` would have been kept only
if the trap missed the bound and it met it, and it was not measured
again.

**What remains.** A function value's entry is a code pointer, and it lives
wherever the value does: in arrays, maps, records and captures on the
heap. Only the variant's constructor writes it, and no Fastc program
writes a value's bytes otherwise, so a wrong entry needs memory
corruption from outside the language (C reached through `extern`, or a
compiler or runtime bug). A release build calls whatever entry is stored,
as C calls a function pointer; it has no control-flow integrity check.
Types with four or fewer functions hold no pointer, and their release
dispatch traps on any tag it doesn't know.

## Preview, 2026-12-19 (ADR 0119)

`function_values` is Preview (ADR 0070 batch 5). The language spec's
section "Generics, interfaces and function values" states what this ADR
decides, and its "Evaluation order" a call through a value: the
arguments left to right, then the function
(`tests/golden/fn_values_order.fc`). The audit's probes found a lambda
reading a `mut` parameter (ADR 0073), kept as a value, that didn't read
the value it captured; it does now (`d6ae888`,
`tests/golden/fn_values_captures.fc`), as point 4 says. Slices 2 and 3
stay deferred, their refusals settled, as the revision of 2026-12-18
says. `examples/types/handlers.fc` is embedded as
`fastc examples handlers`.
