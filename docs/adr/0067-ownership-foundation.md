# ADR 0067: The ownership and lifetime foundation

- **Status:** Accepted 2026-12-13, after review, as revised: the facts
  kept distinct (section 2), proof failure handled by purpose (section
  4), destruction order preserved (section 5), reuse and verification
  defined by the property claimed (sections 6 and 7). Accepting it
  specifies the foundation. It doesn't mean any slice's prerequisites
  are met: each slice is accepted in a revision of this ADR, with RI0's
  counts, before its code. O1 implemented 2026-12-13, experimental (see
  "O1 as implemented"). O2 proposed 2026-12-13 (see "O2 as proposed"),
  not yet accepted.
- **Date:** 2026-12-13
- **Builds on:** ADRs 0035–0037 (ownership in research continuations:
  final reads, live bits, borrowed inputs and owned results), ADR 0008
  (function values and their captures), ADR 0042 (handles and their
  destructors), ADR 0049 and 0050 (slices and views that share their
  source), ADR 0058 (generics, specialized per type), ADR 0059 (RI0's
  counters, RI1, RI2's `explain resources`, section 5 items 1 and 2),
  ADR 0062 section 6 (scoped values), ADR 0064 section 4 (reuse,
  borrowed parameters, last-use transfer), ADR 0066 section 1 and its
  slices S2, S5, S7 and S8, the
  [resource exhaustion contract](../resource-exhaustion-contract.md),
  `research/parameter-escape.md`, `research/ownership-default.md` and
  `research/semantic-storage.md`.

## Context

Three accepted ADRs need the same facts about values and none of them
may build its own. ADR 0064 needs reuse in place, borrowed parameters
and last-use transfer for numeric buffers. ADR 0062 section 6 forbids
transactions, cursors and secret memory until values can be kept from
outliving their scope. ADR 0066 needs escape facts for regions and
must-consume facts for owned blocks. ADR 0059 section 5 lists escape
analysis and reference-count elision as later milestones.

What the compiler does today:

- **One convention, applied locally.** The emitter (`own.rs`) gives
  every statement a frame of temporaries and every scope its locals,
  and releases them at the end. `take` moves an owned temporary, or
  retains a borrowed value when it's stored. Parameters are borrowed:
  the callee retains only what it keeps. Results are owned. This is
  correct, and it decides each statement on its own, without knowing
  what comes after. A local is released at the end of its scope, not at
  its last use, so **a dead alias still holds its count until then.**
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
continuation emitter, `fastc explain resources`, RI1's fusion and later
checker rules all read the same facts. None of them recomputes them,
and none keeps a second ownership model. The continuation emitter's
private final-read logic (ADR 0035) moves onto these facts.

No source syntax is added for this. The one annotation ADR 0066 allows,
`borrow`, asks for a check and changes no meaning.

### 2. Distinct facts

The analysis keeps these apart, because each can hold without the
others: a dead alias may still hold a count, and a value with one count
may still be borrowed.

| Fact | Question it answers | Computed over |
| --- | --- | --- |
| Liveness | Can this binding be used again on some path from here? | Bindings, per use site |
| Ownership | Which binding or temporary is responsible for releasing this reference, and where does the current lowering release it? | References |
| Aliasing | Which bindings, fields, elements, captures and views may refer to the same storage? | Storage |
| Uniqueness | Is there exactly one counted reference to the storage here, counting dead bindings the lowering hasn't released yet? | Storage, per program point |
| Exclusivity | Can the storage be changed here: unique, and no live uncounted reference (a borrowed parameter, a loop over it, a view) conflicts? | Storage, per program point |
| Escape | Can a reference outlive its permitted scope, and by which path? | References, per scope |
| Live at exit | Which owned references are still live on each path out of a scope? | Scopes |

The types this covers are those that need dropping: arrays, strings,
maps, records, tuples and sums holding them, optionals of them,
handles (ADR 0042) and function values. A record or collection holding
any of these is followed field by field and element by element: a
reference inside an aggregate is aliased, kept or escaped like a
top-level one. Slices (ADR 0049) and string views (ADR 0050) are
aliases of their source, and keep it alive.

### 3. Parameters: modes, mutation and invalidation

Each parameter gets a mode, *read* or *kept*. *Kept* means stored,
returned, captured, or passed where it's kept. Mode alone doesn't make
borrowing safe, so three more facts are tracked separately, per
parameter and per call:

- **Mutation:** whether the callee changes the argument's storage,
  directly or through a reference nested in it. Value semantics make a
  change copy first today; the fact records where.
- **Invalidation:** whether anything during the call can release or
  replace storage the borrow depends on: a write to the place the
  argument came from, a call that may do so, a callback, or a foreign
  call.
- **Unknowns:** a call to C (ADR 0042), or through a function value
  whose target isn't known, is treated as keeping, mutating and
  invalidating everything reachable from its arguments. A suspension
  point (a continuation's wait, ADR 0035) counts as an unknown call for
  everything live across it.

A parameter may be passed borrowed, with no retain, only when it is
*read*, not mutated, and not invalidated for the whole call.

### 4. When a proof isn't available

How the analysis fails depends on what the fact is for:

| Purpose | When the fact can't be proved |
| --- | --- |
| Optimization (O2–O4, RI1) | No fact: the canonical lowering, exactly as today |
| Borrow check (`borrow`, ADR 0066 S2) | The annotation is an error, naming what couldn't be proved |
| Escape safety (regions, scoped values: O5) | The construct is refused |
| Must-consume (owned blocks: O6) | The construct is refused |
| Resource contracts (ADR 0066 S8) | The contract is refused |

So existing programs never gain an error from a budget, while a new
construct that relies on a proof never compiles without one.

Failure propagates conservatively. A function the analysis can't finish,
because of a budget or an unknown, gets a pessimistic summary: every
parameter *kept*, mutated and invalidated. Its callers analyse against
that summary, never against an optimistic guess. Within a recursive
component, if any function fails, every function in the component gets
the pessimistic summary.

**Budgets** bound nesting depth, locals, use sites and fixed-point
iterations, like ADR 0035's verification limits. `explain resources`
says which budget stopped a function.

### 5. Meaning, and destruction order, unchanged

What a program prints, its failures and their order, and its effects are
the same with and without the facts. That includes **when destructors
run** wherever it can be observed:

- A handle's destructor (ADR 0042: closing a database, a socket, a
  mapping) runs where the canonical lowering runs it, at the end of the
  scope, unless a separate proof shows the move unobservable. The same
  holds for any value holding a handle, directly or nested, and for
  values from a custom allocator or a region (ADR 0066), and secret
  memory once it exists.
- Moving the release of plain memory (arrays, strings, maps of plain
  values) earlier or later is not observable and is allowed, within the
  peak-memory bound of section 6.

The canonical profile (`FASTC_OPT_PROFILE=canonical`) ignores the facts,
so every program has a reference lowering. Each use of the facts in the
emitter is a separate switch in `optimization-inventory.md`, with a
canonical path, engagement and rejection tests and a sabotage check,
under the inventory's promotion policy. Eliminated allocations follow
the resource exhaustion contract: the size checks they would have made
stay.

### 6. Reuse in place

A dead value's storage may be reused for a new value (O4) only when all
of these are proved:

- the storage is exclusive at that point (section 2), with no live
  alias, view or borrow;
- size, capacity and alignment fit the new value, and the element
  representation is the same (an `[f32]` buffer isn't reused as `[i64]`
  of the same byte length unless the layout rules say so);
- initialization and destruction agree: no element that needs dropping
  is overwritten without being dropped first;
- the storage came from the allocator the new value would use (ADR
  0066's regions and pools are separate provenances).

Reuse may keep a large dead block alive for a later allocation, which
can raise peak memory. Reuse research names this (Lorenzen and Leijen's
frame-limited reuse, after Perceus). So reuse holds a block only within
the function that freed it, and RI0's peak live bytes must not rise
against the canonical profile on any workload, except under section 8's
documented trade-offs.

### 7. Verification of each claim

Debug builds check the specific property each optimization relies on.
A count unchanged at the end proves little: a function could retain and
release without need and still end level.

| Optimization | What a debug build checks |
| --- | --- |
| Borrowed parameter (O2) | The storage is still the same block, unreleased, at every use in the callee, and no write to its source happened during the call |
| Last-use transfer (O3) | The moved reference is consumed exactly once: the source is cleared and never read again, and the leak tracker sees one release |
| Change in place (O4) | The count is one and no live view or borrow of the storage is registered |
| Scoped allocation (O5) | Nothing from the scope is reachable after it ends: its storage is poisoned and any later access panics |
| Owned block (O6) | Every exit path consumed the block exactly once |

A failed check panics with "ownership fact violated (compiler bug)". The
leak tracker still catches missed and doubled releases. Run-time checks
complement the static proof. They don't replace it, and a slice isn't
accepted on run-time checks alone.

Every slice adds adversarial fixtures for the cases most likely to break
a fact: aliases made and dropped on different paths, references nested
in records and collections, recursive and mutually recursive calls,
views of a value then changed, failure paths (`?`, `fail`, `catch`),
`break` and `continue` out of loops, and handles with destructors.

### 8. RI0's no-regression rule, and trade-offs

`bench/resources.py` already requires the canonical and auto profiles to
print the same output. It gains a rule: on no workload does auto make
more allocations, retains, releases or clones, or reach higher peak
live bytes, than canonical.

A trade-off may break one counter to lower total cost: one small
allocation that removes millions of retains, say. Each exception names
its workload and counters in a revision of this ADR, with RI0's
measurements and a stated bound, and the script enforces that bound
instead.

### 9. Identities

Facts refer to things by identities that are the same on every compile
of the same HIR:

- a **function** by its name and specialization (`HFn.name` and
  `HFn.instance`);
- a **binding** by its function and `LocalId`;
- a **use site** by its function, the statement's position in a
  pre-order walk of the body, and the occurrence's position in a fixed
  walk of that statement's expressions, shown to people as a line;
- **storage** by the use site that creates it.

Facts are computed after every HIR rewrite the checker makes
(specialization, defunctionalization), as the last step of checking.
A pass that rewrites HIR afterwards must drop the facts of the
functions it changes. Code never reads a fact about HIR it didn't
check. Facts are recomputed on every compile. They are never cached
separately from the HIR they describe.

### 10. Reporting: `fastc explain resources`

ADR 0059's RI2 is O1. `fastc explain resources app.fc` (experimental,
with `--json`, `"schema":"fastc.resources.v1"`) lists for each
function:
- its parameter summaries;
- every retain, release, copy-on-write check and allocation the
  generated code performs, each with its line and why it's needed, or
  which fact shows it isn't: "`xs` is retained at line 19: last use, a
  move would do (O3)";
- the budget that stopped the analysis, if one did.

Its output is deterministic: the same program gives the same report,
byte for byte. It reports what the compiler decided and predicts no
timings. The same reasons become the diagnostics when ADR 0066's
`borrow`, regions and resource contracts turn a missing proof into an
error.

### 11. Order of implementation

Each slice enters as Experimental (ADR 0065).

| Slice | What | Exit check |
| --- | --- | --- |
| O1 | The facts, the identities and `fastc explain resources`; **no change to generated C** | Hand-written golden fact fixtures (section 7's adversarial cases among them); for the Context's example, `explain` names the loop snapshot, the retain at `ys = xs` and the freed literal, with reasons; deterministic reports; budget exhaustion gives pessimistic summaries, tested; generated C byte-identical with and without the analysis |
| O2 | Read parameters and loop snapshots: no retain for a borrowable parameter, no snapshot over storage the loop can't invalidate; ADR 0066's `borrow` checked | RI0: a function summing an array parameter does zero retains per call |
| O3 | Last-use transfer, path-sensitive, replacing `FASTC_OWNERSHIP_TRANSFER` | `ys = xs` at its last use moves; the restricted transfer and its switch are retired |
| RI1 | ADR 0059's fusion over record pipelines, on these facts | The baseline's `record_pipeline` allocates no temporary arrays |
| O4 | Exclusivity and reuse in place (section 6) | ADR 0064 section 4's exits: `t = t.map(f)` 1,000 times over 1M floats makes one allocation in total; `t.set` constant in n; peak live bytes not above canonical |
| O5 | Escape as a checker rule: scoped values (ADR 0062 section 6) and ADR 0066's regions | An escaping value is refused, with the path it escapes by |
| O6 | Live at exit as a checker rule: ADR 0066's owned blocks | A path dropping a block, using it after `free` or freeing it twice is refused |

RI1 follows O3 rather than waiting for the rest, so the record pipeline
improves early, on the shared facts rather than a second model. O1 to
O4 and RI1 change only cost. O5 and O6 add errors to programs that use
new constructs, never to existing programs.

## O1 as implemented

O1 landed on 2026-12-13 as decided, with no change to generated C and
these deviations and limits.

- **Computed on demand, not stored.** `fastc_check::ownership::analyze`
  computes the facts from the checked `HProgram`, after specialization
  and defunctionalization, each time it's called. They aren't stored in
  `HProgram` yet (section 1), because in O1 only `explain resources`
  reads them; storing them comes with O2, their first reader in the
  emitter. Nothing caches them.
- **The facts O1 computes:** liveness (each use site, and whether it is
  the last on every path), aliasing, escape, mutation, and the parameter
  summaries. Ownership, meaning where the current lowering releases each
  reference, is read from the generated C by `explain`. Uniqueness and
  exclusivity wait for O4, and live at exit for O6, the slices that
  first use them.
- **A third parameter mode.** Besides *read* and *kept*, a parameter may
  be *returned*: part of the result, so the call's result aliases the
  argument rather than the argument escaping. `fn wrap(xs) -> Bag`
  makes `b = wrap(xs)` an alias of `xs` that escapes only if `b` does.
  Kept now means outliving the call other than through the result. An
  error counts as a result: a parameter raised, directly or through `?`,
  is shown as *raised*, and a `catch` binding aliases what the failing
  call was given.
- **Coarse aggregates.** A value stored in a record, tuple, collection or
  variant aliases the whole aggregate, not one field (section 2 asks for
  field by field). This reports more aliases, never fewer. Field
  precision comes with O4, which needs it.
- **Flow-insensitive aliasing and escape.** Value flow is one graph per
  function, joined both ways for aliasing. Liveness is path-sensitive:
  it runs backward over the structured HIR, iterating loops to a fixed
  point, with `break`, `continue`, `return`, `fail`, `?` and `panic`
  as exits.
- **Function values are known calls.** Defunctionalization runs before
  the facts, so a capture is a field of a variant and a call through a
  function value is a call to a generated dispatch function, summarized
  like any other (section 3 treats these as unknowns). Only calls to C
  remain unknown: they keep, change and invalidate their arguments.
  Suspension points aren't modelled yet; the continuation emitter keeps
  its own final-read logic until it moves onto the facts.
- **Invalidation is per function:** a function invalidates if it calls
  C, or a function that invalidates or has no facts.
- **Budgets:** nesting depth 256, 4096 locals, 65,536 use sites, and 64
  passes for one loop and for one recursive component. When a function
  exceeds one, every function in its recursive component gets the
  pessimistic summary (kept, returned, changed, invalidated) and no
  facts, and callers analyse their calls with it. Under these defaults
  no program in the repository is cut off.
- **`explain` reads the C, not the emitter.** The operation list comes
  from scanning the finished C (`fastc_emit_c::ops`) for retains,
  releases, copy-if-shared checks and the runtime functions that make
  new managed values. A unit test fails if `rt.h` gains a constructor
  the scan doesn't classify. Explaining can't change the C it explains.
- **Removable marks are candidates.** `[removable: O2]` marks a loop
  snapshot over a binding that isn't `mut`, isn't changed through any
  alias, in a function with no invalidating call. `[removable: O3]`
  marks a retain of an owned binding at its only use on that line, the
  last use on every path, outside loops. These are the cases O2 and O3
  must prove before removing anything; O1 removes nothing.
- **Known gaps in the report.** A release on an early-return path and
  the same release on the normal path are listed separately, without
  naming the path. A temporary's release is shown at the line of the
  statement that made it. Only bindings of handle type are reported as
  handles; a record holding a handle isn't yet.

Surfaces (the language change contract): the new command is in
`fastc --help`, `capabilities-v1.json` and `stability.md` as
Experimental, in the agent quickstart that `fastc agent` prints, in the
README, and its JSON carries a schema name and `"experimental":true`;
usage errors exit 2. Not applicable: the language reference, the VS Code
grammar, snippets and formatter, the language server, `fastc docs` and
`fastc symbols`, because no syntax, type, diagnostic or API changes;
examples, because no program's meaning or output changes.

Validation, as run on 2026-12-13:
- The fixtures in `tests/ownership/` have hand-written expectations
  covering aliasing, nested records, mutual recursion, slices, failure
  paths, loop exits with `break` and `continue`, function values,
  handles, an alias made on one path only, and a parameter raised as an
  error and caught. Of the first nine, eight matched first time;
  `failure.facts` gained the binding of a `catch _` error, which is real
  in the C (`Empty_t __2` is owned, never read and released). `paths.fc`
  and `raised.fc`, written after that run, matched first time.
- For the Context's example, `explain resources` names the loop
  snapshot (removable by O2), the retain at `ys = xs` ("shares `xs` at
  its last use: a move would do", removable by O3) and the literal
  built and freed in the same statement.
- `crates/cli/tests/ownership_facts.rs` (7 tests) checks the facts, the
  reports, that the fixtures build and run, determinism of text, JSON
  and facts output, the JSON schema, that explaining leaves `explain-c`
  unchanged, and usage errors. `ownership::tests` (6 tests) covers each
  budget, pessimistic propagation across a recursive component and into
  its callers, a component that doesn't settle in its pass budget,
  use-site identities and determinism.
- Generated C is byte-identical to the previous commit's for all 152
  programs in `tests/golden`, `tests/ownership`, `examples`, `bench` and
  `tests/growth`. `explain resources` runs without error on all 145
  programs of that set that existed before O1, each in under 50 ms on a
  debug build.
- Scaling, after review: reachability first rescanned every flow edge
  for each node it visited, so 3,000 aliased locals took 42.5 s on a
  debug build. It now walks per-node edge lists: 1.43 s, most of it
  writing 3,000 alias lists of 2,999 names each. The call graph is
  walked with an explicit stack; a 3,000-function chain analysed on a
  128 KiB thread overflowed with the recursive walk and passes now. The
  facts are unchanged for 154 programs, the stress programs among them.
  The token budget limits a source file to about 13,800 functions; a
  chain of 13,000 is analysed in 0.44 s.
- Full gate: 15 of 16 stages passed. The access log cost stage (ADR
  0063) failed at 8.9% with a 7.3% spread; rerun alone, it was
  inconclusive (5.1%, 5.7% spread). O1 changes no generated C. After
  the scaling changes the full gate passed, 16 of 16, with the access
  log cost inconclusive (6.6%, 7.1% spread), which that stage allows.

## O2 as proposed

Proposed 2026-12-13, for acceptance before its code.

### What RI0 and `explain resources` show

A read-only array parameter costs one retain and one release per call
in exactly one place: the snapshot `for x in xs` takes before the loop
(`take()` retains a borrowed array, and the loop releases it after).
Callers already pass parameters without a retain, and pipelines over a
parameter take none; their cost is intermediate arrays, which is RI1's.
A loop over a field of a record parameter (`for x in b.items`) has the
same snapshot.

- **The benchmark suite has no O2 case.** `explain resources` marks no
  O2 candidate in any RI0 workload. The large retain counts the
  baseline records are needed: `errors`'s 1,000,000 are `parse` keeping
  `s` in the `ParseError` it raises, and `map_field`'s 50,001 are the
  map keeping each new key. O2 changes no existing RI0 count.
- **The exit workload is new.** `bench/resources/param_sum.fc` calls a
  function summing an 8-element array parameter 1,000,000 times. Its
  metered build records 1 allocation, 1,000,000 retains and 1,000,001
  releases, the retains all from the snapshot. O2's exit is 0 retains
  and 1 release.
- **Across the repository** `explain resources` marks 34 snapshots as
  O2 candidates (golden tests, examples, benchmarks).

### Decision

1. **No snapshot over storage the loop can't invalidate.** For
   `for x in e`, where `e` is a binding `b` or a field path from one
   (a parameter or a local), the loop reads `e` without a retain and
   without the release after, when nothing in the loop body writes
   `b`: no assignment, compound assignment, place write, `push`,
   `append`, `pop` or `remove` on `b`, and `b` isn't passed to C as a
   `mut` buffer. That is enough. The loop's reference is `b`'s own,
   which only a write to `b` can release or replace, and any other
   holder that writes the storage finds the count above one and
   copies it first. A callee can't write its caller's locals.
2. **A fact, not an emitter rule.** The ownership analysis records each
   `for` loop, identified by its statement's pre-order index (section
   9), with its iterated binding and whether the body writes it. The
   emitter reads that fact and doesn't keep its own check. Facts are
   computed once per compile, from the `HProgram` the emitter is given,
   so the emitter can't read facts about other HIR. This replaces
   storing them in `HProgram` (section 1); there is still one copy.
   Functions with no facts, because a budget stopped the analysis,
   keep every snapshot.
3. **Debug checks (section 7).** A `--debug` build checks, at the end
   of each iteration and after the loop, that `e` still evaluates to
   the block the loop is reading. A failure panics with "ownership fact
   violated (compiler bug)". The leak tracker still checks every count.
4. **Switch and profiles.** On by default; off under
   `FASTC_OPT_PROFILE=canonical` and with `FASTC_OWNERSHIP_BORROW=0`
   (research controls, like `FASTC_OWNERSHIP_TRANSFER`), so the
   existing canonical-versus-optimized comparisons cover it. The
   continuation emitter is unchanged.
5. **`explain resources`** reports each loop without a snapshot, with
   its reason ("nothing in the loop writes `xs`"), so the removed
   retain stays visible.
6. **`borrow` moves to its own slice, O2b.** ADR 0066's `borrow`
   annotation changes no code; it asks the checker to refuse a
   parameter that isn't read-only. It is a language change, with the
   grammar, formatter, language server and documentation that brings,
   and no effect on cost. It is accepted separately, on O2's facts.
   Inferred borrowing above doesn't wait for it.

### Exit checks

- RI0: `param_sum` does 0 retains and 1 release, and is added to the
  resource stage's workloads; no other workload's counts rise, and no
  peak live bytes rise (section 8).
- Adversarial fixtures, with hand-written expectations: a loop that
  pushes to, appends to, assigns or removes from the array it
  iterates; nested loops over the same array; a loop over a field
  whose record is reassigned inside it; `break`, `continue`, `?` and
  `fail` out of the loop; the array passed to a function and to C as
  a `mut` buffer inside the loop. Each keeps its snapshot where it
  must and runs clean under the sanitizers and the leak tracker.
- The debug check fires: a test that forces the snapshot away from a
  loop that grows its array panics with the message in a `--debug`
  build.
- Every golden program prints the same with the switch on and off, in
  debug and release builds.

## Not decided here

- An owned-parameter calling convention, where a caller passing a value
  at its last use hands it over and the callee keeps it with no retain.
  It changes generated C signatures (not covered by any compatibility
  promise, ADR 0065), and O3's revision decides it on measurements.
- Facts across separately compiled modules.
- Atomic reference counts. Counts stay non-atomic while fastc runs one
  thread per worker process. The concurrency contract decides what
  happens if values cross threads.
- Whether `explain resources` also reports the C compiler's own removal
  of operations. RI0's counters count what the generated code asks for,
  before the C optimizer.

## Consequences

- ADR 0064 section 4, ADR 0062 section 6 and ADR 0066 S0 are specified
  by this ADR. They are met only as its slices land.
- Until O2, nothing gets faster: O1 only makes the remaining cost
  visible, with reasons.
- Every later ownership optimization is a switch with a reference path,
  property checks in debug builds and a counted effect in RI0.
- `FASTC_OWNERSHIP_TRANSFER` and the parameter-escape classifier are
  retired by O3 and O2.

## Rejected alternatives

- **Rust-style lifetimes and borrow annotations in source.** Fastc keeps
  value semantics, and the facts are inferred.
- **Analysis inside the emitter**, extending `own.rs`. The checker needs
  the same facts for O5 and O6's errors, and `explain` needs them
  without generating C.
- **Relying on the C compiler** to remove retain and release pairs. It
  can't see through a release that may free, or across calls, and it
  can't report why it left one in.
- **A garbage collector or deferred counting.** It contradicts ADR 0059's
  pay-for-what-you-use runtime and fastc's deterministic release.
