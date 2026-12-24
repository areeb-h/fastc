# ADR 0095: Measured meta-optimization — the compiler profiles its own phases

- **Status:** Accepted 2026-12-15; phase profile implemented; the rest of
  the plan is proposed
- **Date:** 2026-12-15
- **Builds on:** ADR 0071 (self-hosting), ADR 0059 (resource efficiency),
  the M10.13–M10.18 native build measurements (roadmap.md), and the
  research brief "Self-hosting and meta-optimization" (2026-12-15),
  recorded with the evidence in
  [research/meta-optimization.md](../research/meta-optimization.md)

## Context

The brief asks how to make the optimizer itself measurable, cheaper and
verifiable, before and during self-hosting, without an AI dependency in
the compiler and with deterministic builds. It proposes eight techniques
in order: per-pass profiling, removing redundant analysis, worklists,
PGO of the compiler, memory specialization, offline autotuning, verified
rewrite discovery and selective equality saturation. It asks that the
source be audited first and that only measured bottlenecks be worked on.

Before this ADR the compiler could time a build only in coarse spans
(`FASTC_TIMING_FILE`: `frontend`, `emit`, native phases), and the
default multi-module path recorded none of its checking or emission.
Nothing inside checking or emission was timed.

## Decision

### 1. A phase profile, off by default

`fastc_check::profile` records named phases on the current thread:
`profile::phase("check.bodies")` returns a guard that, when profiling is
on, records the phase's microseconds as it ends. The driver turns it on
when `FASTC_TIMING_FILE` is set and writes the records to that file,
in the file's existing `pid<TAB>phase<TAB>microseconds` form, ahead of
each coarse record. Off, a guard reads one thread-local flag.

Phases recorded, in order: `module_load` (module programs);
`check.collect`; `check.bodies`, once per round of the error-set
fixpoint, so the number of records is the number of rounds;
`check.generic`; `check.specialize`; `check.defunc`; `check.refusals`;
`frontend`; `emit.string_match`; `ownership.analyze`, once per run of
the ownership analysis wherever it runs; `emit.proofs`;
`emit.functions`; `emit`. `explain-c` records them as `build` does.

Profiling never changes the output: `crates/cli/tests/phase_profile.rs`
compares the generated C with and without it, checks every line's
form and the phase order, and that nothing is written without the
variable.

### 2. Work where the measurements point

Measured on 300 programs (every repository `.fc` that checks and emits)
and on the largest, the self-hosted parser driver (25,006 lines,
1.9 MB of C):

| Where the time goes (parser driver, cold build) | ms |
|---|---|
| C compile and link (`gcc -O3`, one translation unit) | 7,819 |
| Runtime objects (cached after the first build) | 865 |
| Fastc: load, check, emit | 98 |

- Fastc's own phases are 1.2% of a cold build of its largest program;
  over the 300 programs checking and emitting take 1.6 s in all.
- The error-set fixpoint (`check.bodies`) converges in one round in 296
  programs and two in 4: a dependency worklist would save at most one
  round in 1% of programs. **Rejected for now.**
- The ownership analysis runs once in 287 programs, two or three times
  in 13 (those with `borrow` parameters or `region`): sharing its facts
  from check to emit would save 9 ms over the whole corpus. **Deferred**
  until a measurement shows it.
- GCC spends 84% of its time in per-function code generation
  ("callgraph functions expansion", `-ftime-report`), which scales with
  the amount of C and parallelizes across functions.
- The generated parser at `-O2` compiles in 7.2 s instead of 8.1 s and
  runs 3% slower on the same input (168 against 163 ms, identical
  output); at `-O1`, 4.8 s and 18% slower. **No flag change** before the
  kernel and application benchmarks are measured the same way.

So the order of the brief changes: first native build cost (the size of
the C, parallel and incremental native compilation, already measured
experimentally in M10.13–M10.18), then the compiler's own phases when
self-hosting makes them the compiler's hot path. Rewrite discovery and
equality saturation wait for a measured need; the generated program's
speed is GCC's to win today.

### 3. Rules that hold

- No AI or search runs during an ordinary build. Tuning and rule
  discovery, if adopted, run offline and land as versioned, reviewed
  policy or code.
- A proposed optimization of the compiler states the phase it shortens,
  the measurement before and after on this corpus, and its correctness
  evidence. Randomized tests are evidence, not proof.
- The Rust compiler stays the differential oracle for every Fastc port.

## Consequences

- `FASTC_TIMING_FILE` gains lines; readers that key on phase names (the
  bench scripts) are unaffected, since every line keeps its three
  fields.
- The default module path now records `module_load`, `frontend` and
  `emit`, which it did not before.
- Generated C names embed the module's absolute path (`fcmod_<hex>_`),
  so the same program in two checkouts compiles to different C. That
  defeats sharing native caches across checkouts and a stage 2 / stage 3
  bootstrap comparison in different directories. It is recorded as the
  first bootstrap prerequisite in the research document, not changed
  here; [ADR 0105](0105-position-independent-code.md) proposes the
  change, with line numbers, which defeat reuse the same way. (Since
  2026-12-24 the names carry the module's path from the project folder,
  ADR 0105 stage S2; `#line` still names the absolute file.)

## Not decided here

- Changing `-O3`, splitting translation units by default, PGO or LTO of
  generated programs or of the compiler: each needs its own measured
  decision.
- A declarative rewrite rule format and its verification.
