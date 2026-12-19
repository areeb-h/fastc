# Optimization inventory

Current CLI defaults inspected at 99d372e; empty overrides rejected at f90dca3. Defaults are not proof of release readiness.

| Switch | Auto | Disposition |
|---|---|---|
| FASTC_SYMBOLIC | on | Combined oracle validation |
| FASTC_PREDICATE | on | Reassess profitability; historical null result |
| FASTC_SIMD | on | Validate baseline and fallback |
| FASTC_SIMD_WIDE | on | Validate AVX2 dispatch and fallback |
| FASTC_SIMD_MAX | on | Research candidate; full gate and portability validation pending |
| FASTC_SIMD_MASK | on | Research candidate; remeasure combined profitability |
| FASTC_SIMD_UNROLL | on | Research candidate; require combined profitability |
| FASTC_SIMD_NARROW | off | Historical regression; do not promote |
| FASTC_SIMD_DIRECT_TUNE | on | Research candidate; timing distributions overlap; remeasure |
| FASTC_PIPELINE_LAYOUT | on | Combined oracle and layout audit |
| FASTC_OWNERSHIP_BORROW | on | ADR 0067 O2: loops read their array without a snapshot where the ownership facts prove it safe; debug builds verify. `all` drops unproven snapshots too and exists only for the sabotage tests |
| FASTC_OWNERSHIP_MOVE | on | ADR 0067 O3: an owned string, array or map is handed over at its last use instead of retained, and a map takes an owned key, where the ownership facts prove it; debug builds check every read of a moved binding. Replaces `FASTC_OWNERSHIP_TRANSFER` (retired). `all` moves unproven too and exists only for the sabotage tests |
| FASTC_PIPELINE_FUSION | on | ADR 0067 RI1: a chain of `filter` and `map` ending in `sum`, `count`, `reduce`, `any`, `all` or `find`, over any element type, runs as one loop with no temporary arrays where the facts prove every stage pure and only the end can fail (a float ordering comparison, which panics on NaN, is allowed in one stage only when the end visits every element in order); results, effects and first failures unchanged, checked against an independent oracle. Integer chains ADR 0018 fuses are left to it. `all` also fuses chains kept only because a stage can fail, and exists only for the sabotage test |
| FASTC_OWNERSHIP_REUSE | on | ADR 0067 O4: `xs = xs.map(f)`, `xs = xs.filter(p)`, and a `map` or `filter` at `xs`'s proven last use, over ints, floats or bools, write into `xs`'s storage where the facts prove its value dead and nothing in the statement reads it; at run time only when unshared and not a view (copy-on-write's test), otherwise a new array as before. Debug builds check no loop reads it without a snapshot. `all` also reuses when the source occurs again in the statement, only for the sabotage test |
| FASTC_LINEAR_CHECK | on | ADR 0067 O6, research builds only: `off` skips the check that every owned block is used up exactly once, so the sabotage test can show debug builds catch a double free (the live-block set), a leak (the tracker) and a use after free (AddressSanitizer). Not an optimization; it never changes generated code for a program the check accepts |
| FASTC_REGION_CHECK | on | ADR 0067 O5, research builds only: `off` skips the check refusing values that escape a `region`, so the sabotage test can show debug builds catch an escape (AddressSanitizer on the freed region). Not an optimization; it never changes generated code for a program the check accepts |
| FASTC_STRING_MATCH | on | Lifetime and classifier audit |
| FASTC_FORCE_RESUMABLE | off | ADR 0107 C1, research builds only: `1` lowers every function to a stackless frame, `yield` also suspends once at every call, so every resume point is taken. The differential oracle of the suspending lowering (`crates/cli/tests/resumable.rs`); not an optimization, never on in a build. Debug builds of a program that can suspend also read `FASTC_CANCEL_AT` and `FASTC_CANCEL_SITE` (runtime/include/fastc/task.h), which cancel its root task for the cancellation tests |
| FASTC_LTO | auto | ADR 0104, research builds only: `on` or `off` overrides whether a release build links with LTO; anything else exits 2 |
| FASTC_PARTITION_GROUP | auto | ADR 0104, research builds only: `1`..`64` functions per partition of a module graph's release build; anything else exits 2 |
| FASTC_RESEARCH_FRAME_BOUNDS | off | Research builds only: `1` makes `fastc emit` of a module graph print the automatic frame bounds (docs/parallel-selfhost-execution.md); never affects build or cache identity |

Canonical profile disables optional transformations and rejects explicit enables. Audit parent-disabled configurations against existing fallback contract before changing dependency behavior. Historical oracle configurations deliberately exercise disabled parents.

## Validation checkpoints

- 91f4d30: user quick gate 10/10, 83 seconds; runtime 560, sanitized 558; GCC and Clang workspace tests passed; exhaustive success oracle excluded.
- 6ee7b82: user dev gate 67 library tests and Clippy, 0.213 seconds warm.
- 4482712 and 99d372e: user dev gate 82 unit tests and Clippy passed. Runtime cache version/PATH identity change has not yet received integration validation.
- Full current-revision gate, combined default/canonical differential evidence, and release performance measurements remain outstanding.

## Public interface policy

`FASTC_OPT_PROFILE` and the switches above are internal research controls, not supported application tuning knobs. Ordinary builds select proven transformations automatically. Retain reference execution for differential testing. Do not graduate experimental passes without correctness and profitability evidence. Hiding controls from help is transitional; production isolation remains outstanding.

- cade9e4: combined predicated pipeline reference test passed on user host in 17.77 seconds. This establishes output parity for tested configurations, not actual ISA engagement or portability. AVX-512 is now a research default candidate; retain canonical and explicit research overrides until release certification.

- b9a22b3: GCC automatic/canonical and explicit combined pipeline oracle passed in 17.47 seconds; Clang explicit matrix passed at 9254adb in 14.09 seconds.
- 9aad7d2: mask elimination enabled as research candidate, based on prior proof-driven implementation and historical matched 1.33% speedup. Current combined profitability and full gate remain pending.

- b656a41: Clang automatic/canonical and combined pipeline oracle passed in 14.52 seconds with mask elimination default.
- Direct tuning is now a research candidate only; historical matched medians favor it but overlap. Require layout-specific oracle and fresh matched measurements before release.

- fbdcefa: GCC golden suite passed 31/31 in 20.89 seconds, excluding exhaustive success oracle. Independent accumulators now enabled as a candidate based on historical matched 2.20% improvement; combined performance remains unmeasured. Mixed-precision conversion remains disabled due to historical regression.
