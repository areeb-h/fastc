# ADR 0059 — Resource efficiency as a compiler objective

- **Status:** Proposed 2026-12-12.
- **Date:** 2026-12-12
- **Builds on:** ADRs 0014–0032 (semantic optimization, fusion, vector
  pipelines, narrow layouts), ADR 0038 (reachable emission), ADR 0048
  (HTTP workers), ADR 0058 (generics).

## Context

A review proposed making resource efficiency a goal of the compiler,
alongside correctness and speed: doing less work, not only doing it
faster. It suggested a "Resource Intelligence" programme of thirteen
milestones, RI0 to RI12. This ADR adopts the goal, checks the proposal
against what fastc does today, and commits to the first steps only.

What the repository shows on 2026-12-12:

| Proposal | Today |
| --- | --- |
| No heap work for `distance(a: Point, b: Point)` | **Already true.** Records of scalars are C structs passed by value: no allocation, no reference counting (checked with `fastc explain-c`). |
| Fuse `filter`, `map`, `sum` into one loop | **Partly.** ADR 0018 fuses one shape over `int` arrays. Over records, `txs.filter(t => t.approved).map(t => t.amount).sum()` still builds two temporary arrays. |
| Narrow storage (`int` stored as 8 or 16 bits) | **Research.** ADRs 0028–0031 narrow local pipeline sources when proven, behind options, some off by default. |
| `(0..N).map(…)` | **Not valid fastc.** A range works only in a `for` loop. |
| Pay-for-what-you-use runtime | **Mostly true.** A small program is about 26 KB. There is no garbage collector, scheduler or JIT. Unreachable code isn't emitted (ADR 0038). |
| Measure CPU time, peak memory, allocations | **Not done.** `bench/run.sh` measures wall time. Only one script records peak RSS, optionally. |

So the largest gaps are measurement and fusion beyond the integer shape.
The heap-avoidance the proposal leads with is already done for plain
records.

## Decision

### 1. The objective

Among programs with the same observable behaviour, the compiler prefers
the one doing less work: fewer allocations, fewer copies, fewer
instructions, less memory, fewer threads. Optimizations stay
proof-driven: one that can't be proven keeps the plain form, and none
changes output, failure behaviour or the order of effects. Parallelism
is considered last, and only when it lowers total CPU time per result,
not just wall time.

### 2. RI0: measure resources, not just time

Before any new optimization, `bench/resources.sh` records for each
benchmark, in both the plain and optimized modes:

- wall time, user and system CPU time, peak RSS (`getrusage`);
- allocations and bytes allocated, from counters in the runtime's
  allocator, compiled in only for this script;
- executable size and the time to start and exit an empty program.

It writes one JSON line per run, and a summary that ADRs cite. Energy
and cache misses are recorded only where the machine exposes them (RAPL,
`perf`). WSL2 usually doesn't, and the summary says so rather than
estimating. HTTP benchmarks add requests per CPU-second at a fixed load.

### 3. RI1: fusion over records

Extend ADR 0018's fusion to chains of `filter`, `map` and a reduction
(`sum`, `count`, `reduce`, `any`, `all`, `find`) over arrays of records,
when each lambda only reads fields. The result is one loop with no
temporary arrays. The failure order is unchanged: an overflow in `sum`
is reported at the same element. Exit check: the example in Context
allocates no temporary array, verified by RI0's allocation counter and
by an independent oracle, as ADR 0032 does for integers.

### 4. RI2: `fastc explain resources`

An experimental command reports, for each function, every remaining
allocation and every pipeline that wasn't fused, **with the reason**:
`txs.map(…) at line 20 allocates: the lambda calls `log`, which can
fail`. It reports only what the compiler decided. It doesn't predict
timings.

### 5. Later milestones, each its own ADR

The proposal's remaining milestones are kept as a direction, in this
order, and each needs measured evidence from RI0 before its ADR is
accepted:

1. allocation planning beyond plain records (escape analysis for
   arrays and strings that don't leave a function; small inline
   strings);
2. reference-counting elision in loops, extending ADRs 0035–0037;
3. narrow storage as the default where proven (graduating ADRs
   0028–0031), and generic code once ADR 0058 lands;
4. layouts for the cache (structure-of-arrays for record arrays read by
   one field), when a benchmark shows the need;
5. adaptive parallelism with one shared worker pool, measured by total
   CPU time as well as wall time;
6. resource policies in `fastc.toml`. They may change strategy, never
   results. Hard limits need defined failure behaviour, and that ADR
   must define it;
7. profile-guided decisions, energy-aware execution, and comparisons
   with C, Rust and Go on the same benchmarks.

## Consequences

- Optimization ADRs cite RI0's numbers: peak memory and allocations as
  well as time. A change that speeds up one benchmark but raises total
  CPU time or memory says so.
- The first visible result is record pipelines that stop allocating,
  and a command that explains the allocations that remain.
- Nothing here is claimed as implemented until it is measured. The
  proposal's comparison tables (fastc against C, Rust and Go) are
  targets, not results.

## Rejected alternatives

- **Starting with escape analysis** (the proposal's RI1). Plain records
  already avoid the heap; fusion over records is the gap the generated
  C shows, so it comes first.
- **Policies and limits in `fastc.toml` now.** Without RI0 there's no
  way to tell whether a policy did anything.
- **Automatic parallelism before measurement.** More cores can lower
  wall time while raising total CPU time; without CPU time in the
  benchmarks that trade is invisible.
