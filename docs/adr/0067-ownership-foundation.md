# ADR 0067: The ownership and lifetime foundation

- **Status:** Proposed 2026-12-13.
- **Date:** 2026-12-13
- **Builds on:** ADRs 0035–0037 (ownership in research continuations:
  final reads, live bits, borrowed inputs and owned results), ADR 0008
  (function values and their captures), ADR 0049 and 0050 (slices and
  views that share their source), ADR 0058 (generics, specialized per
  type), ADR 0059 (RI0's counters, RI2's `explain resources`, section 5
  items 1 and 2), ADR 0062 section 6 (scoped values), ADR 0064 section 4
  (reuse, borrowed parameters, last-use transfer), ADR 0066 section 1
  and its slices S2, S5 and S7, the
  [resource exhaustion contract](../resource-exhaustion-contract.md),
  `research/parameter-escape.md`, `research/ownership-default.md` and
  `research/semantic-storage.md`.

## Context

Three accepted ADRs need the same facts about values and none of them
may build its own. ADR 0064 needs reuse in place, borrowed parameters
and last-use transfer for numeric buffers. ADR 0062 section 6 forbids
transactions, cursors and secret memory until values can be kept from
outliving their scope. ADR 0066 needs escape facts for regions and
must-consume facts for owned blocks. ADR 0059 section 5 lists
escape analysis and reference-count elision as later milestones.

What the compiler does today:

- **One convention, applied locally.** The emitter (`own.rs`) gives
  every statement a frame of temporaries and every scope its locals,
  releases them at the end, and `take` moves an owned temporary or
  retains a borrowed value when it's stored. Parameters are borrowed:
  the callee retains only what it keeps. Results are owned. This is
  correct, and it decides each statement on its own, without knowing
  what comes after.
- **Facts exist only in corners.** `facts.rs` tracks non-negative
  integer locals (ADR 0012). `analysis.rs` does integer ranges.
  `effects.rs` collects syntactic may-effects. The continuation emitter
  (ADR 0035) has final-read transfer and live bits for frames.
  `FASTC_OWNERSHIP_TRANSFER` moves one fresh literal `[int]` out of a
  two-statement function. `research/parameter-escape.md` classifies
  parameters without proving anything.
- **What that costs,** in `fastc explain-c` for a function that sums an
  array, one that wraps it in a record, and a `main` calling both:
  - `for x in xs` over a borrowed parameter retains and releases the
    array as a snapshot, though nothing in the loop can change it;
  - `ys = xs` retains `xs` at its last use, then releases `xs` at the
    end of `main`, where moving it would cost nothing;
  - `[1, 2, 3].repeat(4)` builds the literal, repeats it, and frees the
    literal.

  RI0's baseline (`docs/performance/2026-12-13-resources-baseline.md`)
  shows the same at scale: `errors` does 1,000,000 retains, `map_field`
  50,001, and no optimized profile removes any of them.

## Decision

### 1. One analysis, in the checker, as facts

A backend-independent pass in `crates/check`, beside `analysis.rs` and
`effects.rs`, computes ownership facts over the checked HIR and stores
them in `HProgram`, one record per function. The emitter, the
continuation emitter, `fastc explain resources` and later checker rules
all read the same facts. None of them recomputes them. The continuation
emitter's private final-read logic (ADR 0035) moves onto these facts,
so there is still one ownership model.

Facts only ever remove work. Each one says that an operation the
current lowering performs is unnecessary. A function the analysis
can't finish, because it's over its budget or uses something unknown,
gets no facts and is lowered exactly as today.

### 2. The facts

For every value of a type that needs dropping (arrays, strings, maps,
records and sums holding them, handles, function values):

1. **Parameter mode.** Each parameter is *read*: only read, never
   stored, returned, captured or passed where it's kept. Otherwise it's
   *kept*. Read parameters need no retain anywhere in the callee,
   including loop snapshots.
2. **Last use.** For each use of a local, whether no later use can
   follow on any path, with branches and `match` arms handled
   separately. A use inside a loop isn't last while the loop can
   repeat. A failure leaving the function (`?`, `fail`) is a path like
   any other. A panic needs no cleanup, since the process ends.
3. **Uniqueness.** Whether a value is known to have one reference at a
   point: freshly built, and every alias made since is dead. A unique
   value can be changed in place with no copy-on-write check, and a
   unique dead value's memory can be reused for a new value of the
   same shape (Perceus-style reuse, ADR 0064 section 4). The run-time
   count check stays wherever uniqueness isn't proved.
4. **Escape.** Whether a value built in a scope can outlive it: returned,
   stored somewhere older (a field, element or entry of an outer value),
   captured by a function value (ADR 0008 point 4), passed to a kept
   parameter, or given to C (ADR 0042) as a handle or a kept buffer.
   Each escape records where it happens, for diagnostics.
5. **Live at exit.** For each path out of a scope, which owned values are
   still live. This is what ADR 0066's regions free at the end of the
   block, and what its owned blocks must have consumed.

Slices (ADR 0049) and string views (ADR 0050) are aliases of their
source for every fact. A view keeps its source alive, and writing
through either one needs the other dead or a copy.

### 3. How it is computed

- **Within a function:** fastc's HIR is structured, so liveness and last
  use are a backward pass over blocks, with branches joined and loops
  iterated to a fixed point over finite sets of locals. Uniqueness and
  escape are forward passes over the same structure. Lambdas passed to
  pipelines are specialized into their caller (ADR 0008) and analysed
  in it. A lambda stored as a function value is a capture, and its
  captures escape.
- **Across functions:** parameter modes are computed bottom-up over the
  call graph, a strongly connected component at a time. Recursion
  starts from *read* and moves to *kept* until nothing changes, which
  always terminates because modes only move one way. A call to C, or
  through a function value whose target isn't known, keeps every
  argument. Generic functions are analysed per specialization (ADR
  0058), as they are emitted.
- **Whole program.** `run`, `check` and `build` compile whole programs,
  so the facts are whole-program. The experimental per-module commands
  get no cross-module facts until a module interface can carry
  parameter modes, which a later revision decides.
- **Budgets.** Every pass is bounded in nesting depth, locals and
  iterations, like ADR 0035's verification limits. A function over a
  budget gets no facts, and `explain resources` says which budget
  stopped it.

### 4. Using the facts changes no meaning

What a program prints, its failures and their order, and its effects
are the same with and without the facts. The canonical profile
(`FASTC_OPT_PROFILE=canonical`) ignores them, so every program has a
reference lowering. Each use of the facts in the emitter is a separate
switch in `optimization-inventory.md`, with a canonical path,
engagement and rejection tests and a sabotage check, under the
inventory's promotion policy. Eliminated allocations follow the
resource exhaustion contract: the size checks they would have made
stay.

### 5. How the facts are checked

- **Debug builds check the claims at run time.** Before an in-place
  write the analysis called unique, a debug build checks the count is
  one; at the end of a function with read parameters, it checks their
  counts are what they were on entry. A failed check panics with
  "ownership fact violated (compiler bug)". The leak tracker catches
  missed and doubled releases, as it does today.
- **Differential runs:** RI0 (`bench/resources.py`) already requires the
  canonical and auto profiles to print the same output. It gains a
  second check: on no workload does auto make more allocations,
  retains, releases or clones than canonical.
- **Sabotage:** each slice's tests include a fact deliberately made
  wrong, which a debug check or a golden test must catch.

### 6. Reporting: `fastc explain resources`

ADR 0059's RI2 is the first consumer. `fastc explain resources app.fc`
(experimental, with `--json`, `"schema":"fastc.resources.v1"`) lists
for each function:
- its parameter modes;
- every retain, release, copy-on-write check and allocation the
  generated code still performs, each with its line and the fact that
  failed: "`xs` is retained at line 19: used again at line 20";
- the budget that stopped the analysis, if one did.

It reports what the compiler decided and predicts no timings. The same
reasons become the diagnostics when ADR 0066's `borrow`, regions and
resource contracts turn a missing fact into an error.

### 7. Order of implementation

Each slice is accepted in a revision of this ADR, with RI0's counts
before and after, and enters as Experimental (ADR 0065).

| Slice | What | Exit check |
| --- | --- | --- |
| O1 | The facts and `fastc explain resources`; no change to generated C | For the Context's example, `explain` names the loop snapshot, the retain at `ys = xs` and the freed literal, with their reasons; facts are golden-tested on fixtures written by hand |
| O2 | Read parameters and loop snapshots: no retain for a read parameter, no snapshot over an array the loop can't change; ADR 0066's `borrow` checked | RI0: a function summing an array parameter does zero retains per call |
| O3 | Last-use transfer, path-sensitive, replacing `FASTC_OWNERSHIP_TRANSFER` | `ys = xs` at its last use moves; the restricted transfer and its switch are retired |
| O4 | Uniqueness and reuse in place | ADR 0064 section 4's exits: `t = t.map(f)` 1,000 times over 1M floats makes one allocation in total; `t.set` constant in n |
| O5 | Escape as a checker rule: scoped values (ADR 0062 section 6) and ADR 0066's regions | An escaping value is refused, with the path it escapes by |
| O6 | Live at exit as a checker rule: ADR 0066's owned blocks | A path dropping a block, using it after `free` or freeing it twice is refused |

O1 to O4 change only cost. O5 and O6 add errors to programs that use
new constructs, never to existing programs.

## Not decided here

- An owned-parameter calling convention, where a caller passing a value
  at its last use hands it over and the callee keeps it with no retain.
  It changes generated C signatures (not covered by any compatibility
  promise, ADR 0065), and O3's revision decides it on measurements.
- Facts across separately compiled modules.
- Atomic reference counts. Counts stay non-atomic while fastc runs one
  thread per worker process; the concurrency contract decides what
  happens if values cross threads.
- Whether `explain resources` also reports the C compiler's own removal
  of operations. RI0's counters count what the generated code asks
  for, before the C optimizer.

## Consequences

- ADR 0064 section 4, ADR 0062 section 6 and ADR 0066 S0 are met by this
  ADR, with no second model in any of them.
- Until O2, nothing gets faster: O1 only makes the remaining cost
  visible, with reasons.
- Every later ownership optimization is a switch with a reference path,
  run-time checks in debug builds and a counted effect in RI0.
- `FASTC_OWNERSHIP_TRANSFER` and the parameter-escape classifier are
  retired by O3 and O2.

## Rejected alternatives

- **Rust-style lifetimes and borrow annotations in source.** Fastc keeps
  value semantics; the facts are inferred. The one annotation ADR 0066
  allows, `borrow`, asks for a check and changes no meaning.
- **Analysis inside the emitter**, extending `own.rs`. The checker needs
  the same facts for O5 and O6's errors, and `explain` needs them
  without generating C.
- **Relying on the C compiler** to remove retain and release pairs. It
  can't see through a release that may free, or across calls, and it
  can't report why it left one in.
- **A garbage collector or deferred counting.** It contradicts ADR 0059's
  pay-for-what-you-use runtime and fastc's deterministic release.
