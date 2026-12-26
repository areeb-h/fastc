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
  as implemented"). O3 accepted 2026-12-13, as amended after review
  (see "O3 as accepted"), and implemented the same day (see "O3 as
  implemented"). RI1 accepted 2026-12-13 as proposed (see "RI1 as
  accepted"), and implemented 2026-12-14 (see "RI1 as implemented").
  O4 accepted 2026-12-14 as proposed (see "O4 as accepted"), and
  implemented the same day (see "O4 as implemented"). O2b accepted
  2026-12-14 as proposed (see "O2b as accepted"), and implemented the
  same day (see "O2b as implemented"). O5 accepted 2026-12-14 as
  proposed (see "O5 as accepted"), and implemented the same day (see
  "O5 as implemented"). O6 accepted 2026-12-14 as proposed
  (see "O6 as accepted"), and implemented the same day (see "O6 as
  implemented"). O7 accepted and implemented 2026-12-26 (see "O7:
  owned parameters, and moves of records and in loops"), and O8 the
  same day (see "O8: a field moved out of a value that lives on").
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
| O7 | Owned parameters; moves of records, sums, optionals and tuples, and of a local from outside the loop | `s = add(s, x)`, where `add` changes its copy of `s` and returns it, called n times takes time linear in n |
| O8 | A field moved out of a record or tuple that lives on | `mut xs = s.xs`, a change to `xs`, then `s = S(...s, xs: xs)`, n times, takes time linear in n |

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

## O3 as accepted

Proposed 2026-12-13 and accepted the same day after review, with the
amendments below: a move is the transfer of an exact reference into a
destination that already consumes one, not just a last use; NULL is a
moved-from state only for types whose release accepts it; calls stay
borrowed; and debug builds check every read of a moved binding. O2's
exit checks are met (see "O2 as implemented"). RI1 and O4 wait until
O3's exit checks are met. O3 is automatic. Fastc source gains no move
syntax and no move semantics: a program means what it meant, and only
its counts change.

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

1. **What a move is.** The emitter already has one place where a
   destination takes ownership of a count: `take`. A temporary is
   handed over as is, and a borrowed value, such as a local, is
   retained. Every store, `let`, assignment, return, `fail`, record,
   tuple and sum field, array element and map key or value goes
   through it, and nothing else does. A move changes one thing: where
   `take` would retain an owned local, it moves it. The C expression
   `fc_arr_retain(xs_0)` becomes `FC_MOVE(xs_0)`, which yields the
   pointer and clears the variable. It is evaluated at exactly the
   point the retain was. So evaluation order, partial construction and
   failure paths are as before. Where the canonical lowering would
   have held a retained count, on every path, success or failure, the
   moved count is held instead, and the source's release at the end of
   its scope sees NULL and does nothing. A path that never reaches the
   move releases the source as before.
2. **What has to be proved.** The facts mark a use site as a move only
   when all of these hold, and the emitter moves only at sites the
   facts mark:
   - it is the binding's last use on every path from it (`Use.last`:
     path-sensitive, through loops and redefinitions, `fail` and `?`);
   - it is the binding's only occurrence in its statement. The order
     the C evaluates a statement's occurrences in isn't an identity yet
     (section 9);
   - the binding is a local, not a parameter: it owns the reference it
     holds. Every definition of it is a `let` or an assignment, each of
     which stores a counted reference;
   - its type is a string, or an array or map whose elements and keys
     are, recursively, only scalars, strings, arrays and maps. These are
     the types whose value is one counted pointer, whose release accepts
     NULL, and whose freeing nobody can observe (section 5): no handle,
     and no record, sum, optional, tuple or function value that might
     hold one. Records, tuples, sums and optionals are stored by
     value in C, so NULL isn't a moved-from state for them. They are
     left for a later revision with a moved-from state of their own;
   - nothing holds an uncounted reference into the binding's storage
     that a move could outlive. A move never frees storage early
     relative to the destination, but it can free it before the
     source's scope would have ended. So the binding isn't moved at all
     if a loop iterates it (an O2 borrow or a snapshot, and the
     elements the loop variable borrows), if an `if let`, `match` or
     `catch` binds into it, or if a read-only string view is taken of
     it. A use inside a loop is moved only when the binding is defined
     in that same loop body, so no loop over it can be active;
   - the function's facts are complete, and the use site is one the
     facts were computed for. The emitter looks the site up by the
     address of its `HExpr` in the same program the facts describe.
   Anything missing or uncertain keeps the retain.
3. **Copy-on-write stays correct.** A move transfers a count: the total
   doesn't change at the move, and a later release of the source is
   removed. So a count of one after a move means one owner, as it does
   elsewhere. The exceptions are the uncounted references that make
   copy-on-write unsafe: an O2 borrow, a loop's element, a pattern
   binding, a view. Item 2 excludes every binding that has one. The
   debug registry of O2 still panics on any in-place change of a
   borrowed array.
4. **Calls stay borrowed.** An argument to a function is never taken.
   The callee borrows it and retains it if it keeps it, whatever its
   summary says. So O3 doesn't move into arguments, and "a parameter
   that keeps or returns it" is dropped from the forms. Built-ins that
   own their operand already take it, and are moved into like any other
   take. The owned-parameter convention stays undecided (see "Not in
   O3").
5. **Map keys.** `fc_map_set_owned_key(slot, &key, &value)` owns both
   its key and its value. It differs from `fc_map_set`, which borrows
   the key, in one way. A new key is stored without a retain. An
   existing key's entry keeps its stored key, its old value is
   released and replaced, and the key passed in is released. The map
   is made unique first (`fc_map_unique`), so a shared map is cloned,
   its own keys retained, before the key arrives. Growth moves entries
   bytewise and changes no count. A failed allocation panics, as
   in `fc_map_set`, and the process ends: there's no failure path to
   account for. Each transferred reference is thus stored once or
   released once. The emitter uses it when the key is a temporary,
   which it takes from its statement's frame, or a moved binding. A
   key and value that are the same binding are two occurrences, so
   neither moves.
6. **Destruction, evaluation and failure order.** Values that can hold
   a handle aren't moved (item 2), so every destructor runs where it
   ran. Plain memory may be freed earlier, when the destination
   releases it rather than when the source's scope ends, which section
   5 allows. Evaluation and failure order are unchanged (item 1).
7. **Debug verification.** In a `--debug` build, each binding with a
   move site has a flag. The move sets it, and every `let` or
   assignment to the binding clears it, including each pass through a
   loop body that defines it again. Every read of the binding through
   an expression or a place checks the flag first and panics with
   "ownership fact violated (compiler bug): `xs` read after it was
   moved". This happens before the cleared pointer is used. Cleanup
   needs no flag: the release sees NULL. The leak tracker checks the
   one release. With research controls, `FASTC_OWNERSHIP_MOVE=all`
   moves at every take of an owned local of an eligible type, proven or
   not. It is for the sabotage tests only.
8. **One analysis.** The move facts are part of the ownership facts:
   `FnFacts.moves`, one per last-use candidate of an owned local, with
   its use site (statement, occurrence, line, address) and either
   proven or the reason it's rejected. The emitter reads them and
   computes nothing about ownership itself.
9. **Switch, and the restricted transfer retired.**
   `FASTC_OWNERSHIP_MOVE`: on by default, off in the canonical profile.
   `FASTC_OWNERSHIP_TRANSFER`, its lowering, `storage_verify.rs`'s
   return proof and their tests are removed. Its case is a move under
   item 2. Its integration test runs under the new switch.
   `optimization-inventory.md` drops its row and adds the new one. The
   research notes that describe it are labelled historical. The
   canonical profile is the baseline: it had the old transfer off, so
   its C is unchanged, and RI0 compares O3 against it.
10. **`explain resources` reports decisions, not candidates.** Each
    move is an operation (`move`, "last use of `xs`"). A retain at a
    last use that the facts rejected gives the reason ("not moved:
    `xs` is iterated by the loop at line 4"). With the switch off, a
    retain at a proven site is marked `[removable: O3]`. Both come from
    the same fact the emitter uses, so the report and the lowering
    can't disagree. `--facts` lists every candidate as proven or
    rejected. The agent quickstart and `fastc examples` show a local
    returned, built into records in a loop and used as a map key, with
    the report on and off, and say that O3 adds no move semantics.

### Not in O3

O7 (2026-12-26) later added the owned-parameter convention, and moves of
records; this section is O3's decision as it was.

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
- RI0, counts written before the run: `map_field` 50,001 retains to 1;
  new workloads `return_local` (a function building and returning a
  local array, called 100,000 times) and `record_build` (a loop storing
  a local string in a record, 100,000 times), each 100,000 retains to
  at most 1. No workload's allocations, retains, releases, clones or
  peak live bytes rise against canonical (section 8). Instructions,
  cycles, elapsed time and binary size are recorded with the switch on
  and off, under GCC and Clang.
- Engagement and rejection fixtures, expectations by hand: moves for
  `let`, assignment, return, record fields, array elements, map keys
  and values, a binding defined in a loop body, a conditional move and
  self-assignment. No move for a parameter, an array of handles, a
  binding used again on some path, a loop-carried binding, a binding a
  loop iterates (O2 active or not) or a pattern binds into, two
  occurrences in one statement, a record, or a recursive function's
  parameter.
- Behaviour: a golden program with moves on failing paths (`?`, `fail`,
  `catch`, a record whose later field fails), `break` and `continue`,
  a move on one branch only, reinitialization after a move, nested
  arrays, duplicate map keys and recursion prints the same in debug
  and release builds, under the sanitizers and the leak tracker, with
  the switch on and off.
- Sabotage: with `FASTC_OWNERSHIP_MOVE=all`, a debug build of a
  program reading a binding after the use `all` moved panics with the
  message, before any read through the cleared pointer.
- With the switch off, generated C is byte-identical to before O3,
  except where `FASTC_OWNERSHIP_TRANSFER`'s case applied.
- GCC and Clang, the sanitizers, the golden tests and the full gate.

## O3 as implemented

Implemented 2026-12-13, as an optimization behind
`FASTC_OWNERSHIP_MOVE` (on by default, off in the canonical profile,
`0` to switch off). `FASTC_OWNERSHIP_TRANSFER`, `emit_with_storage`
and `storage_verify.rs` are removed.

- **Facts.** `ownership::moves` adds a `MoveFact` per last use of a
  local whose type needs dropping: its local, statement, occurrence,
  line, the address of the `HExpr` read, and `rejected`, `None` when
  proven or the reason (`NoMove::Parameter`, `Type`, `Definition`,
  `Iterated(line)`, `Bound(line)`, `Occurrences`, `Loop`). Lowering
  records each use's address and innermost loop, and each definition's
  loop and whether it is a `let` or assignment. A `for` variable, a
  compound assignment and a binding made by `if let`, `match`, `catch`,
  a lambda or an inlined call are not, so a binding with any of them
  isn't moved.
- **Emitter.** One `Proofs` value, computed from the facts once per
  emission for single and partitioned output, holds O2's loop addresses
  and O3's move addresses, with the locals that have a proven move per
  function. `FactUse { Off, Proven, Unproven }` replaces O2's
  `Borrowing` and serves both switches. A read of a local whose address
  is proven is noted by its C text, and `take` consumes the note: where
  it would retain, it moves. A note no `take` consumes is dropped at
  the next statement, so a missed note keeps the retain and never adds
  a move. `m[k] = v` with a managed key, when moves are on, evaluates
  the key; a temporary or moved key is held in the statement's frame,
  so a failure before the map has it releases it, then goes to
  `fc_map_set_owned_key` and leaves the frame. A borrowed key goes to
  `fc_map_set` as before. Reads through expressions and places are
  wrapped in `FC_LIVE` for locals with a flag. So are the reads the
  loop optimizations make outside expressions: a hoisted
  `fc_arr_unique`, the bounds and reserve guards, direct pushes,
  `fc_arr_append_false`, the symbolic histogram, a `match` or `if let`
  scrutinee used in place, and `fc_map_accumulate_int`'s map and key.
  Captures are fields built by expressions, and `fail` values and
  aggregate parts are expressions, so they are checked as reads.
  Releases need no check: NULL is the moved-from state they expect. A
  `let` or assignment clears the flag after storing, so a binding is
  readable again once it has a new value. Compound assignment applies
  only to scalars, which never move.
- **Runtime.** `fc_str_moved`, `fc_arr_moved` and `fc_map_moved` yield
  the pointer and clear the variable. `FC_MOVE` and `FC_LIVE` are those
  alone in release builds; in debug builds they set and check the flag
  and call `fc_moved_violated`. `fc_map_set_owned_key` shares
  `fc_map_set`'s body with a flag. When the key is already present, it
  releases the key handed over, directly for a string key (see
  measurements). RI0's counters keep release attempts and reference
  releases apart: `releases` counts references released, and the new
  `null_releases` counts releases of NULL, such as a moved local's at
  the end of its scope. Their sum is what `releases` counted before.
  The canonical profile's `null_releases` is 0 for every workload, and
  its counts are unchanged against the 2026-12-13 baseline, so the two
  compare directly.
- **`explain resources`.** It reports a `move` operation ("hands over
  `xs` at its last use: no count changes"), a retain at a rejected
  last use with the reason ("not moved: the loop at line 68 iterates
  `vs`"), and the release at the end of a moved binding's scope
  ("nothing to release on paths that moved it (line 20)"). With the
  switch off, a retain at a proven site is `[removable: O3]` ("O3 is
  switched off"). `--facts` lists every candidate as proven or not
  moved, with the reason. The totals line counts moves. JSON keeps
  schema `fastc.resources.v1` and adds the operation kind `move`.

Deviations from "O3 as accepted":

- **String views aren't a separate rejection.** The only read-only
  string views are classifier slices (`fc_str_slice_view`). One lives
  inside the statement that makes it, and is made from an occurrence
  passed to a call, which is never taken. Any other occurrence of the
  source in that statement rejects the move (`Occurrences`). So a view
  can't coexist with a move of its source. Array and string slices
  (`fc_arr_slice`, `fc_str_slice`) hold a count of their own.
- **Statements inside an argument** (added 2026-12-20). A `catch`
  handler's or a block arm's statements run while the expression that
  holds them is still being evaluated, and the C may read that
  expression's other operands after them. So a use of the local in a
  statement whose expression holds the last use's statement, at any
  depth, also rejects the move (`Occurrences`): in
  `total(d, f() catch _ { ys = d; ys.count() })`, `ys = d` doesn't
  move `d`, which the call reads afterwards.
- **Flags.** A debug flag is declared for each local with a proven
  fact, including those whose proven use isn't a take, such as
  `xs.count()`. It costs nothing in release builds.
- **Fact order.** Lowering visited a place assignment's value before
  its key and indices, while the C evaluates the key and indices first.
  Since ADR 0075 (2026-12-14) lowering follows the C: indices and key,
  then the value, then the assigned local, because a `match` arm's block
  can now give a value and so sit in a key. The paragraph below records
  why the old order was safe until then. It couldn't produce a wrong
  last use. Every use directly in the
  statement has the statement's id, so a binding in both the key and
  the value is two occurrences, and neither moves. A binding in only
  one of them gets the same verdict in either order. The only
  statements an expression can hold are a `match` arm's block, which
  produces no value (the checker refuses one as a key or value), and a
  `catch` handler that jumps (`fail`, `return`, `break`, `continue`),
  which leaves the statement, so nothing after it in the expression
  runs on that path. Lambda bodies count as loops, so a binding from
  outside isn't moved in one. `tests/golden/moves.fc`'s `keyed` moves
  `y` in a key's `fail` handler while the value reads `y`. The facts
  mark only the handler's use as last, and the program prints the
  same in every mode.
- **The canonical profile also turns off O2 and string matching.** The
  test of the switch checks that canonical C has no move, rather than
  comparing it with C where only moves are switched off.

Validation, 2026-12-13:

- **Fixtures, expectations by hand.** `tests/ownership/moves.fc`:
  - Moves: a return, `let`, assignment, self-assignment, a move in one
    branch, a record field, an array element, a map key and value, and
    a binding defined in a loop body.
  - Not moved: a parameter (including a recursive function's), a
    record, an array of handles, a loop-carried binding, a binding a
    loop iterates (O2 borrowing and with a snapshot), one a `match`
    binds into, and two occurrences in one statement.
  - A binding used again on another path: its earlier use isn't a
    candidate.

  The facts of the other twelve fixtures gained their last-use lines;
  those matched on the first run. In `moves.facts` four binding lines,
  outside the move facts, were mispredicted and corrected after the
  run, each for a stated reason: escapes are shared across an alias
  class, map keys don't alias the map, an array of handles counts as
  mutated, and lowering visits a place assignment's value before its
  key. Every move verdict matched.
- **Behaviour.** `tests/golden/moves.fc` prints the same with the
  switch unset, `1` and `0`, in debug and release builds, under the
  sanitizers and the leak tracker. It covers:
  - a move into `fail`;
  - a record whose later field fails after a move;
  - `break` and `continue`;
  - a move on one branch only;
  - reinitialization after a move;
  - nested arrays;
  - duplicate map keys and values;
  - an owned key put into a shared map;
  - recursion;
  - a move in a key's `fail` handler while the value reads the
    binding.

  So do the moves fixture and the retired transfer's program.
- **Sabotage.** With `FASTC_OWNERSHIP_MOVE=all`, programs that
  read a moved binding stop in debug builds with "`xs` read after it
  was moved", before any sanitizer report. There are eight: the read
  comes in the next statement, through a place, in the next pass of a
  loop, as a key after the map took it, in a lambda, in an aggregate,
  in a `fail` on a failure path, and in a loop's hoisted guard. The golden program stops the
  same way at `names`; its release build crashes, as expected of an
  unsound switch.
- **Switch off.** The C of all 155 programs in `tests/`, `examples/`
  and `bench/` with `FASTC_OWNERSHIP_MOVE=0` is byte-identical to that
  of `4a17afe` with `FASTC_OWNERSHIP_TRANSFER=0`. The retired transfer
  applied to none of them.
- **RI0** (`bench/resources.py --counts-only`), counts predicted in
  the workloads before the run:

  | workload | retains canonical → auto | releases canonical → auto |
  |---|---|---|
  | `map_field` | 50,001 → 1 | 250,002 → 200,002 |
  | `return_local` (new) | 100,000 → 0 | 200,000 → 100,000 |
  | `record_build` (new) | 100,001 → 0 | 200,002 → 100,001 |

  No workload's allocations, resizes, frees, bytes, peak live bytes,
  retains, releases or clones rise against canonical. `errors`
  (1,000,000, a parameter) and `k7_wordcount` (10,001, two occurrences)
  are unchanged, as "Not in O3" says.
- **Measurements**, switch off → on, `perf stat -r 30`, WSL2:

  | workload | compiler | instructions | cycles | time (ms) | binary (bytes) |
  |---|---|---|---|---|---|
  | `return_local` | GCC | 67.78M → 67.48M | 12.99M → 13.79M | 2.86 → 3.02 | 22,192 → 22,192 |
  | `return_local` | Clang | 66.41M → 66.21M | 13.50M → 13.89M | 2.90 → 2.97 | 21,656 → 21,656 |
  | `record_build` | GCC | 93.37M → 92.37M | 21.23M → 21.18M | 7.35 → 7.18 | 30,704 → 30,704 |
  | `record_build` | Clang | 86.83M → 85.63M | 20.71M → 20.07M | 7.03 → 6.78 | 26,072 → 26,040 |
  | `map_field` | GCC | 196.97M → 195.26M | 52.92M → 52.85M | 12.01 → 11.96 | 43,952 → 43,960 |
  | `map_field` | Clang | 193.78M → 191.94M | 54.36M → 54.00M | 12.34 → 12.19 | 35,128 → 35,144 |

  - **`map_field`, first attempt.** Releasing a duplicate key through
    the generic `fc_val_release` raised instructions under GCC
    (196.97M to 197.96M). There are 150,000 writes to an existing key
    and 50,000 new keys. The direct string release fixed it; the table
    shows the result.
  - **`return_local` cycles.** At default flags it takes more cycles
    with moves, on 3 fewer instructions per call. At 1,000,000 calls
    (`-r 15`):
    - default flags: GCC 126.97M → 136.64M cycles (+7.6%), Clang
      132.59M → 138.42M (+4.4%);
    - `-falign-loops=32` alone: no change;
    - `-falign-functions=64`: GCC 127.44M → 126.80M cycles (25.36 →
      24.59 ms), Clang 128.98M → 126.42M (25.06 → 24.53 ms).

    **This is a regression at default flags, recorded and not
    resolved.** `return_local` is 4–8% slower in cycles and about 4%
    in time with moves on, under both compilers. It is not shown to be
    harmless:
    - The evidence points to code layout. The loop differs only by
      the folded retain and release. The extra cycles are in
      `malloc`, `free` and `memmove`, which the change doesn't touch.
      The runtime's functions sit 32 bytes apart between the two
      builds, and aligning functions to 64 bytes reverses the result.
    - It doesn't prove layout is the only cause. No global alignment
      flag is added for this benchmark.
    - The other two workloads are faster in time under both
      compilers. `return_local` stays in RI0 and is remeasured with
      each slice.

O3's exit checks: met, with the `return_local` default-flags regression
recorded above. The full gate's result is in the commit's report.

## RI1 as accepted

Proposed 2026-12-13, after O3's exit checks were met, and accepted the
same day as proposed. RI1 is ADR 0059's fusion over record pipelines
(its section 3), on this ADR's facts.

### What RI0 and `explain resources` show

- `record_pipeline` (RI0's workload for RI1) runs `txs.filter(t =>
  t.approved).map(t => t.amount).sum()` over 100,000 records, 20
  times. Each pass builds two temporary arrays: the filter's result,
  grown push by push, and the map's, sized up front. Then
  `fc_arr_sum_int` runs over the second. The canonical and auto
  profiles are identical: nothing fuses it today.
- `explain resources` shows the cost as two `create`s and two
  `release`s at line 13, "built and freed in the same statement", with
  no reason they are needed and no mark for a later slice.
- The same program with the chain written by hand as a loop over
  `txs` (scratch, not committed) prints the same total:

  | | chain (today) | loop by hand |
  |---|---|---|
  | allocations | 82 | 2 |
  | resizes | 315 | 15 |
  | bytes allocated | 54,709,048 | 2,097,208 |
  | peak live bytes | 4,727,800 | 2,097,208 |
  | releases | 41 | 1 |
  | instructions, GCC | 71.3M | 21.5M |
  | time, GCC | 10.54 ms | 2.06 ms |
  | instructions, Clang | 85.0M | 21.4M |
  | time, Clang | 14.61 ms | 1.99 ms |

  `perf stat -r 20`, WSL2; both programs include building `txs`.
- ADR 0018's fusion handles only `[int]` chains ending in `reduce(0,
  (acc, x) => acc + x)` over a local, under `FC_SYMBOLIC`, with
  interval proofs for its narrow accumulators. Records never reach it.
- In the repository's programs, the chains over non-integer elements
  that end in a reduction are:
  - `record_pipeline`'s `filter`, `map` and `sum` over records;
  - `examples/tour/report.fc`'s `lines.map(l => l.ms).sum()`;
  - `tests/golden/generics.fc`'s `xs.filter(y => y == x).count()`
    over `T`;
  - `std/http.fc`'s `allow_header`, a `map` and `reduce` over `[str]`.

  `std/json.fc`'s `shown_keys` ends in an array, not a reduction.

### Decision

1. **What fuses.** A chain is a source array, one or more `filter` and
   `map` stages with one parameter each, and a terminal: `sum`,
   `count`, `reduce`, `any`, `all` or `find`. A fused chain is one loop
   over the source. Each element passes through the stages in order,
   and the terminal consumes what comes out. No temporary array is
   built. ADR 0059 names records. The proof below doesn't depend on
   the element type, so RI1 takes any element type. The exception is
   a chain ADR 0018's integer fusion already takes, whose lowering
   stays as it is.
2. **What has to be proved.** The unfused chain runs stage by stage:
   every filter over every element, then every map, then the terminal.
   The fused loop runs element by element. The two are
   indistinguishable when:
   - **Stages are pure.** A filter or map lambda reads its parameter,
     fields and tuple fields of it, captured immutable locals and
     literals. It combines them only with comparisons (scalars and
     strings), `and`, `or`, `not`, `if … then … else` and float
     arithmetic. None of these can fail, panic, allocate, call
     anything or change anything. A map's result is either a scalar
     or borrowed from the element or a literal, so it needs no count
     and lives only for the iteration.
   - **At most one part of the chain can fail.** Integer arithmetic,
     indexing, division, calls and allocation can fail or panic.
     Purity keeps them out of the filter and map stages. The terminal
     may fail: `sum` over `[int]` overflows, and a `reduce` lambda
     may do anything. When only the terminal can fail, the first
     failure is at the same element, with the same operation and line,
     in either order: the stages before it are pure and the elements
     arrive in the same order. A chain with a stage that can fail
     isn't fused.
   - **The terminal sees the same elements in the same order.** Each
     terminal keeps its arithmetic and order: `sum` over `[int]` with
     `fc_add` at the chain's line, `sum` over `[float]` with the
     runtime's Neumaier summation in index order (so the result is
     bit-identical), `count` as a counter, `reduce` with its lambda.
     `any`, `all` and `find` stop at the first decisive element, which
     the unfused chain reaches after running pure stages over more
     elements, which nobody can observe. `find` retains the element
     it returns, as it does today.
   - **The source is evaluated once.** It is evaluated where the chain
     starts and held as it is today: a temporary is owned and
     released after the loop, and a binding or field is read in place.
     No stage can write anything, so the source can't change during
     the loop, the same argument as O2's.
3. **One analysis.** The chain facts are part of the ownership facts:
   `FnFacts.chains`, one per chain ending in a terminal over a filter
   or map. Each has the terminal's `HExpr` address, its line, its
   stages, and either fused or the reason it's kept: a stage that can
   fail, at its line and the operation; a stage that allocates or
   calls; or a chain ADR 0018 takes. The emitter fuses only at
   addresses the facts mark, and computes nothing itself.
4. **Switch.** `FASTC_PIPELINE_FUSION`: on by default, off in the
   canonical profile. With research controls, `all` fuses every chain
   of the right shape, proof or not. It is for the sabotage test
   only. With the switch off, generated C is byte-identical to
   before RI1.
5. **Verification.** A fused chain's result can't be checked against
   itself at run time. So RI1 is verified as ADR 0059 asks, by an
   independent oracle, extending ADR 0032's. It is test-only Rust:
   - Records have int, bool, str and float fields, from generated
     inputs: empty, all rejected, all kept, lengths 0 to 33, and
     values at the int64 limits.
   - Chains of filters and maps end in each terminal. Expected
     results and first failures are evaluated stage by stage, with
     i128 sums and Neumaier float sums.
   - It imports nothing from the compiler and never uses the
     compiler's output as its expectation.
   - Each case runs fused and unfused, in debug and release builds,
     under GCC and Clang.
   - It includes the counterexample that makes the one-failure rule
     necessary: a map whose overflow comes at a later element than
     the sum's.
   - Sabotage: with `FASTC_PIPELINE_FUSION=all`, that counterexample
     fuses, and the oracle reports the changed failure.
6. **`explain resources`.** A fused chain is an operation (`fused`,
   "filter, map and sum in one loop: no temporary arrays"). A kept
   chain's temporaries give the reason ("kept: the map at line 9 can
   overflow, and so can the sum"). With the switch off, the
   temporaries of a chain the facts prove are marked `[removable:
   RI1]`. `--facts` lists every chain, fused or kept, with the reason.
   The agent quickstart and `fastc examples` show a record chain fused
   and one kept, with the report. They say that RI1 adds no syntax
   and changes no result or failure.

### Not in RI1

- Chains that end in an array (`filter(…).map(…)` materialized): one
  output array instead of one per stage. They need the output's
  ownership and growth decided, so they get a later revision.
- Stages that allocate or can fail. They need either a per-element
  release of what a stage builds, or a proof that two failures can't
  both happen.
- `sort_by`, `enumerate` and `take` in a chain.
- Fusing across statements (`ys = xs.filter(…)` then `ys.sum()`), which
  needs `ys`'s last use from O3's facts and its storage from O4.
- Changes to ADR 0018's integer fusion.

### Exit checks

- RI0, counts written before the run, from the loop by hand:
  `record_pipeline` 82 allocations to 2, 315 resizes to 15, bytes
  allocated 54,709,048 to 2,097,208, peak live bytes 4,727,800 to
  2,097,208, 41 releases to 1. No workload's counters rise against
  canonical. Instructions, cycles, elapsed time and binary size are
  recorded with the switch on and off, under GCC and Clang.
- Engagement and rejection fixtures, expectations by hand:
  - Fused: each terminal; records, strings and generics; a source
    that is a temporary, a binding and a field; a map borrowing a
    string field; a float sum bit-identical to the unfused one.
  - Kept: a stage with integer arithmetic before an int `sum`; a stage
    that calls a function, indexes, divides or allocates; a chain ADR
    0018 takes.
- The oracle and its sabotage, as in item 5.
- Behaviour: a golden program covering:
  - an overflow in `sum` at a known element, with its message;
  - a failing `reduce` lambda;
  - `any`, `all` and `find` stopping early;
  - chains inside lambdas and loops;
  - empty sources.

  It prints the same with the switch on and off, in debug and release
  builds, under the sanitizers and the leak tracker.
- With the switch off, generated C is byte-identical to before RI1.
- GCC and Clang, the sanitizers, the golden tests and the full gate.

## RI1 as implemented

Implemented 2026-12-14, behind `FASTC_PIPELINE_FUSION` (on by default,
off in the canonical profile, `all` only with research controls). No
syntax, result, effect or failure changes.

- **Facts.** `ownership/chains.rs`: `FnFacts.chains`, one `ChainFact`
  per terminal (`sum`, `count`, `reduce`, `any`, `all`, `find`) over at
  least one one-parameter `filter` or `map`. Each fact has the
  terminal's and the stages' `HExpr` addresses, the statement's line,
  and either fused or `Kept`. `Kept::Integer` is exactly when ADR
  0018's `pipeline_reduce` takes the chain, the same test its lowering
  makes. Otherwise the first stage that isn't pure gives the reason:
  - `Fails(op)`: integer `+`, `-`, `*`, `/`, `//`, `%`, `<<`, `>>`,
    negation, an index, a key lookup, `?`, a conversion or `panic`;
  - `Calls`: a call of any kind, or a comparison that isn't of scalars
    or strings;
  - `Allocates`: a new value, a builtin or another loop;
  - `Unproven`: a `match`, `catch` or optional;
  - `Counted`: a map whose value needs its own count and isn't read
    from a binding, a field of one, or a literal.
  A `reduce` whose stages are all pure is still kept, as `Kept::Start`,
  when its starting value may change a variable (a call with a `mut`
  argument, `xs.pop()` and the other in-place methods, an `extern` call
  writing a lent `mut [byte]` buffer, an assignment):
  written order reads the source and runs the stages first, and one
  loop would run them after it (added 2026-12-20).
- **Emitter.** `fuse.rs`: at an address the facts mark, one loop over
  the source, evaluated once as the unfused chain evaluates it. Each
  element passes through the stages in order, with `continue` for a
  rejected one. The terminal keeps its arithmetic and its order:
  - `sum` over ints is `fc_add` at the chain's line;
  - `sum` over floats is `fc_sum_float_step`, the runtime's Neumaier
    step, which `fc_arr_sum_float` now calls too, so the bits are the
    same;
  - `count` is a counter;
  - `reduce`, `any`, `all` and `find` keep their lambdas, their early
    stop and `find`'s retain of what it returns.
- **Switch.** `FactUse` again: `Proven` fuses the chains the facts
  prove. `Unproven` (`all`) adds those kept only for a stage that can
  fail. Chains kept for a call, an allocation or a counted value aren't
  fused even then: their values would need releasing per element. With
  the switch off, the C for 196 programs (every `.fc` in the
  repository but std and the error fixtures) is byte-identical to
  `97a3a8d`'s. With it on, 5 of them fuse a chain: `record_pipeline`,
  `examples/tour/report.fc`, and the golden programs `generics`,
  `generic_types` and `lambdas`.
- **Report.** A fused chain is an operation, `fused`. For the report
  only, the emitter writes a `/* chain stage: t5 of chain 2 */` comment
  after each stage's array (`EmitOptions.explain`, never set for a
  build). `explain resources` reads those comments and doesn't list
  them. It says why each array was built:
  - "a stage's array, kept: …" with the reason;
  - with the switch off, "not needed" and `[removable: RI1]`.

  The totals line counts fused chains, and `removable:` counts arrays
  by RI1. `--facts` prints `chain line N: fused|kept, reason`.

### Deviations from "RI1 as accepted"

- **The pure set is a little wider.** It adds `&`, `|`, `^` and `~` on
  integers, which can't fail, and an array's `count()`.
- **Float ordering comparisons can fail.** `<`, `<=`, `>` and `>=` on
  floats panic on NaN, so they are not in the pure set. A chain whose
  one such stage is the only part that can fail stays fused when the
  terminal visits every element in order (`count`, `sum` over
  `[float]`): the first NaN is then reached at the same element in
  either order. Otherwise the chain is kept, with "a float comparison"
  as the reason. Float arithmetic and `==` can't fail and stay pure.
- **The reasons are by stage, not by line.** The report says "the map
  (step 1) can fail at *", not "the map at line 9 can overflow, and so
  can the sum". The facts have the statement's line, the first line of
  a statement over several.
- **`Unproven` and `Counted` are reasons of their own.** The proposal
  named "a stage that allocates or calls". A `match` in a stage was
  first reported as building a value, which isn't what it does.
- **The fixtures are named for chains.** `tests/fusion/chains.fc` and
  `chains.chains` hold the exact chain lines of `--facts`, not a
  `.facts` file. The rest of a function's facts are already covered by
  `tests/ownership`.
- **`all` fuses less than "every chain of the right shape".** See
  Switch above.
- **GCC and Clang are the gate's two runs.** The oracle runs in both,
  not as a matrix inside the test.
- **The report first matched arrays to chains by line.** That
  misattributed the arrays of an outer `map` and an array literal on a
  line with a nested chain. The report test caught it, and the
  comments replaced the line match.
- **Retains are left unmarked.** An unfused `filter` over a record type
  that needs dropping retains each element it keeps. Fusion removes
  those retains too, but the report marks only arrays `[removable:
  RI1]`.

### Expectations corrected

Every expectation was written by hand before the run. These were wrong,
and each correction was reasoned from the source, not copied from the
output:

- `tests/fusion/chains.chains`, the two chains in `main`. I miscounted
  their lines (46 and 48, really 49 and 51). And `t.amount > i * 10`
  multiplies integers inside a stage, which can overflow, so keeping
  that chain was right. The fixture now computes the limit before the
  chain, so a fused chain in a loop stays covered. Splitting a long
  `print` for `fastc fmt` later moved both lines to 50 and 52.
- `resources.rs`'s 3-record test. I predicted 2 + 4p allocations
  unfused and 2 fused, taking every array to be a header plus a data
  block. But `fc_arr_new` stores elements inline when they fit in
  `FC_ARR_INLINE_MAX`. So the 3-record source is one block, and each
  pass makes three: the filter's header, its data block at the first
  push, and the map's sized array, inline. That gives 1 + 3p unfused
  and 1 fused.
- `tests/golden/fusion.out` and `.stderr` were corrected before the
  first run, on rereading. The loop gives `5 [3, 2]`: counts 3, 2 and
  0 over limits 0, 6 and 12. The overflow is on line 35.

### Results

RI0 (`bench/resources.py --counts-only`), `record_pipeline`, canonical
then auto, as predicted in "RI1 as accepted":

| | canonical | auto |
|---|---|---|
| allocations | 82 | 2 |
| resizes | 315 | 15 |
| bytes allocated | 54,709,048 | 2,097,208 |
| peak live bytes | 4,727,800 | 2,097,208 |
| releases | 41 | 1 |
| binary bytes (GCC) | 26,352 | 22,256 |

No other workload's counts changed, and none rises against canonical.

`record_pipeline` with the switch off then on (`perf stat -r 30`,
WSL2, informal):

| | GCC off | GCC on | Clang off | Clang on |
|---|---|---|---|---|
| instructions | 71.28M | 22.84M | 85.04M | 21.37M |
| cycles | 22.94M | 6.62M | 44.23M | 5.11M |
| time | 11.12 ms | 2.25 ms | 14.71 ms | 2.01 ms |
| binary bytes | 26,352 | 22,256 | 21,800 | 21,760 |

The loop written by hand ("RI1 as accepted") takes 21.50M instructions
under GCC and 21.37M under Clang. The fused chain takes 6% more under
GCC and the same under Clang.

### Checks

- `crates/cli/tests/pipeline_fusion.rs` (`research-controls`):
  - the chain facts against `tests/fusion/chains.chains`;
  - the fixture's output with the switch on and off, in debug and
    release builds;
  - the count of fused chains in the C: 13 by default, 0 off, 0 in
    canonical, 16 with `all`;
  - the report's fused, kept and `[removable: RI1]` lines.
- The oracle, `crates/cli/tests/record_oracle`:
  - 38 inputs: lengths 0 to 33, plus all rejected and all kept at 9
    and 17, with the int64 limits in compared and maxed fields;
  - 13 chains, one of them kept; 1,976 comparisons;
  - three failing programs: the map failing after the sum would, a
    `sum` overflowing at a known element, and a `reduce` below the
    minimum.

  Every case runs fused and unfused, in debug and release builds.
- Sabotage: with `all`, the counterexample's failure changes from
  `4611686018427387904 * 2` to `9223372036854775806 + 4`, and the test
  sees it.
- Golden tests, in debug builds (sanitizers and leak tracker) and
  release builds:
  - `fusion.fc`: an int, float and empty `sum`, an early stop in `any`,
    `all` and `find` with effects in the terminal, a string `reduce`,
    chains in a loop and in a lambda, and a `sum` overflowing at a
    known element;
  - `fusion_reduce.fc`: a `reduce` step failing partway.

  Both give the same output with the switch on and off.
- `resources.rs`: 1 + 3p allocations unfused and 1 fused.
- The example `examples/ownership/chains.fc` (`fastc examples chains`).

## O4 as accepted

Proposed 2026-12-14, after RI1's exit checks were met, and accepted the
same day as proposed. O4 is section 6's reuse in place, for arrays.

### What RI0 and `explain resources` show

- Section 6's exit is ADR 0064's: `t = t.map(f)` 1,000 times over 1M
  floats makes one allocation. `std.tensor` doesn't exist yet, so O4
  is stated for arrays, the storage tensors will use. Measured on the
  same program over `[float]` (scratch, not committed; GCC unless
  noted; `perf stat -r 5`, WSL2):

  | | `xs = xs.map(x => x * 0.5 + 1.0)` | the same loop by hand, `xs[i] = …` |
  |---|---|---|
  | allocations | 2,003 | 3 |
  | bytes allocated | 8,008,056,120 | 8,000,120 |
  | peak live bytes | 16,000,112 | 8,000,120 |
  | releases | 1,002 | 2 |
  | instructions, GCC | 16.0G | 7.0G |
  | time, GCC | 1,012 ms | 193 ms |
  | instructions, Clang | 17.0G | 2.75G |
  | time, Clang | 1,101 ms | 98 ms |

  Each pass allocates a new 8 MB array, while the old one lives until
  the assignment, so the peak is two arrays. `explain resources` shows
  "a new value: the statement's result" at the `map`, and has no reason
  why the old array's storage couldn't be used.
- Some of the gap to the hand loop isn't allocation. The hand loop
  writes in place and Clang vectorizes it, while the map pushes each
  element (`FC_ARR_PUSH`, a capacity check each time). O4 writes by
  index into storage of known length, which removes both.
- ADR 0064's second exit, `t.set` constant in n, already holds for
  arrays: `xs[i] = v` in a loop over `[0].repeat(n)` makes 3
  allocations at n = 1,000 and at n = 1,000,000. Copy-on-write copies
  only when the array is shared or a view (`fc_arr_unique`). O4 keeps
  that as a check, not new work.
- Exclusivity at run time already has a definition: `fc_arr_unique`
  changes an array in place when its count is one and it isn't a view
  (`owner` is NULL). A slice of 64 bytes or more is a view, pointing
  into its root's buffer and holding a count on it. Debug builds keep
  a registry of the arrays loops read without a snapshot (O2), and
  `FC_BORROW_CHECK` panics if one is changed.

### Decision

1. **What is reused.** A `map` or `filter` over an array of plain
   elements writes its result into its source's storage instead of a
   new array, in two forms:
   - **Reassignment:** `x = x.map(f)` or `x = x.filter(p)`, with `x` a
     local that isn't a parameter. The statement overwrites `x`, so its
     old value is dead after it, whatever comes later.
   - **Last use:** `y = x.map(f)` or `y = x.filter(p)` (also as a `let`
     or a returned value), where O3's facts prove this is `x`'s last
     use (a proven move), and the result's element type is `x`'s.

   Plain means elements that don't need dropping: ints of any width,
   floats and bools. Strings, records and nested arrays are a later
   revision. A new element there may borrow from the old one it
   replaces, so the release order needs its own argument.
2. **What has to be proved, statically.** Section 6's conditions, for
   these forms:
   - **Nothing else reads the source during the loop.** `x` occurs
     once in the statement: not in the lambda, not in the other
     operand. An element written at index `w` is never read again,
     because a `map` writes at `w = i` after reading `i`, and a
     `filter` at `w <= i`.
   - **Same size and representation.** The element type is the same,
     which reassignment guarantees, and the layout is the same. A local
     ADR 0029 stores narrow (`narrow_local_arrays_with_pipelines`)
     isn't reused.
   - **Initialization and destruction agree.** Plain elements need no
     drop. A `filter` sets the length to the number it kept, and
     the capacity stays.
   - **Same provenance.** The new value would come from the runtime's
     allocator, which is where every array's storage comes from today.
     ADR 0066's regions and pools don't exist yet.
   - **A failure can't expose a half-written array.** The `map` or
     `filter` is the whole right-hand side, not under `?` or `catch`.
     So a lambda can only fail by panicking, which ends the program,
     or, under `serve`, the request whose frame owns `x`. Nothing can
     read `x` afterwards.
3. **What is checked at run time.** Uniqueness and views can't be known
   statically in general: an alias may hold a count, or a slice may
   point in. So the reused path keeps today's test: the storage is
   written in place only if `rc == 1 && !owner`, and otherwise a new
   array is built as today. Both are one loop with a destination
   pointer, so the lambda isn't emitted twice. Debug builds also call
   `FC_BORROW_CHECK(x, "reused in place")`, which is section 7's check
   that no loop is reading the array without a snapshot.
4. **One analysis.** `FnFacts.reuses`, one per `map` or `filter` in
   either form, has its `HExpr` address, its line, and either reused or
   the reason it isn't:
   - a parameter;
   - elements that need dropping;
   - a different element type;
   - stored narrow;
   - the source read again in the statement;
   - not the source's last use (with O3's reason);
   - under `?` or `catch`.

   The emitter reuses only at addresses the facts mark.
5. **Switch.** `FASTC_OWNERSHIP_REUSE`: on by default, off in the
   canonical profile. With research controls, `all` reuses even when
   the source is read again in the statement. It is for the sabotage
   test only. With the switch off, generated C is byte-identical to
   before O4.
6. **`explain resources`.** A reused `map` or `filter` is an operation
   (`reuse`, "writes into `xs`'s storage: no new array when `xs` isn't
   shared"). A rejected one's new array gives the reason. With the
   switch off, the arrays the facts prove are marked `[removable: O4]`.
   `--facts` lists every candidate. The agent quickstart and `fastc
   examples` show both forms, a rejection, and that a shared or sliced
   array is still copied. They say that O4 adds no syntax and changes
   no result.

### Not in O4

- Elements that need dropping (strings, records, nested arrays, maps).
- Chains ending in an array (`x = x.filter(p).map(f)`). Element by
  element in place, they need RI1's purity rule as well, and are the
  next revision with RI1's deferred chains.
- Reuse across statements: a dead block kept for a later allocation of
  the same size (section 6's frame-limited reuse).
- Maps and strings: `s = s.upper()`, `m = m.with(…)`.
- `std.tensor`, which ADR 0064 adds on this.

### Exit checks

- RI0, with a new workload `bench/resources/remap.fc` (the program
  above). Counts written before the run, from the loop by hand:
  - allocations 2,003 to 3;
  - bytes allocated 8,008,056,120 to 8,000,120;
  - peak live bytes 16,000,112 to 8,000,120;
  - releases 1,002 to 2.

  No workload's counters rise against canonical, and peak live bytes
  in particular don't. Instructions, cycles, elapsed time and binary
  size are recorded with the switch on and off, under GCC and Clang.
- `xs[i] = v` constant in n: a resources test at two sizes, written by
  hand.
- Engagement and rejection fixtures, expectations by hand:
  - Reused: both forms, a `filter` keeping none, some and all, ints of
    several widths, floats and bools.
  - Rejected: each reason in item 4.
  - Not reused at run time: an alias holding a count (`ys = xs` before
    `xs = xs.map(f)`), a live view (`v = xs[0..20]`), and a loop over
    `xs` with a snapshot. Each prints what canonical prints: the alias
    and the view keep their old values.
- Behaviour: a golden program covering:
  - a `map` panicking partway, with its message;
  - reuse in loops and lambdas;
  - empty arrays;
  - inline arrays (8 or fewer elements);
  - the shared, view and snapshot cases.

  It prints the same with the switch on and off, in debug and release
  builds, under the sanitizers and the leak tracker.
- Sabotage: with `all`, `xs = xs.map(v => v + xs[0])` is reused and
  prints something else. The test sees the difference against
  canonical.
- With the switch off, generated C is byte-identical to before O4.
- GCC and Clang, the sanitizers, the golden tests and the full gate.

## O4 as implemented

Implemented 2026-12-14, behind `FASTC_OWNERSHIP_REUSE` (on by default,
off in the canonical profile, `all` only with research controls). No
syntax or result changes.

- **Facts.** `ownership/reuse.rs`: `FnFacts.reuses`, one `ReuseFact`
  per `map` or `filter` over a local that is the whole value of an
  assignment, a `let` or a `return`. It is either reused or rejected
  with a reason:
  - a parameter;
  - elements that need dropping;
  - a different element type;
  - a definition other than `let` or assignment;
  - the source occurring again in the statement;
  - not the last use, with O3's reason.

  A reassignment of the source is `Form::Reassign`. Anything else needs
  O3's proven move at the source's read (`Form::LastUse`).
- **Emitter.** `reuse.rs`: one loop, writing through a destination
  pointer:
  - `dst` is the source when `rc == 1 && !owner`, after
    `FC_BORROW_CHECK(src, "reused in place")`, and otherwise a new array
    as before;
  - a `map` writes at `i`, and a `filter` at `w <= i` in place, or
    pushes into the new array as before;
  - for a reassignment, the old array is released only when it was
    shared, and the assignment doesn't release what it stores;
  - for a last use, the in-place path clears the local, as O3's moves
    do, so its scope end releases NULL.

  With the switch off, the C for 200 programs is byte-identical to
  `97a3a8d`'s, both new switches off. No program in the repository
  reuses: none reassigns an array to a `map` or `filter` of itself.
- **Report.** A reused `map` or `filter` is an operation, `reuse`.
  Its source line names the array built only when the source is shared,
  and the report says so for that array and for the release of the
  old one. For the report only, a candidate's new array is marked
  (`/* reuse candidate: t5 of reuse 0 */`), as chain stages are. A
  rejected candidate's array gives the reason; with the switch off, a
  proven one is marked `[removable: O4]`. The totals count arrays
  reused in place, and `--facts` prints `reuse line N of x (op):
  reused|not reused, reason`.

### Deviations from "O4 as accepted"

- **Two reasons can't occur, and are left out.**
  - "Stored narrow": ADR 0029's analysis narrows an array only when
    every use is an index read or an ADR 0018 pipeline source, and a
    reused `map` or `filter` is neither.
  - "Under `?` or `catch`": a built-in `map` or `filter` lambda can't
    fail (`?` can't leave a lambda), so the call never has a failing
    type.

  The reasoning in item 2 holds: a lambda can only panic.
- **The source can be a binding a loop defines.** It is rejected as
  "a definition other than `let` or assignment", the reason O3 uses.

### Results

RI0 (`bench/resources.py --counts-only`), `remap`, canonical then auto,
as predicted in "O4 as accepted":

| | canonical | auto |
|---|---|---|
| allocations | 2,003 | 3 |
| bytes allocated | 8,008,056,120 | 8,000,120 |
| peak live bytes | 16,000,112 | 8,000,120 |
| releases | 1,002 | 2 |

Peak live bytes rises on no workload. The only counters above
canonical are O3's `null_releases`, as before.

`remap` with the switch off then on (`perf stat -r 5`, WSL2, informal):

| | GCC off | GCC on | Clang off | Clang on |
|---|---|---|---|---|
| instructions | 16.00G | 3.50G | 17.00G | 4.75G |
| cycles | 4.58G | 0.81G | 5.14G | 1.01G |
| time | 982 ms | 155 ms | 1,091 ms | 190 ms |
| binary bytes | 35,064 | 35,064 | 30,392 | 30,392 |

Against the loop written by hand ("O4 as accepted"):
- **GCC:** the reused map takes half its instructions and is faster
  (155 ms against 193 ms).
- **Clang:** the hand loop is vectorized and still twice as fast (98
  ms). The reused map isn't vectorized, so the remaining gap is code
  generation, not allocation. It is unresolved.

### Checks

- `crates/cli/tests/ownership_reuse.rs` (`research-controls`):
  - the reuse facts against `tests/reuse/reuse.reuses`, which matched
    on the first run;
  - the fixture's output with the switch on and off, in debug and
    release builds;
  - the count of reuses in the C: 4 by default, 0 off, 0 in canonical,
    5 with `all`;
  - the report's lines.
- Sabotage:
  - with `all`, `xs = xs.map(v => v + xs[0])` prints `[2, 4, 5, 6]`,
    not `[2, 3, 4, 5]`;
  - with O2's `all`, a loop reading `xs` without a snapshot while the
    loop body reuses it panics in debug builds with "an array a loop
    reads without a snapshot was reused in place".
- The golden test `reuse.fc`, in debug builds (sanitizers and leak
  tracker) and release builds:
  - an alias, a view and a loop snapshot keeping their old values;
  - `i8`, bool and float arrays;
  - an empty array;
  - a `filter` keeping all and none;
  - reuse in a function called from a lambda;
  - a `map` overflowing partway, with its message.

  It gives the same output with the switch on and off.
- `resources.rs`:
  - 100,000 floats remapped 50 times make 3 allocations reused and 103
    not;
  - setting every element makes 3 allocations at 1,000 and at
    1,000,000 elements.
- The example `examples/ownership/reuse.fc` (`fastc examples reuse`).

## O2b as accepted

Proposed 2026-12-14, after O4, and accepted the same day as proposed. O2b
is ADR 0066's S2 annotation, `borrow`, checked on O2's facts. It is the
first slice that changes the language: a new annotation, and an error
for a parameter that doesn't keep its promise. It changes no generated
code and no RI0 count.

### What the facts show

- O2 already infers which parameters are borrowed. A function that
  only reads a parameter neither retains nor releases it (RI0's
  `param_sum`: 0 retains for 1,000,000 calls). `explain resources`
  says so (`param xs: read`), but nothing lets a program state it and
  have it kept. An edit that stores the parameter in a record or
  returns it silently brings the retains back.
- `ParamSummary` has everything the check needs: `kept`, `returned`,
  `mutated` and `invalidated`, each the union over the function, with
  callees' summaries. Escapes have a kind and a line (`kept (stored at
  line 12)`). A change to the parameter (`flow.place`) and an
  invalidating call are known, but their lines aren't recorded yet.
- The language already marks a parameter's mode the same way, after
  the colon: C interop's `out Db` (ADR 0042) is a contextual word, not
  a keyword. `borrow` appears in no program in the repository, but
  making it a keyword would break any program using it as a name.

### Decision

1. **Syntax.** `name: borrow T`, on a parameter of a function or a
   method (a function in a type's module), generic or not.
   - `borrow` is contextual. It is the annotation only when it starts
     a parameter's type and a type follows it; elsewhere it is an
     ordinary name.
   - It isn't allowed on a lambda's parameter, a function type
     (`fn(borrow T)`), a record field, an extern parameter or a test.
     Each of these is a parse error with a help line.
   - On a concrete type that needs no dropping (`borrow int`), it is
     an error: "an `int` is copied, so there is nothing to borrow".
     On a type parameter (`borrow T`) it is allowed, since `T` may
     need dropping.
2. **Meaning.** None. `borrow` asks the checker to prove what O2
   already infers. Removing it from a correct program changes neither
   behaviour nor generated C. No lifetime annotations.
3. **The check.** For each specialization of the function, the
   parameter's summary must be read only, as section 3 defines a
   borrowable parameter. Otherwise the annotation is an error naming
   the first reason, by its line:
   - `returned` or raised: "`cache` is returned at line 9, so the
     caller's value outlives the call through the result";
   - `kept`: "`cache` is stored at line 12" (or captured, or passed to
     a function that keeps it), with the escape's kind;
   - `mutated`: "`cache` is changed at line 7: a change copies it, so
     it isn't only read";
   - `invalidated`: "the call at line 15 may release or replace what
     `cache` depends on (a C call or a function value)".

   The help line says to remove `borrow`, or to keep it and change the
   function. Where the facts are pessimistic (budget exhausted, or a
   cycle not resolved), the error names that, as section 4 requires:
   the annotation is never accepted without proof. A generic function
   is checked in each specialization the program uses. An unused one
   is checked when it is used.
4. **Facts.** The flow analysis records the line of a parameter's first
   change and of the first call that invalidates it, beside the escape
   lines it has. Nothing else in the facts changes. `explain resources
   --facts` prints `param xs: read (borrow)` for an annotated
   parameter.
5. **Tooling, same batch:**
   - `fastc fmt` keeps `borrow` where it is written;
   - the editor grammar highlights `borrow` only in a parameter's type,
     with a test like `sealed.test.js`'s;
   - `fastc symbols --json` gives each parameter `"borrow": true|false`;
   - `fastc docs` shows `borrow` in signatures;
   - `--json-v1` diagnostics need no new fields;
   - capabilities and `stability.md` list `borrow_parameters` as
     experimental, checked by `scripts/check-status.py`.

   The agent quickstart gets a Borrowing section with an accepted and a
   refused example, and `fastc examples borrow` shows both.

### Not in O2b

- Contracts (`resources(heap: 0, …)`, ADR 0066 S8), which state more
  than one parameter's mode.
- `borrow` on results, fields or locals, and lifetimes. A value that
  must outlive a call is retained, as today.
- Using `borrow` in std's own signatures. That is a separate change to
  std's API, after this one is out of experimental.

### Exit checks

- Error fixtures, expected messages by hand, one for each reason:
  - returned and raised;
  - stored in a record, captured, pushed, and passed to a function that
    keeps it;
  - changed;
  - an invalidating C call and function-value call;
  - pessimistic facts;
  - `borrow int`;
  - each refused position (lambda, function type, field, extern, test);
  - a generic function refused in one specialization.
- Accepted fixtures: read-only parameters of every kind that needs
  dropping (strings, arrays, maps, records, sums, optionals, handles),
  passed on to another borrowing function, used in a loop O2 reads
  without a snapshot, and a generic one. `borrow` as an ordinary name
  still works: a local, a field, a function.
- The generated C of every accepted fixture is byte-identical with
  `borrow` removed. RI0's counts are unchanged.
- `fastc fmt` round-trips; the grammar test; `symbols`, `docs` and
  capabilities show it; `check-status.py` agrees.
- GCC and Clang, the golden tests and the full gate.

## O2b as implemented

Implemented 2026-12-14, experimental (`borrow_parameters` in
capabilities and `stability.md`). It changes no generated code and no
RI0 count.

- **Syntax.**
  - `Param.borrow` holds the word's span. `borrow` is the annotation only
    when it starts a parameter's type and a type follows it.
  - The parser refuses it, with a help line, on a record field, in a
    function type, on a C parameter and on an interface's function.
- **Checker.**
  - `Local.borrow` keeps where it was written, so generic and
    specialized copies, which clone their locals, carry it.
  - A concrete type that needs no dropping is refused when the function
    is checked: "a value of type `int` is copied, so there is nothing to
    borrow".
- **Facts.** `FnFacts.evidence` gives each parameter the lines behind
  its summary:
  - its escapes;
  - the first change to it or to storage it may share (the flow now
    records each node's first change);
  - the first call that may invalidate.

  No summary changes.
- **The check.** `ownership/borrow.rs` runs after defunctionalization,
  in single files and module graphs, and only when some parameter is
  annotated. Each annotated parameter of every compiled copy must have
  no escape, no change and no invalidation. Otherwise the annotation is
  an error naming the reason and its line, and pessimistic facts are
  refused with their reason. One error is reported per annotation,
  however many copies fail.
- **Tooling.**
  - `fastc symbols --json` gives each parameter `"borrow"`.
  - `explain resources` and `--facts` print `param xs: read (borrow)`,
    and `--json` adds `"borrow"` to each parameter.
  - The editor grammar highlights `borrow` only in a parameter's type
    (`editors/vscode/test/borrow.test.js`).
  - `fastc fmt` keeps the word as written, being token-based.
  - `fastc docs std.NAME` prints signatures from std's source, so it
    would show `borrow`, though std doesn't use it.
  - `--json-v1` diagnostics need no new fields.

### Deviations from "O2b as accepted"

- **Two refused positions don't exist.** A lambda's parameters have no
  types, and a test takes no parameters, so neither has a place for
  `borrow`. An interface's function is refused as well, which the
  proposal didn't list: it has no body to check.
- **Reason order.** The error names an escape first, then a change, then
  an invalidating call, each at its earliest line. It doesn't take the
  earliest line of all: an array the parameter is pushed into is changed
  at the `push`, before the `return` that is the real reason.
- **A record of scalars counts as copied** (`borrow Point`), as any
  concrete type that needs no dropping does.
- **No function-value call can invalidate** (added by ADR 0070,
  2026-12-15), so the exit check "an invalidating … function-value
  call" has nothing to refuse:
  - a fastc function changes only its own `mut` parameters (ADR 0073);
  - a function with a `mut` parameter can't be a function value;
  - a `borrow` parameter can't be handed to a `mut` one.

  `tests/golden/borrow.fc`'s `stepped` passes a borrowed array through a
  function value, and is accepted. `err_borrow_mut.fc` refuses both
  ways around the rule. The same golden also uses `borrow` as a local
  name, which the exit check listed and `borrow.fc` didn't have.

### What the facts refuse

The check is exactly as precise as O2's facts, which are conservative in
three ways that matter here:

- A built-in whose result needs dropping may hold any of its arguments.
  So a function returning `xs.map(f)`, `xs.join(", ")` or `xs[0]` from a
  `borrow` parameter is refused, though those results share nothing with
  `xs` that would need it retained.
- A loop's element is treated as the array. So a generic `largest[T]`
  returning an element passes for `int` and is refused for `str`.
- Any call to C invalidates, and passing a value to C keeps it. So a
  `borrow` parameter can't sit in a function that calls C at all.
  (Narrowed by the 2026-12-23 amendment: a C call given only numbers,
  `bool`s and strings doesn't invalidate.)

Making these precise changes O2's facts, and so possibly O2, O3 and O4's
code. That is a separate change, measured with RI0, not part of O2b. A
lambda that captures a parameter and is returned is reported as
"returned", the escape the facts record first.

### Checks

- `tests/golden/err_borrow.fc`, with expectations written by hand, which
  matched on the first run:
  - returned;
  - raised;
  - stored in a returned record;
  - pushed into a returned array;
  - captured in a returned function;
  - passed to a function that keeps it;
  - passed to C;
  - changed through an alias;
  - an invalidating C call;
  - a generic copy over `str`.
- `err_borrow_positions.fc` (field, function type, C parameter,
  interface) and `err_borrow_copied.fc` (`int`, a record of scalars,
  `bool`).
- A unit test: pessimistic facts are refused with their reason.
- `tests/golden/borrow.fc`, in debug and release builds, accepted:
  - arrays, passed on to another borrowing function and read in a loop
    without a snapshot;
  - a string and a map key;
  - a map;
  - a record with a string field;
  - a sum;
  - an optional;
  - a handle;
  - a generic over `int`;
  - `borrow` as a function, parameter and field name.

  One hand-written expectation was wrong and was corrected: `summary`
  of six elements is 126, not 123.
- `crates/cli/tests/borrow_parameters.rs`:
  - the golden program's C is byte-identical with every `borrow`
    removed;
  - a method in a type's module is refused there, naming its file, and
    runs once fixed;
  - `symbols`, the report, its JSON and `--facts` mark the annotated
    parameter.
- The example `examples/ownership/borrow.fc` (`fastc examples borrow`),
  with the error its refused variant gives.
- The C of the other 181 programs in the repository (golden tests,
  examples, benchmarks and the ownership fixtures) is byte-identical to
  `2f1b1db`'s.

## O5 as accepted

Proposed 2026-12-14, after O2b, and accepted the same day as proposed. O5
is ADR 0066's regions (S5), with escape as a checker rule. Scoped values
(ADR 0062 section 6) need the same rule, but std has none of the types
it names yet: transactions, cursors, tenant connections or revealed
secrets. Each of those comes with its own ADR, reusing this rule, so O5
doesn't decide them.

### What RI0 and the runtime show

- **A workload.** `requests`, a candidate RI0 workload, runs 1,000
  requests. Each parses a query string into a map and builds a reply,
  and only the reply's length survives the request. Today (GCC,
  canonical then auto):

  | | canonical | auto |
  |---|---|---|
  | allocations | 36,000 | 36,000 |
  | frees | 36,000 | 36,000 |
  | bytes allocated | 1,922,230 | 1,922,230 |
  | peak live bytes | 1,256 | 1,176 |
  | retains | 16,000 | 15,000 |
  | releases | 46,000 | 45,000 |

  That is 36 allocations and 36 frees per request for values none of
  which outlive it.
- **One allocator.** Every string, array and map is allocated through
  one allocator, `fc_rt_al`: the heap, or the leak tracker in debug
  builds (per thread; a std.par pool thread starts with the heap, ADR
  0117 section 7.2). So a region can serve everything made during its
  block, including in the functions it calls, by installing its own
  allocator for the block's extent.
- **Counts can't simply stop.** ADR 0066 S5 says region values aren't
  reference-counted. But copy-on-write decides from the count whether
  an array may change in place (O4's test, `fc_arr_unique`). Treating
  region values as immortal (`rc < 0`) would make every `push` to one
  copy it. O5 keeps the counts. Removing them needs a uniqueness proof
  for each change, which is later work, and this revises S5's exit check
  (below).
- **No `.copy()` yet.** Arrays, strings and maps have no deep copy.

### Decision

1. **Syntax.** `region name { … }` is a statement. `region` is
   contextual: it's the construct only when it starts a statement
   followed by a name and `{`, and an ordinary name elsewhere. The name
   appears in diagnostics and `explain resources`. A region has no size
   limit in O5: it grows by chunks, and exhausting memory is fatal, as
   everywhere else. `limit:` and its exhaustion behaviour wait for their
   own revision.
2. **Meaning.** Strings, arrays, maps, records and closures made while
   the block runs, in it or in any function it calls, come from the
   region's chunks. When the block ends by any path (its end, `return`,
   `break`, `continue`, a failure leaving it), they are all freed
   together.
   - Counts work as before, so copy-on-write and O4 behave the same.
   - A release reaching zero frees nothing in the region, but still
     releases what the value holds.
   - A value from outside that is released inside the region goes back
     to the allocator it came from. The region tells its own blocks apart
     by address.
3. **Escape is refused when compiling** (section 4's row: the construct
   is refused). Inside a region, each of these is an error naming the
   path, on the facts. Values whose type needs no dropping (numbers,
   bools, records of them) are free to leave.
   - A binding declared outside the block, whose type needs dropping,
     can't be assigned or changed inside it: no `x = …`, `x.push(…)`,
     `m[k] = …` or field change. Its new value, or its grown storage,
     would come from the region.
   - `return` of a value that needs dropping.
   - An error that needs dropping leaving the block, by `fail` or `?`.
     Catch it inside the region.
   - A value passed to C, to a function value the facts can't see, or to
     a function that keeps its parameter (O2's facts), as these may keep
     it beyond the block.
   - A call that may suspend (ADR 0035's effects, as `sync` checks):
     another task would run, and allocate, inside the region.

   The exception is `.copy()`. `x = value.copy()` assigns a deep copy,
   made in the allocator outside the region, to an outer binding. It is
   the only copy, and it is explicit (ADR 0066 S5).
4. **`.copy()`.** A new method on strings, arrays and maps, and on
   records, sums, tuples and optionals holding them. It gives a deep copy
   whose storage shares nothing with the original. Outside a region, it
   allocates as usual. Handles and function values can't be copied, so
   `.copy()` of a value holding one is a type error.
5. **Nesting.** A region inside a region is allowed. Its values can't
   reach the outer region by the same rules: the outer region's bindings
   are "outside" the inner block.
6. **Runtime.**
   - `fc_region_enter` saves `fc_rt_al` and installs a region allocator:
     chunks starting at 4 KiB and doubling, with big blocks taken from
     the parent and recorded. `fc_region_leave` frees them and restores
     the parent.
   - A region keeps its first chunk for its next entry, so a region in a
     loop allocates once.
   - Runtime state that outlives a call (buffers, logs, server state)
     must allocate from `fc_heap` explicitly. The slice audits every
     such allocation.
7. **Verification (section 7).** Debug builds allocate each region value
   separately through the leak tracker and free them at the region's
   end. AddressSanitizer then reports any access after the region,
   poisoning by freeing, and the tracker checks nothing from the region
   was released after it.
8. **`explain resources`** shows each region: its allocations, and that
   they are freed together at its end. The report no longer calls those
   allocations' releases frees.

### RI0 exit check

`requests` with `handle`'s body in a region:

| | today (auto) | with a region |
|---|---|---|
| allocations | 36,000 | ≤ 2 (the first chunk, kept, and at most one more) |
| frees | 36,000 | ≤ 2 |
| peak live bytes | 1,176 | ≤ 8,192 |
| retains and releases | 15,000 / 45,000 | unchanged |

The peak is section 8's documented trade-off: a region holds its chunk.
ADR 0066 S5's "zero reference-count operations on region values" is
revised to "counts unchanged": they stay until a uniqueness proof can
replace them. No other workload changes. With no region in a program,
its C is byte-identical to before.

### Tooling, same batch

- `fastc fmt`, and the editor grammar (`region` as a keyword only before
  a name and `{`, with a test).
- `fastc symbols --locals` marks bindings inside a region.
- `explain resources` and its JSON.
- Capabilities and `stability.md`: `regions`, experimental.
- The agent quickstart: a Regions section with an accepted and a refused
  example, `fastc examples region`.

### Not in O5

- Region limits.
- Scoped std types.
- Removing counts for region values.
- Regions across a suspension.
- Sending region values to workers (there are no threads).
- Pools (S6).

### Exit checks

- Error fixtures, expectations by hand, one per escape path:
  - an outer binding assigned, pushed to, and its map and field set;
  - `return`;
  - an error by `fail` and by `?`;
  - C;
  - an unseen function value;
  - a keeping callee;
  - a suspending call;
  - a nested region reaching its parent.
- Accepted fixtures:
  - values built in called functions;
  - `.copy()` out of a region, nested and deep;
  - scalars leaving;
  - `break`, `continue` and `return` of a scalar;
  - a failure caught inside;
  - a region in a loop;
  - outer values read and released inside.
- The same output in debug (tracker, ASan) and release builds.
- A sabotage: with the check switched off for research, a value escaping
  a region is reported by ASan in debug builds.
- RI0 as above. Byte identity for programs without regions. GCC and
  Clang, the golden tests and the full gate.

## O5 as implemented

Implemented 2026-12-14, the same day it was accepted. Experimental
(`regions` in capabilities and `stability.md`).

- **Syntax.** `region name { … }`: `region` is the statement only when
  followed by a name and `{` (`StmtKind::Region`, `HStmtKind::Region`
  with its name and site). `fastc fmt` is token-based and needed no
  change; the fixtures pass `fmt --check`. A function whose last
  statement is a region that always returns ends there.
- **Runtime.** `FcRegion` and `fc_region_alloc`/`fc_region_free` in
  `alloc.c`; `fc_region_enter`/`fc_region_leave` in `rt.h` swap
  `fc_rt_al`.
  - Chunks start at 4 KiB and double up to 1 MiB. A request above a
    quarter of the largest chunk gets its own block from the root
    allocator, recorded and freed at leave.
  - Freeing inside a region does nothing for its own blocks. Blocks
    that aren't its own go back to the allocator outside it, told apart
    by address (an open-addressing set of the blocks taken). The last
    allocation grows in place.
  - One spare first chunk outlives the region, for the next entry, and
    is freed at exit. It is kept only over the heap allocator.
  - A nested region allocates from the same root as its parent, so
    leaving it returns its chunks without touching the parent's.
  - Debug builds (the leak tracker as root) give every value its own
    tracked block and free them all at leave.
  - `runtime/tests/test_main.c` `test_regions` covers adjacency,
    growth, big blocks, forwarding, nesting and debug mode.
- **Emitter.** `emit_c/src/region.rs`. A region is a C block holding
  its `FcRegion`. Every path out runs through `release_scopes_from`,
  which now ends with the leave for each region at that depth, after
  the scope's releases: the end of the block, `return`, `break`,
  `continue` and a caught failure's jump.
- **`.copy()`.** `Builtin::Copy`, checked before every other method
  (`check/src/region.rs` `copy_method`).
  - It is refused on handles, function values and opaque C types.
  - A value needing no freeing is returned as it is.
  - Anything else calls `fc_val_copy(desc, &dst, &src, allocator)`, a
    deep copy driven by the type descriptor, with `fc_map_copy` for
    maps.
  - The allocator is the `parent` of the outermost active region that
    doesn't declare the binding assigned. A copy that is returned uses
    the outermost region's parent. Outside regions it is `fc_rt_al`.
- **The check.** `check/src/region.rs` `refusals`. It runs after
  defunctionalization, next to the `borrow` check, in `check_source` and
  in module checking.
  - Each error is at the region's name, names the line, and is reported
    once, for the innermost region crossed. The rules are those of
    "O5 as accepted".
  - "Older" means declared outside the region's body and of a type that
    needs dropping. A place change counts if its value needs dropping
    or it goes through an index or a key, since either may grow
    storage.
- **Runtime audit.** Every runtime allocation through `fc_rt_al` is a
  value's own storage or a temporary freed in the same call. State
  that outlives a call already uses `fc_heap` or the C allocator:
  std.log's queue, std.sqlite's statement cache and std.http's buffers.
  No change was needed.

### Deviations from "O5 as accepted"

- **Suspension has no source test.** Effects come from
  `execution_effects` with no seeds. After defunctionalization no
  checked program has an unknown call, so no source program reaches "may
  suspend" today. The rule is covered by a unit test with seeded
  effects (`a_region_refuses_suspending_calls_and_suspending_functions`).
  The check also refuses a region anywhere in a function that may
  suspend, because the continuation emitter doesn't use the scope path
  that leaves regions.
- **Function values are seen.** Defunctionalization turns a call
  through a function value into a direct call, whose facts the check
  reads, so `h.run(word)` is accepted when the target only reads. The
  "unseen function value" refusal applies only to calls
  defunctionalization leaves. None was found in the programs tried, so
  that error fixture is missing.
- **Copying a scalar** gives the value itself, with no runtime call.
- **Tooling beyond the list.**
  - `fastc docs` lists `copy` on strings, arrays and maps, with its
    signature.
  - `symbols --locals` adds `"region"` (the innermost region a local is
    declared in, or `null`) to every local, not just to locals inside a
    region.
  - The research switch `FASTC_REGION_CHECK=off` (research builds only)
    exists for the sabotage test.

### What `explain resources` shows

- A `region` line where each region starts, and a `copy` line for each
  `.copy()` saying where it is made.
- Each release of a value declared in a region, or of a temporary
  inside it, says its memory goes back when the region ends.
- The summary counts regions and copies.
- The JSON adds the kinds `region` and `copy`.

### Checks

- **RI0 exit.** `bench/resources/requests.fc` (25890), GCC:

  | | canonical | auto | limit |
  |---|---|---|---|
  | allocations | 1 | 1 | ≤ 2 |
  | frees | 1 | 1 | ≤ 2 |
  | peak live bytes | 4,096 | 4,096 | ≤ 8,192 |
  | retains | 16,000 | 15,000 | unchanged |
  | releases | 46,000 | 45,000 | unchanged |

  `crates/cli/tests/regions.rs` asserts the auto column against the
  limits.
- **Error fixture.** `tests/golden/err_region` has expectations written
  by hand, one per path: an outer binding assigned, pushed to, and its
  map and field set; `return`; `fail`; `?`; C; a keeping callee; and a
  nested region reaching its parent.
- **Accepted fixture.** `tests/golden/region` runs in debug (tracker,
  ASan, UBSan, leak check) and release builds, with the same output. It
  covers:
  - values built in called functions;
  - `.copy()` out of a loop's region and out of nested regions, of
    records holding arrays and maps;
  - scalars leaving;
  - `continue`, `break`, and `return` of a scalar from a region in a
    loop;
  - a failure caught inside;
  - outer values read and released inside.

  Two expectations were wrong as first written and corrected with
  reasons. The total is 72, not 69: `lookup(4)` succeeds and adds 40.
  `first_long(1)` is 0, not 10: `"w0"` already has 2 characters.
- **Scratch checks, not fixtures.** Deep copies of an optional, a tuple,
  a sum and a map of arrays were run once in debug and release.
- **Sabotage.** With `FASTC_REGION_CHECK=off`, a string escaping into
  an outer binding is reported by ASan as heap-use-after-free in a
  debug build (`regions.rs`).
- **Byte identity.** 198 programs in the repository without regions
  give identical C against `556060a`; 92 fail to compile on both
  (modules and error fixtures).
- **Time (informal, WSL2, `perf stat -r 5`).** `requests` at 100,000
  requests, with and without the region:

  | | GCC without | GCC with | Clang without | Clang with |
  |---|---|---|---|---|
  | instructions | 1.770 G | 1.338 G (−24.4%) | 1.822 G | 1.397 G (−23.3%) |
  | cycles | 373.7 M | 302.3 M (−19.1%) | 412.1 M | 313.7 M (−23.9%) |
  | task-clock | 72.0 ms | 58.0 ms | 78.7 ms | 60.2 ms |

  The binary grows from 49,632 to 58,440 bytes with GCC, and from 40,216
  to 44,768 with Clang.
- **Other tests.**
  - The runtime suite passes with and without ASan (1,022 and 1,020
    checks).
  - Unit tests, the `symbols` and `docs` tests, and the editor tests
    (`region.test.js`) pass.
  - `scripts/check-status.py` passes.
  - The full gate passes, 16/16 stages in 581 s. Earlier runs found
    three problems, now fixed:
    - `fc_map_copy` was missing from the classified constructors.
    - ADR 0042's extern count was stale: `err_region.fc` adds one block,
      making 30.
    - Two races outside O5 that its new runtime hash exposed. Parallel
      resource tests rewrote a shared C-compiler script while another
      test ran it; now each renames its own copy into place. Parallel
      `fastc` processes unpacking the same runtime file could see the
      copy another process had just replaced, with no links left, and
      refuse it as unsafe. `cache_paths.rs` now walks the path again
      instead: 0 failures in 60 runs, against about 3 in 85 before.
  - One run failed only `log_cost`, std.log's throughput comparison:
    9.2% with an 8.9% spread. The base commit `556060a` measured 6.5%
    with an 11.3% spread on the same machine, also inconclusive, and the
    benchmark's generated C is identical. The next run passed.

## O6 as accepted

Proposed 2026-12-14, after O5, and accepted the same day as proposed. O6 is ADR 0066's owned blocks (S7): the
first linear type, with *live at exit* as a checker rule (section 11).
It is the manual heap. A block is allocated and freed where the program
says, has no count, and every misuse is refused when compiling.

### What RI0 and the generated C show

- **Inside one function, arrays are already close to manual code.** A
  4 KiB `[byte]` buffer filled and summed in one function compiles to
  the following, with nothing per element but the bounds check:
  - one allocation, plus the one-element literal `repeat` copies;
  - one copy-on-write check, hoisted out of the loop ("nothing in the
    loop can share it");
  - a loop reading in place (O2);
  - one release.

  A block would save almost nothing there.
- **Handing a buffer to a function that changes it copies it.**
  `bench/resources/buffers.fc` runs 20 rounds. Each fills a 1 MiB
  buffer through `stamp(buf, seed) -> [byte]`, which writes every
  element and returns it, reads it, then does the same with a second
  buffer. Today (GCC, canonical then auto):

  | | canonical | auto |
  |---|---|---|
  | allocations | 200 | 200 |
  | frees | 200 | 200 |
  | bytes allocated | 83,892,840 | 83,892,840 |
  | peak live bytes | 3,145,896 | 3,145,896 |
  | array clones | 40 | 40 |
  | retains | 120 | 40 |
  | releases | 240 | 160 |

  Every call to `stamp` clones its megabyte. The caller moves the
  buffer at its last use (O3), but parameters are borrowed: the caller
  still owns the reference during the call and releases it after. So
  `mut out = buf` in the callee takes a second reference, and the first
  write finds the buffer shared. Half the bytes allocated are those
  clones. The peak holds three buffers: the scratch buffer stays alive
  until `work` ends, though it is last read halfway through.

  Time, informal (WSL2, `perf stat -r 5`): GCC 1.428 G instructions,
  302.1 M cycles, 70.3 ms; Clang 1.386 G, 294.3 M, 67.9 ms.
- **Not only blocks could remove the clone.** A parameter the caller
  moves at its last use could be passed *owned*, with no new syntax, as
  an optimization on O3's facts. That would remove the 40 clones for
  arrays. It wouldn't free the scratch buffer early, give a block's
  guarantees, or let code state where memory is returned. It is
  recorded here as a candidate optimization, separate from O6, to be
  proposed with its own counts.
- **The fact O6 needs doesn't exist yet.** O1 left *live at exit* to
  O6. The facts know each use and each last use, but not whether a
  value is still owned and unconsumed where a path leaves a function.

### Decision

1. **The type and functions.** `std.memory` declares, with ADR 0062
   slice 4's `builtin` declarations:
   - `Block[T]`, where `T` is a plain element: an integer of any width,
     `byte`, `float` or `bool`. Blocks of strings, arrays, records or
     handles wait for a rule about what freeing a block frees.
   - `memory.alloc(T, n) -> Block[T]`. The type is an argument, as in
     `x.to(i32)`, because explicit type arguments (ADR 0058) weren't
     implemented then (they are since ADR 0083 DB2, for generic
     functions; `memory.alloc` keeps this form). The memory is zeroed. `n` must not be negative, which
     is checked like any length. Exhausting memory is fatal, as
     everywhere else (the resource exhaustion contract). A failing
     `alloc` waits for limits.
   - `memory.free(b)`, which consumes `b`.
   - `b[i]` and `b[i] = v`, bounds-checked like arrays; `b.count()`; and
     `for x in b` and `for i, x in b.enumerate()`, reading in place.
   - `memory.to_array(b) -> [T]`, a copy that leaves `b` owned.

   No syntax changes: the parser, `fastc fmt` and the editor grammar see
   ordinary names and calls.
2. **Linearity.** Every path must consume a block exactly once, by
   `memory.free(b)`, by `return b`, by assigning it (`c = b` moves it),
   or by passing it to a `Block[T]` parameter, which then owns it and
   must consume it in turn. Inside a function, each `Block` binding is
   *owned*, *consumed* or *maybe consumed* at each point. These are
   refused when compiling, naming the binding and both lines:
   - a path leaving the function (end, `return`, `break` out of the
     binding's scope, `fail`, `?`) with the block owned: a leak;
   - a use, or a second consumption, where the block is consumed or
     maybe consumed: use after free, double free;
   - a block declared outside a loop and consumed inside it, unless the
     same iteration gives it a new block before the loop repeats;
   - assigning to an owned block binding (`b = memory.alloc(…)`) without
     consuming it first.
3. **Borrowing a block.** A `borrow Block[T]` parameter (O2b) doesn't
   consume: the callee may read the block, and the caller still owns
   it. Writing elements needs ownership, so a function that changes a
   block takes it and returns it: `b = stamp(b, seed)`. That is a move
   each way, with no copy.
4. **What a block can't do.** It can't be:
   - stored in a record, tuple, optional, array or map;
   - captured by a function value;
   - passed to C, or printed (`print(b)` is refused; print
     `memory.to_array(b)`);
   - passed to a generic function's type parameter. Generic code may
     copy a value of its type parameter, so instantiating it with a
     block is refused.

   Each of these waits for its own rule, so the guarantee doesn't weaken
   quietly.
5. **Regions.** Blocks come from the heap, never from a region: `alloc`
   uses `fc_heap` explicitly. A block made inside a region may leave it
   (O5's check treats `Block` like a value that needs no freeing), and
   freeing it inside a region frees it.
6. **Runtime.** `FcBlock { void *ptr; usize len; }`, passed by value: 16
   bytes, no header, no count. `fc_block_alloc` and `fc_block_free` call
   the heap allocator, or the leak tracker in debug builds.
7. **Verification (section 7: "every exit path consumed the block
   exactly once").** In debug builds each block is a tracked allocation.
   - The tracker reports a block never freed, at exit.
   - Freeing a block twice, or freeing something that isn't a live
     block, panics with "ownership fact violated (compiler bug)".
   - AddressSanitizer reports a use after free.
8. **Analysis failure (section 4: must-consume).** A function using
   blocks whose analysis can't finish, within budget or because of an
   unknown, is refused, naming the reason. No program without blocks
   changes.
9. **`explain resources`** shows each block's allocation, its moves and
   where it is freed or returned. For each `Block` binding, `--facts`
   shows its state at every exit.

### RI0 exit check

`buffers` with blocks. `stamp` takes and returns a `Block[byte]`,
`checksum` borrows one, and `work` frees the scratch block once it is
read, before allocating the second. Output unchanged (5111763922):

| | arrays (auto) | blocks |
|---|---|---|
| allocations | 200 | 40 |
| frees | 200 | 40 |
| bytes allocated | 83,892,840 | 41,943,040 |
| peak live bytes | 3,145,896 | ≤ 1,052,672 (one block and 4 KiB) |
| array clones | 40 | 0 |
| retains and releases | 40 / 160 | 0 / 0 |

Time is reported against the figures above, not set as a threshold.
With no block in a program, its C is byte-identical to before.

### Tooling, same batch

- **No change needed:** the parser, `fastc fmt` and the grammar, since
  `Block` and `memory.…` are ordinary names. The editor test checks the
  grammar has no special case.
- `fastc docs Block --json` and `fastc docs memory` list the functions,
  and `symbols` shows `Block[T]` types.
- `explain resources`, its JSON and `--facts`, as above.
- Capabilities and `stability.md`: `owned_blocks`, experimental.
- The agent quickstart: an Owned blocks section with accepted and
  refused examples, and the example `examples/memory/blocks.fc`
  (`fastc examples blocks`).

### Not in O6

- Blocks of anything but plain elements, and blocks in collections or
  records.
- Blocks passed to C (`ptr`, ADR 0042), `resize`, slices of a block,
  `alloc_uninit` and `unsafe` (S9).
- Writing through a borrowed block.
- Owned parameters for arrays (the candidate above).
- Pools (S6) and resource contracts (S8). S8 reuses O6's live-at-exit
  fact for handles that must be closed.

### Exit checks

- **Error fixtures**, expectations written by hand, one per path:
  - a leak at the end, at `return`, at `break`, at `fail` and at `?`;
  - a leak on one branch only;
  - use after free, and use after a move into a call;
  - a double free;
  - a block consumed in a loop;
  - assigning over an owned block;
  - a block stored in a record, an array and an optional;
  - a block captured, passed to C, printed, written in a log, and given
    to a generic function;
  - writing through a borrowed block;
  - a block of `str`.
- **Accepted fixtures:**
  - a block freed on every branch;
  - returned, moved, and passed to a consuming function and returned;
  - borrowed and read;
  - reassigned after `free`;
  - a block per loop iteration;
  - a block crossing a region;
  - `to_array`;
  - `for` and `enumerate`.
- The same output in debug (tracker, ASan, UBSan) and release builds.
- **Sabotage:** with the linear check switched off for research, a leaked
  block is reported by the tracker, a double free panics, and a use
  after free is reported by ASan, all in debug builds.
- RI0 as above. Byte identity for programs without blocks. GCC and
  Clang, the golden tests and the full gate.

## O6 as implemented

Implemented 2026-12-14, the same day it was accepted. Experimental
(`owned_blocks` in capabilities and `stability.md`, and `memory` among
the std modules).

- **The module.** `std/memory.fc` declares `builtin type
  Block[T](elements: [T]) opaque` and `alloc`, `free` and `to_array`
  with `= builtin`. They are registered in `check/src/builtins.rs`
  (`Known::MemoryAlloc`, `MemoryFree`, `MemoryToArray`,
  `KnownType::Block`). The declared field only gives `T` a use; the
  compiler never builds the record. `Block[T]` resolves to
  `Ty::Block(T)`, registered before signatures are collected so
  parameters can name it.
- **The checker** (`check/src/block.rs`):
  - The element must be an integer of any width, `float` or `bool`.
  - `memory.alloc(T, n)` takes the type as a name.
  - `b[i]`, `b[i] = v`, `b.count()`, `for x in b` and `for (i, x) in
    b.enumerate()` work as for arrays. `enumerate` walks the block
    through its own binding.
  - `borrow Block[T]` is allowed.
  - Refused at type resolution: a block inside an array, map, tuple,
    optional, function type or type argument, and in a record field.
  - Refused at the use: capture by a lambda.
  - Refused at the call: a block given to a generic function's type
    parameter.
  - `.copy()` is refused by O5's rule for values that can't be copied.
- **The linear check** (`check/src/linear.rs`) runs after
  defunctionalization, next to O2b's and O5's checks, in `check_source`
  and in module checking.
  - **States.** Each function is walked forward over the checked HIR.
    Each block binding is owned, used up (at a line, and how), maybe
    used up, or borrowed.
  - **Branches.** `if`, `match`, `&&`, `||` and a `catch` handler join
    their states.
  - **Loops.** A body runs once from its entry state. Each block from
    before the loop must be in the same state at the end of the body
    and at each `continue`. After the loop, the state is the entry
    state joined with each `break`'s. A loop over a block, `for x in b`
    or `for (i, x) in b.enumerate()`, lends it to the body: the body can
    change its elements but can't free it, hand it on or give `b` a new
    block (`err_block_loop.fc`).
  - **Exits.** Every way out of a function, a loop or a scope reports
    the blocks still held.
  - **Positions.** Every value position is classified:
    - using up: `free`, `return`, a binding or assignment, or an
      argument to a parameter that isn't `borrow`;
    - reading: an index, `count`, `to_array`, `for`, or a `borrow`
      argument;
    - anything else, which is refused for a block.
  - **Reporting.** Errors are at the binding's declaration and name the
    lines. Only a binding's first error is reported, since the rest
    follow from it.
  - `FASTC_LINEAR_CHECK=off` skips the check, in research builds only.
- **The runtime:**
  - `fc_block_alloc` zeroes the memory. A negative count panics, and the
    size is checked for overflow.
  - `fc_block_free`, in debug builds, removes the block from a set of
    live blocks. A pointer not in the set panics with "ownership fact
    violated (compiler bug)" at the program's line.
  - `fc_block_to_array` copies the elements into a new array.
  - `fc_block_idx` takes negative indices from the end, as arrays do.
  - Blocks come from the leak tracker in debug builds and from
    `fc_heap` in release builds, never from a region.
- **The emitter:**
  - `FcBlock` is passed by value, with no retain or release, since a
    block needs no drop.
  - `b[i]` is `((T *)b.ptr)[fc_block_idx(…)]`. A range loop proven in
    bounds reads `b[i]` without the check, as for arrays.
  - `for x in b` reads each element in place.
- **`explain resources`:**
  - `block alloc` and `block free` lines come from the C (`ops.rs`).
  - `move` lines, for each block assigned, returned or handed on, come
    from the linear check's events, since a move is no C operation.
  - The summary adds `blocks allocated: N, freed: N` when there are
    any.
  - `--facts` adds `blocks in fn …`: each block used up, then every way
    out (`end`, `return`, `fail`, `?`) with each block binding in scope
    and what became of it.

### Results

RI0's exit check holds, measured in the canonical and auto profiles
(GCC): output 5111763922, 40 allocations, 40 frees, 41,943,040 bytes
allocated, a peak of 1,048,576 live bytes, and 0 clones, retains,
releases and null releases.

Time, informal (WSL2, `perf stat -r 10`, auto profile, arrays and
blocks measured in one session):

| | GCC arrays | GCC blocks | Clang arrays | Clang blocks |
|---|---|---|---|---|
| instructions | 1.428 G | 1.300 G (−9.0%) | 1.386 G | 1.217 G (−12.3%) |
| user cycles | 307.0 M | 300.5 M (−2.1%) | 296.5 M | 277.6 M (−6.4%) |
| elapsed | 71.1 ms | 57.5 ms (−19.1%) | 66.7 ms | 51.9 ms (−22.2%) |

Most of the elapsed time saved is not user cycles. It is likely the
kernel's work on the 40 MiB no longer allocated and touched, though
this was not measured separately.

Byte identity against `312e950`: 618 builds of 309 programs, in two
profiles each. 616 are identical. The other two are `err_import_std`,
whose diagnostic now lists `std.memory`; neither produces C.

### Deviations from "O6 as accepted"

- **Analysis failure can't happen.** The check walks each function once,
  with no fixed point and no budget. A block can't reach code it can't
  see, because function types holding blocks are refused. Decision 8
  has nothing to refuse, so there is no fixture for it.
- **Parameters are immutable, as for arrays.** A function that changes
  a block it takes writes `mut out = b`, which is a move, and returns
  `out`. The caller writes `b = stamp(b, seed)` on a `mut` binding.
  Writing through a borrowed block is refused as writing any parameter
  is (`` `b` is immutable ``). Moving a borrowed block (`mut c = b`) is
  refused by the linear check.
- **The loop syntax is `for (i, x) in b.enumerate()`**, the language's
  syntax; the accepted text wrote `for i, x in`. Enumerating a block
  that isn't held in a binding is refused.
- **The `Block` declaration has a field**, `elements: [T]`, because a
  generic type must use its parameter.
- **Also refused, beyond the list:**
  - a block made and dropped within a statement
    (`memory.alloc(byte, 4).count()`);
  - a block chosen by `if`, `match` or `catch` (`d = if c then a else
    b`). Each branch frees or hands on its own block instead.
- **`symbols` shows no blocks.** It refuses programs with imports
  (`FC_SYMBOLS_MODULES_UNSUPPORTED`), and blocks need `import
  std.memory`. This is unchanged.
- **Docs commands.** Modules are named with `std.`, so the module's
  documentation is `fastc docs std.memory --json`. `fastc docs Block
  --json` lists `count` and `enumerate`.
- **The example** is `examples/ownership/blocks.fc`, beside the other
  ownership examples, not in `examples/memory/`.
- **Beyond the list:**
  - `scripts/check-status.py` now also requires every module in `std/`
    to be listed in capabilities. There was no such check, and `memory`
    was missing until it was added.
  - The golden `block_bounds` covers the bounds panic.

### Validation

- **Golden tests:**
  - `blocks`, run in debug (tracker, ASan, UBSan) and release builds;
  - `block_bounds`;
  - `err_block_linear`: one function per path, including leaks at the
    end, `return`, `fail`, `?`, leaving a loop and on one branch, use
    after free and after a move, a double free, a block used up in a
    loop, assigning over a block, a borrowed block freed, a block
    printed, a dropped temporary and a chosen block;
  - `err_block_types`: a block of `str`, a wrong argument count, a
    block in an array and an optional, a block captured, given to a
    generic function, copied, written through `borrow`, passed to C,
    and enumerated unbound;
  - `err_block_field`: a block in a record field.
- **`crates/cli/tests/blocks.rs`:**
  - RI0's exit numbers in both profiles;
  - the report and its facts;
  - the sabotage: with the check off, a debug build panics on a double
    free, reports a leak and reports a use after free.
- **The rest:**
  - `runtime/tests/test_main.c` `test_blocks`;
  - the editor test `blocks.test.js`, which checks the grammar has no
    rule for blocks;
  - the embedded example and `examples/check.sh`.

### Amendment 2026-12-19: function values taking or giving a block

Typed lambda parameters (ADR 0116) let a lambda's type come from what is
written in it rather than from an expected function type, which "Refused
at type resolution" checks. So `(b: Block[byte]) => 1` reached the linear
check, which refused the generated dispatch function's parameter `arg`
at "line 0", and a named function taking a block used as a value
(`g = size`) was refused the same way at 1:1. A lambda giving a block
(`(n: int) => memory.alloc(byte, n)`) was accepted, though the function
type it has, written out, is refused.

The rule is unchanged: a function type can't hold a block. It is now
applied to function values as well as written types, once, where the
value is written:

- a lambda's written `Block[T]` parameter: "a lambda can't take a block"
  at the type (`check/src/lambda.rs`, `lambda_param_type`);
- a typed lambda whose result is a block: "a lambda can't give a block"
  at the lambda;
- a named function taking or giving a block used as a value: "`size`
  takes a block, so it can't be a function value" at the name
  (`refuse_fn_value`).

Each says why: a block has one owner, which the compiler follows through
bindings and calls only, not through function values. Calling a local
whose value was refused no longer adds "is not a known function" (also
in the self-hosted checker, `compiler/check/bodies.fc`). Golden
`err_block_fn_value` (ending in `(no other errors)`) covers these with a
written function type and a capture.

### Amendment 2026-12-21: a block is handed over when the call is made
A block binding passed to a call is handed over when the call is made,
once every argument has run (`check/src/linear.rs`, `Call`). Until
then it is still owned where it was: an argument after it may read it
(`consume(b, b[0])`), and one that leaves the function or the loop
first, by `?` or a `catch` that returns, fails, breaks or continues,
must leave no block owned, as at any other way out. The call reads the
binding at its own argument, so an argument after it can't free it,
hand it on (the same block passed twice) or give it a new block. A
block passed by a named argument written before an earlier
parameter's is refused. A block made in the
call's arguments (`consume(memory.alloc(int, 4), …)`) is owned by
nothing until the call, so no argument after it may leave: bind it
first. (Amended 2026-12-23: a jump that stays inside the argument
doesn't leave it: one in a lambda's body, which leaves the lambda, and
a `break` or `continue` in a loop of the argument's own, which leaves
that loop. A `return`, `fail` or `?` in such a loop still leaves.)

### Amendment 2026-12-21: blocks made inside a lambda's body
The linear check follows each lambda body (`xs.map(…)`, `filter`,
`reduce` and the other array builtins, and function values) as a scope
of its own (`check/src/linear.rs`, `lambda`). A lambda can't name a
block from around it (refused at the name, above); its body can make
one in a block arm (`match x { _ => { b = memory.alloc(…); … } }`),
and that block must be used up in the body on every path, a `?` in a
failing lambda included. The blocks around the lambda are borrowed in
its body. An array builtin's lambda runs in its function's frame, so a
call in its body counts the function's own blocks as held there: a
resumable function cancelled while that call is suspended frees them
(ADR 0107, C1).

### Amendment 2026-12-23: C calls given numbers, `bool`s and strings
The O2b imprecision "any call to C invalidates" is narrowed. A C call
whose every argument is a number, a `bool` or a `str` doesn't
invalidate (`check/src/hir.rs`, `reaches_no_values`): C reaches the
program's values only through what it is given, the program's functions
are `static` in its C, and ADR 0042 lends a string for the call only.
Such a call still counts as keeping and changing what it is given.
std.log's calls check their level with such a call, so a function with
a `borrow` parameter may log, and a loop that logs or calls `abs(n)`
needs no snapshot. A call given a `[byte]`, a handle or a C type that
isn't a number still invalidates, and so does std.time's sleep shim:
other tasks run while it suspends. Measured as asked above: none of
the repository's examples and golden programs (263) generates different
C; `err_borrow.fc` and `tests/ownership/borrow.fc` keep their
invalidating C call by giving it a `[byte]`.

## O7: owned parameters, and moves of records and in loops

Accepted and implemented 2026-12-26.

### The case

"Not in O3" left the owned-parameter convention until a workload showed
it. This one does, and it is how code with value semantics is written:

```
fn add(b: Bag, x: int) -> Bag {
    mut t = b
    t.items.push(x)
    return t
}
…
b = add(b, i)
```

The caller held one count of `items` and `t` another, so each `push`
copied the array: n calls took time in n². At 80,000 calls that was 2.0 s
for a record and 2.2 s for an array, against 5 ms for a `mut` parameter
(one run each, one machine). Three rules of O3 each kept the copy: a
parameter never moves, a record never moves, and a local from outside
the loop never moves in it.

### Decision

1. **A function owns a parameter it changes a copy of.** The facts say so
   per parameter (`FnFacts::owned`) when its summary has it changed
   (through another binding, as a parameter itself can't change) and its
   whole value has a use that may move. The caller then hands over a
   count: its own by a move at the argument's last use, a temporary's, or
   a new one. The function releases what it still owns at each exit, as
   it does for a local. The C signature is unchanged. Every other
   parameter stays borrowed, one that is only read, kept or returned
   among them.
2. **When the count is taken.** After every argument has been evaluated,
   directly before the call. Evaluation and failure order are as before,
   and an argument that fails leaves the earlier ones with their owner.
3. **Who still borrows.** A function reached other than by a call the
   emitter writes with the callee known: a function value's dispatch and
   its entries (one C pointer type, ADR 0008), whatever a `std.par`
   worker runs (it writes no count, ADR 0117), and a function compiled to
   a frame (ADR 0107). They retain as before.
4. **Records, sums, optionals and tuples move** when all they hold,
   recursively, is strings, scalars and such values. The moved-from state
   is all zero bytes (`FC_VALUE_MOVED`): a release of NULL does nothing
   and a zero tag is a variant or a `none` whose fields are zero too.
   Nothing that may hold a function, a handle or a `Secret` moves, so
   destructors run where they ran and a secret is wiped where it was.
5. **A use in a loop moves a local from outside it** when it is the last
   on every path. Liveness already follows the loop's back edge, so this
   is a use the local is assigned after, or one that leaves the loop.
   O3 asked for a definition in the same loop body so that no loop over
   the binding could be active; the rule that a binding some loop
   iterates never moves covers that by itself. A lambda's body counts as
   a loop with no assignment to a local outside it, so nothing it
   captures moves.

`FASTC_OWNERSHIP_MOVE=0` turns all of it off, and the canonical profile
has none of it.

### Not in O7

- **A field moved out of a record that lives on**: `mut xs = s.xs`, then
  `s = S(...s, xs: xs)`. It needs liveness per field: O8.
- Moving two occurrences in one statement: `f(b, b)` moves neither.
- A parameter that is only kept or returned (see "Not decided here").

### Checks

- `tests/golden/owned_params.fc`: moves in and out of loops, lambdas,
  early returns, `continue` and nested calls, in debug and release
  builds and with every function compiled to a frame.
- `tests/ownership/owned.fc` (facts) and
  `a_changed_parameter_is_the_functions_own` (the generated C). The
  facts of the older fixtures that changed were checked by hand.
- 410 random programs (records, sums, optionals, tuples, arrays and maps
  handed through functions, some failing, in and out of loops) print the
  same with moves on and off in debug builds, a quarter also with Clang:
  no sanitizer report, no leak.
- `tests/growth/param_owned.fc`, which the gate runs at n and 4n.
- An argument bound before a computed function, or by name out of order,
  moves too: its binding owns the value when that takes no count of its
  own (`tests/growth/argument_owned.fc`). 180 random programs calling with
  named, reordered and computed arguments print the same with moves on and
  off.
- Linear: 20,000 and 80,000 calls take 7 and 14 ms for an array
  parameter, 10 and 12 ms for a record (one run each, same machine).

## O8: a field moved out of a value that lives on

Accepted and implemented 2026-12-26.

```
mut xs = s.xs
xs.push(i)
s = S(...s, xs: xs)
```

O7 leaves this one copying: `s` is used again, by the spread, so it
doesn't move, and `xs` shares its array with `s.xs`. But nothing reads
`s.xs` again before `s` has a new value. 80,000 passes took 2.6 s.

### Decision

1. **Liveness per field.** Each field a local's plain read could move
   (`s.xs` or `p.0`, not a deeper path) is followed as if it were a local
   of its own, in a second pass over the same function
   (`moves::field_facts`). A use of the whole local uses each of its
   fields. `S(...s, xs: xs)` uses only the fields it doesn't give. A new
   value for `s`, or for the field (`s.xs = v`), is a definition; a
   change inside a field (`s.xs.push(1)`, `s.n += 1`) uses that field
   alone. The pass runs only for a function with such a read, and going
   over the budget gives no field moves.
2. **What may move** is what O7 lets move: both the local's type and the
   field's hold only plain values, the local has only plain definitions,
   no loop iterates it and no pattern binds into it, and the field has no
   other use in the statement. A read of only a part of the field
   (`s.xs.count()`) isn't a move.
3. **The field's place holds zeros after it**, as a moved local does, so
   a later release of `s`, or a store to the field, frees nothing twice.
4. **An owned parameter** may be one only a field of which moves: `add`
   written with `b.items` and a spread owns `b` as O7's `add` does.
5. **Debug builds** keep a flag per moved field. A read of the field, or
   of the whole local, stops the program if it is set.

Not in O8: a field of a field (`o.inner.xs`), an element of an array, and
the payload of a `match` or `if let`.

### Checks

- `tests/golden/field_moves.fc`, `tests/ownership/fields.fc` and
  `tests/growth/field_moved.fc`.
- The random programs of O7, with field reads, spreads, stores back into
  a field, failing calls and tuples added.
- The case above: 80,000 passes take 4 ms.

## Not decided here

- An owned parameter for a function that only keeps or returns it, and
  changes no copy of it: one retain a call, no copy. O7 decides the case
  that copies.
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
