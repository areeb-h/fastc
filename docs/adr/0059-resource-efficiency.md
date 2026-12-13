# ADR 0059 — Resource efficiency as a compiler objective

- **Status:** Accepted 2026-12-12. RI0 implemented 2026-12-13. RI1
  implemented 2026-12-14 as ADR 0067's slice RI1 (experimental), over any
  element type.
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

Implemented 2026-12-14 as ADR 0067's slice RI1, on its facts, behind
`FASTC_PIPELINE_FUSION` (see ADR 0067, "RI1 as implemented"):
`record_pipeline` makes 2 allocations instead of 82. Lambdas may also
compare strings and do float arithmetic, any element type fuses, and
a chain whose stage can fail is kept, so the failure order is the
language's.

### 4. RI2: `fastc explain resources`

An experimental command reports, for each function, every remaining
allocation and every pipeline that wasn't fused, **with the reason**:
`txs.map(…) at line 20 allocates: the lambda calls `log`, which can
fail`. It reports only what the compiler decided. It doesn't predict
timings.

Its first form landed on 2026-12-13 as ADR 0067's slice O1
(experimental): `fastc explain resources app.fc [--json | --facts]`
lists every retain, release, copy-if-shared check and new managed value
in the generated C, with the reason. Since RI1 (2026-12-14) it also
lists each fused pipeline, and each kept one's arrays with the reason.

### 5. Later milestones, each its own ADR

The proposal's remaining milestones are kept as a direction, in this
order, and each needs measured evidence from RI0 before its ADR is
accepted:

1. allocation planning beyond plain records (escape analysis for
   arrays and strings that don't leave a function; small inline
   strings);
2. reference-counting elision in loops, extending ADRs 0035–0037 (items
   1 and 2 are taken up by ADR 0067, the ownership foundation, accepted);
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

## RI0 as implemented

Implemented 2026-12-13. The first record is
[the 2026-12-13 baseline](../performance/2026-12-13-resources-baseline.md).

- **`bench/resources.py`**, not `bench/resources.sh`: it measures each
  run's resource use itself, which a shell script can't do without
  `/usr/bin/time`. For every workload (the `bench/*.fc` kernels, the
  collection growth programs in `tests/growth/` and `bench/resources/`)
  it builds the canonical (plain) and auto (optimized) profiles twice:
  - **uninstrumented**, for wall time, user and system CPU, peak RSS,
    minor and major page faults and context switches, over `--runs`
    runs alternating the profiles, with the median and spread;
  - **with `-DFC_RESOURCE_METRICS`**, run twice, for the counts. The two
    runs must agree, and both profiles must print the same output, or
    the script fails.
  It also records the executable's size; instructions, cycles and cache
  misses where `perf stat` is allowed; the time to start and exit an
  empty program; and, with `oha`, std.http's requests per CPU-second at
  a fixed 5,000 requests per second, with the access log on and off. It
  writes `runs.jsonl` and `summary.json` under `target/resources/`.
- **Counters** added beyond this ADR's allocation counts, as the
  review asked: reference-count operations and copies. One build
  switch, `FC_RESOURCE_METRICS`, wraps `fc_heap` to count allocations,
  resizes, frees, bytes allocated and peak live bytes, and turns on the
  runtime's retain, release and clone counters (`FC_OWNERSHIP_METRICS`,
  which had existed only for one runtime unit test). The program writes
  them as one `fastc_resources {…}` line on stderr at a normal exit. A
  panic or a signal exits without it. Since ADR 0067's O3
  (2026-12-13), `releases` counts references released and
  `null_releases` counts releases of NULL (such as a moved local's at
  the end of its scope), which release nothing. Their sum is what
  `releases` counted before. The canonical profile's `null_releases`
  is 0 for every RI0 workload, so its `releases` compare directly with
  earlier baselines. A normal build has no counters
  and no cost.
- **Peak RSS is measured by a small C helper** that forks the program,
  as `/usr/bin/time` does. Linux carries a process's peak RSS across
  `exec`, and Python starts children with vfork, so measuring from
  Python reported Python's own 15 MB for every program.
- **The gate** runs `bench/resources.py --counts-only` (stage
  `resources`, about 20 s). It checks that the counts are deterministic
  and that the profiles agree. It doesn't compare against stored
  numbers: a later ADR's exit check states its own expected counts.
  The gate's runtime stage now also runs the runtime's metrics tests
  (`make -C runtime metrics`). They had never run in the gate, and one
  expectation was wrong: copy-on-write gives up the old array with a
  counted release, so the test expects 3 releases, not 2.
- **Tests:** `crates/cli/tests/resources.rs` checks that a program with
  nothing on the heap reports zeros (and a normal build reports
  nothing), that copy-on-write of a shared array and a shared map
  counts one clone each with every allocation freed, and that the RI1
  example adds the same non-zero number of allocations on every pass.
  It was checked to fail with the clone counter disabled.
- **Not counted:** memory that C libraries allocate themselves (SQLite);
  short string slices, copied by design (ADR 0050); debug builds, whose
  tracker adds its own headers. The counters are single-threaded, which
  fits fastc's one thread per worker process.
- **Not available here:** energy (no RAPL zones under WSL2). The
  summary says so rather than estimating.
- **Unaffected surfaces:** no language, CLI or std change, so the
  capabilities file, `stability.md`, the agent guide and the editor are
  unchanged. `FC_RESOURCE_METRICS` is a C define for benchmarking, not
  an application setting.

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
