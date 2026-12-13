# ADR 0067: The ownership and lifetime foundation

- **Status:** Accepted 2026-12-13, after review, as revised: the facts
  kept distinct (section 2), proof failure handled by purpose (section
  4), destruction order preserved (section 5), reuse and verification
  defined by the property claimed (sections 6 and 7). Accepting it
  specifies the foundation. It doesn't mean any slice's prerequisites
  are met: each slice is accepted in a revision of this ADR, with RI0's
  counts, before its code. O1 implemented 2026-12-13, experimental (see
  "O1 as implemented"). O2 accepted 2026-12-13, as amended after
  review (see "O2 as accepted"), and implemented the same day (see "O2
  as implemented"). O3 proposed 2026-12-13 (see "O3 as proposed"), not
  yet accepted.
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

## O2 as accepted

Proposed 2026-12-13; accepted the same day after review, with the
amendments below: snapshot removal rests on a positive proof that the
storage the loop reads stays live and unchanged, debug builds catch an
invalidation at the operation that causes it, and ADR 0066's `borrow`
moves to its own slice, O2b. O2b, O3 and RI1 wait until O2's exit
checks are met.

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

1. **A positive proof of stability.** For `for x in e`, where `e` is a
   binding `b` or a field path from one (`b.items`, `b.inner.items`),
   the loop reads the array without a retain, and without the release
   after, only when the facts prove that the block it reads stays live
   and unchanged for the whole loop:
   - *Live.* `b` holds a counted reference to the block: an owned local
     holds its own, and a parameter's caller holds one for the whole
     call. Only a write to `b` can drop that reference: an assignment,
     a compound assignment, a place write to `b` or any field or element
     under it, `push`, `append`, `pop`, `remove`, or passing `b` to C as
     a `mut` buffer. The loop body contains none. Replacing a parent
     record or a nested field is a write to `b`.
   - *Unchanged.* The runtime changes an array in place only when its
     count is one (`fc_arr_unique` and the push fast path). Any binding
     other than `b` that shares the block holds a count of its own, so
     it copies before writing; a view has an owner and always copies.
     The only writer that could change the block in place is `b`,
     excluded above.
   - *Nothing unknown.* The loop body calls no C function, and no
     function whose summary may invalidate (it calls C, directly or
     through others, or has no facts). Function values are
     defunctionalized, so a callback is a known call with a summary;
     a recursive call uses its component's summary.
   - *Complete facts.* The function's analysis finished within its
     budgets. Otherwise every snapshot stays, as it does when anything
     above is uncertain.
   An element the loop reads, managed or not, is borrowed from the block
   as it is today, so its lifetime follows the block's.
2. **Destruction order and failure unchanged.** When `b` isn't written,
   the snapshot's release was never the last reference, since `b` still
   held one. Removing it frees nothing earlier or later, so destructors,
   including those of handles inside collections, run where they did.
   `break`, `continue`, `return`, `fail` and `?` leave the loop as
   before; release builds have nothing to undo.
3. **Facts for the exact HIR.** The emitter computes the facts once per
   compile, from the `HProgram` it is emitting, and looks each loop up
   by the address of its statement in that same, unchanged program.
   Statements it copies, and HIR it didn't analyse, find no fact and
   keep their snapshot. Facts also carry the loop's statement index
   (section 9), which `explain` reports. This replaces storing facts in
   `HProgram` (section 1); there is still one copy, and one model.
4. **Debug verification at the point of invalidation.** A `--debug`
   build registers each array a loop reads without a snapshot, for the
   loop's duration, ending the registration on every exit (`break`,
   `continue`, `return`, `fail`, `?`). Freeing a registered block, or
   changing one in place (the count-one paths of `fc_arr_unique`, the
   push fast path, range reservation), panics with "ownership fact
   violated (compiler bug)" before the block is reused or read. So an
   address reused after a free can't fool the check: the free itself
   panics. The sanitizers and the leak tracker still run.
5. **Switches and canonical lowering.** On by default; off under
   `FASTC_OPT_PROFILE=canonical` and with `FASTC_OWNERSHIP_BORROW=0`
   (research controls). `FASTC_OWNERSHIP_BORROW=all` removes every
   eligible-looking snapshot with no proof, for the sabotage tests
   only: it is unsound by design and exists only with research
   controls. The continuation emitter is unchanged.
6. **`explain resources`** reports each loop without a snapshot, with
   its reason, so the removed retain stays visible. The embedded
   examples and the agent quickstart show read-only iteration without
   a snapshot, a loop that changes its array keeping it, aliasing and
   copy-on-write, and inspecting both with the switch on and off.
7. **`borrow` is O2b.** ADR 0066's annotation changes no code; it asks
   the checker to refuse a parameter that isn't read-only. It is a
   language change with its own tooling, accepted separately on O2's
   facts.

### Exit checks

- RI0: `param_sum` does 0 retains and 1 release. It joins the resource
  stage's workloads with `field_sum` (a loop over a record parameter's
  field) and `alias_sum` (aliases and copy-on-write around read-only
  loops). No workload's counts or peak live bytes rise (section 8).
  Elapsed time, instructions, cycles and binary size are recorded with
  the switch on and off.
- Engagement and rejection: fixtures, with hand-written expectations,
  show the snapshot removed for read-only loops over parameters, locals
  and fields, and kept for a loop that pushes to, appends to, assigns,
  pops or removes from its array, writes a field of the record it
  iterates, nests over the same array while changing it, calls C, or
  lives in a function without facts.
- Behaviour: a golden program covering those cases, with early exits
  and managed elements, prints the same in debug and release builds,
  under the sanitizers and the leak tracker, with the switch on and
  off.
- Sabotage: with `FASTC_OWNERSHIP_BORROW=all`, a `--debug` build of a
  loop that pushes to its array, and of one that replaces it, panics
  with the message before any invalid access.
- GCC and Clang, the sanitizers, the golden tests and the full gate
  pass.

## O2 as implemented

Implemented 2026-12-13, as an optimization behind
`FASTC_OWNERSHIP_BORROW` (on by default, off in the canonical profile,
`0` to switch off).

- **Facts.** `ownership::loops` adds a `LoopFact` per `for` over an
  array to each function's facts: its statement index, line, address,
  the binding it reads from and, when it keeps its snapshot, why
  (`Keep::NotABinding`, `Written(line)`, `CallsC(line)`,
  `MayInvalidate(function, line)`). The scan covers assignments,
  compound assignments, place writes, `push`, `append`, `pop`, `remove`,
  bindings made by `if let`, `catch` and inlined calls, nested loops,
  and statements nested in expressions. The fixpoint over recursive
  components now carries each function's `invalidates` with its
  parameter summaries, so a caller sees it directly. A function without
  complete facts has no loop facts, so every loop in it keeps its
  snapshot.
- **Emitter.** `borrowable_loops` computes the facts once per emission,
  for single and partitioned output, and keeps the addresses of the
  loops proven safe. The `ForArray` arm looks its statement up there.
  A loop found there reads the array in place (`/* borrowed: nothing in
  the loop writes `xs` */`) when its value is borrowed, not a
  temporary; any other loop keeps the snapshot as before. Debug
  registrations are a side list ended by `release_scopes_from`, so
  `break`, `continue`, `return`, `fail` and `?` end them innermost
  first. The executable caches key on the new option.
- **Runtime.** Under `FC_DEBUG` only: `FcBorrow`, a thread-local list,
  `fc_borrow_begin`, `fc_borrow_end` (which panics if ended out of
  order), `fc_borrowed` and `fc_borrow_violated`. `fc_arr_free`,
  `fc_arr_unique`'s count-one path, `FC_ARR_PUSH`'s fast path (which
  bypasses `fc_arr_unique`) and `fc_arr_reserve_range` check it. Release
  builds compile none of it.
- **`explain resources`**: a new operation, `no snapshot`, with the
  loop fact's reason. Kept snapshots give theirs ("the loop writes `ys`
  at line 27"). With the switch off, a snapshot O2 would remove is
  marked `[removable: O2]`. `--facts` adds a line per loop.
- **Surfaces.** The optimization inventory has the switch.
  `fastc examples loops` (`examples/ownership/loops.fc`) and the agent
  quickstart give the recipes: read-only iteration, changing the
  iterated array, aliases and copy-on-write, and comparing reports with
  the switch on and off. Capabilities, stability, the roadmap and ADR
  0066's S2 row are updated. The language, formatter, editor grammars,
  LSP and diagnostics are unaffected: O2 adds no syntax and no error.

### Validation

- `tests/ownership/borrow.fc`, facts written by hand and matched on the
  first run: loops without a snapshot over a parameter, a record field
  and both levels of a nested loop; kept for push, assignment, writing
  the record iterated, a C call, a call to a function that calls C, and
  a temporary. `explain.fc`'s expectations moved to the new report.
- `crates/cli/tests/ownership_borrow.rs` (4 tests):
  - `tests/golden/borrow_loops.fc` (early `return`, `break`,
    `continue`, `fail` from a loop, string and nested-array elements)
    and `borrow.fc` print the same with the switch unset, `1` and `0`,
    in debug builds (sanitizers, leak tracker) and release builds;
  - the switch changes exactly the four proven loops, canonical equals
    `0`, and an invalid value exits 2;
  - the report with the switch on and off;
  - sabotage: with `all`, debug builds of a loop that pushes to its
    array, one that replaces it and one that replaces the record it
    walks panic with "ownership fact violated (compiler bug)", "changed
    in place" or "freed", with no sanitizer report before. With the
    facts, each runs.
- With the switch off, the generated C is byte-identical to the previous commit's for all 177 programs in `tests/golden`, `tests/ownership`, `examples`, `bench` and `tests/growth`: canonical lowering is unchanged. With it on, 127 loops in 49 of those programs read their array without a snapshot (O1 had marked 34 candidates by its simpler test, which required a binding that isn't `mut` and a function that invalidates nothing).
- `tests/golden/borrow_loops.fc` also runs in the golden suite. The
  profile, policy and layout tests list the new switch.
- RI0, three new workloads, metered (`auto` against `canonical`):
  `param_sum` 1,000,000 retains to 0, 1,000,001 releases to 1;
  `field_sum` 1,000,001 to 1 retain; `alias_sum` 700,000 to 100,000.
  Allocations, clones and peak live bytes are unchanged. The other 22
  workloads' counts are identical to the previous run's.
- Instructions, switch on against off, `perf stat -r 40`: `param_sum`
  85.2M to 77.2M, `field_sum` 59.2M to 51.2M, `alias_sum` 108.4M to
  105.5M, under GCC; 82.2M to 72.2M, 58.2M to 48.2M and 103.8M to
  98.2M under Clang.
- Cycles: Clang 16.8M to 10.3M, 7.9M to 6.5M and 21.9M to 19.3M. GCC
  is inconclusive. With default alignment, `param_sum` rose from 12.3M
  to 16.3M (±0.2%) and `field_sum` fell 8.3M to 7.4M. With
  `-falign-loops=32`, `param_sum` fell 12.3M to 10.4M and `field_sum`
  rose 8.4M to 9.3M. The inner loop is the same instructions in both
  builds, inlined into `main`, so the cycles follow code placement, not
  the change. Wall times (2–4 ms runs, 7 each) are within their
  spreads. Binary sizes are unchanged.
- The access log cost stage (ADR 0063): O2 removes four snapshot retains
  in std.log's field loops in `bench/http/fastc/logged.fc`. One gate run
  failed that stage at 8.9% (8.0% spread), and two runs alone gave 9.1%
  and 10.5%. Run alternately with the switch on and off, three pairs
  gave 5.2% against 6.7%, 6.4% against 7.3% and 3.1% against 4.0%,
  spreads 4.0–10.5%, with logged throughput higher with O2 on in each
  pair. No regression from O2; the stage stays noisy on WSL2.
- Full gate: passed 16 of 16 on the fifth run, the access log cost
  inconclusive (2.4%, 6.3% spread), which that stage allows. The four
  runs before failed once each on that stage, on a std.log test that
  lost log lines under load (its C is identical with O2 on and off; it
  passes alone), on ADR 0042's extern count (the new fixture adds one;
  corrected), and on an intermittent "unsafe cache path" from parallel
  runtime extraction into one cache (passes 12 of 12 alone; left to its
  own fix).

## O3 as proposed

Proposed 2026-12-13, not yet accepted. O2's exit checks are met (see
"O2 as implemented").

### What RI0 and `explain resources` show

- `explain resources` marks 62 retains in 42 of the repository's
  programs `[removable: O3]`: a local's reference copied at its last
  use and released later, at the end of its scope. Among them: a
  local returned (`return xs`), stored in a record or array (`out.push
  (name)`, `Bag(items: xs)`), assigned to another binding (`ys = xs`),
  or passed where it is kept.
- The mark undercounts. It skips every use inside a loop, but a binding
  defined in the loop body is dead after its last use in each
  iteration: the next iteration defines it again. Liveness already
  says so (`Use.last`); the mark's extra test doesn't use it.
- Some retains are in the runtime, where `explain` can't see them.
  `fc_map_set` borrows its key and retains it when it inserts it, even
  when the key is a temporary freed right after. `map_field`'s 50,001
  retains are its 50,000 new keys; `k7_wordcount`'s 10,001 are 10,000
  new keys and one map.
- A scratch program with the three forms (a function returning a local
  array, called 100,000 times; a loop storing a string local in a
  record, 100,000 times; 100,000 map writes with 1,000 distinct keys)
  does 201,003 retains and 501,006 releases. Moves would leave 3
  retains.
- No RI0 workload has the first two forms. `errors`' 1,000,000 retains
  are a parameter kept in an error (`ParseError(text: s)`): a parameter
  is borrowed, so moving it is not O3's (see "Not in O3").
- `FASTC_OWNERSHIP_TRANSFER` (2026-12-09) moves one case: an immutable
  literal `[int]` local returned from a two-statement function that
  can't fail. None of the 62 marks are of that form.

### Decision

1. **A move at the last use.** Where the canonical lowering retains a
   local it owns, to store, return, assign or pass the reference, and
   that use is the binding's last on every path from it (`Use.last`,
   path-sensitive, with loops and redefinitions), the reference is
   moved instead. No retain, and the source is cleared (`xs = NULL`).
   Its release at the end of its scope is then a no-op, on every path,
   so paths that didn't move still release it. No code differs by path.
   The forms: `let` and assignment to another binding, a field of a
   record, tuple or sum being built, an array element (`push`,
   `append` and literals), a map key or value, `return`, `fail` and
   raising, an argument to a parameter that keeps or returns it, and a
   capture.
2. **Map keys consumed.** `fc_map_set` gains an entry that owns its key:
   a new key is stored without a retain, and an existing one is
   released. The emitter uses it for a temporary key and for a key
   moved by item 1.
3. **Exclusions, which keep the canonical lowering:**
   - parameters: the caller owns the reference;
   - types that can hold a handle, directly, in an aggregate or in a
     capture. A move can change when its destructor runs (section 5):
     a receiver that dies sooner closes it sooner;
   - a binding with more than one occurrence in the statement. The
     order the C evaluates a statement's occurrences in isn't yet an
     identity (section 9), so "last" can't be decided between them.
     `k7_wordcount`'s `counts[w] = (counts.get(w) catch 0) + 1` is
     such a statement, so its keys stay retained;
   - functions without complete facts, and the continuation emitter.
4. **Meaning, failure and destruction order.** A move transfers the
   count. It neither adds nor drops one, so storage is freed when its
   last holder releases it, never while it can be used. Plain memory
   may be freed earlier than before: canonically, at the later of the
   receiver's release and the end of the source's scope; with a move,
   at the receiver's. Section 5 allows that. A statement that fails
   after its move leaves the moved reference in a temporary the failure
   path releases, and the source cleared. No leak, no double release.
5. **Verification (section 7).** In a `--debug` build, each binding
   with a move gets a flag the move sets. Every read of the binding in
   the function checks it first and panics with "ownership fact
   violated (compiler bug): `xs` read after it was moved". The leak
   tracker checks the one release. With research controls,
   `FASTC_OWNERSHIP_MOVE=all` moves at every retain of an owned local,
   proven or not. It is for the sabotage tests only, which expect that
   panic.
6. **Switch, and the restricted transfer retired.**
   `FASTC_OWNERSHIP_MOVE`: on by default, off in the canonical profile.
   `FASTC_OWNERSHIP_TRANSFER`, its lowering, `storage_verify.rs`'s
   return proof and their tests are removed. Its case is a move under
   item 1. Its integration test runs under the new switch.
   `optimization-inventory.md` drops its row. The research notes that
   describe it are labelled historical.
7. **`explain resources`** reports each move (`move`, "last use of
   `xs`"). With the switch off, a retain O3 would remove stays marked
   `[removable: O3]`, now by `Use.last` rather than O1's narrower test,
   so the two always agree. The agent quickstart and an example show a
   local returned, built into a record in a loop and used as a map key,
   with the report on and off.

### Not in O3

- The owned-parameter calling convention ("Not decided here"): decided
  against for O3. The one large count it targets, `errors`' 1,000,000,
  wouldn't fall. The caller passes `xs[i]`, an element of an array it
  keeps, so nothing is at its last use to hand over, and the callee's
  retain when it keeps `s` in the error stays. No other workload passes
  a value at its last use to a parameter that keeps it. It changes
  every generated signature, so it waits for a workload that shows the
  case.
- Ordering occurrences within a statement, which `k7_wordcount` needs.
- Reuse of a moved block in place: O4.

### Exit checks

- `ys = xs` at its last use moves (the slice's row in section 11).
  `FASTC_OWNERSHIP_TRANSFER` and its lowering are gone.
- RI0: `map_field` 50,001 retains to 1. New workloads, with their
  counts written before the run: `return_local` (a function returning a
  local array) and `record_build` (a loop storing a local string in a
  record), each 100,000 retains to 0. No workload's counts or peak live
  bytes rise (section 8). Instructions, cycles and time are recorded
  with the switch on and off, under GCC and Clang.
- Engagement and rejection fixtures, expectations by hand: moves for
  each form in item 1, the loop-body binding among them; none for a
  parameter, a handle or a record holding one, a binding used again on
  some path, a use inside a loop of a binding defined outside it, or two
  occurrences in one statement.
- Behaviour: a golden program with moves on paths that fail (`?`,
  `fail`, `catch`), `break` and `continue`, a move on one branch and
  not the other, and managed elements prints the same in debug and
  release builds, under the sanitizers and the leak tracker, with the
  switch on and off.
- Sabotage: with `FASTC_OWNERSHIP_MOVE=all`, a debug build of a program
  that reads a binding after the use `all` moved panics with the
  message, before any read through the cleared reference.
- With the switch off, generated C is byte-identical to before O3,
  except where `FASTC_OWNERSHIP_TRANSFER`'s case applied.
- GCC and Clang, the sanitizers, the golden tests and the full gate.

## Not decided here

- An owned-parameter calling convention, where a caller passing a value
  at its last use hands it over and the callee keeps it with no retain.
  It changes generated C signatures (not covered by any compatibility
  promise, ADR 0065). O3's revision decides against it until a workload
  shows the case (see "O3 as proposed", "Not in O3").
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
