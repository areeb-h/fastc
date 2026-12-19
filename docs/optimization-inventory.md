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
| FASTC_BOUNDS_AFFINE | on | ADR 0118: in a range loop with no calls of the program's functions, a read or first-step store `xs[e]` of an array declared before the loop that the loop doesn't resize or reassign, where `e` is `c * i + k + Σ t` (`i` the loop variable, `k` a literal, `c` a literal or invariant expression, each `t` an invariant expression: literals and ints declared before the loop that the loop doesn't assign, under `+ - *`; immutable ints bound in the body standing for their values), loses its bounds check in the copy without checks; the guard computes `e` at the first and last iteration with checked arithmetic and requires both in `0..xs.count()`. When every `+ - *` written in `e` is affine, the guard also computes each at both ends with checked arithmetic and the copy computes them without overflow checks (unsigned wrapping in release builds). Debug builds check every index left unchecked (plain ones of ADR 0012 included) and every index operation left unchecked, and report a violation as a compiler bug. `all` trusts affine indices without the guard and exists only for the sabotage test |
| FASTC_OVERFLOW_BLOCKS | on | ADR 0118: in the copy without checks, a body of only `s += xs[i]` (`s` a mutable int declared before the loop, `i` the loop variable, every read proven in bounds) adds in blocks of up to 1024 additions per sum with wrapping arithmetic, keeping the result only when every element is in [-2^52, 2^52) and each sum at least `n * 2^52` from the ends of the int range; otherwise the block runs again with every check, so the panic, its operands and line are unchanged. Debug builds also add with checks and report a kept block that overflowed as a compiler bug. `all` keeps every block unchecked and exists only for the sabotage test |
| FASTC_NOALIAS | on | ADR 0118: in a range loop's copy without checks that writes arrays only as `xs[e] = v` / `xs[e] op= v` (int, fixed-width, float or bool elements, made unique before the loop) and names only arrays declared before the loop, scalars and strings, with no call, lambda or pipeline, the guard also requires each written array's elements to overlap no other array's the loop names, and the copy reads and writes their elements through `restrict` pointers loaded before the loop; when every index of a written array is affine with a nonzero literal step and the loop changes no `mut` parameter, writes no record field, nested array or `mut` record, resizes nothing and holds no inner loop, GCC also gets `#pragma GCC ivdep`; a written array accessed at several indices also needs their ranges apart, tested before the loop, which is emitted with and without the pragma. Not in resumable functions, nor in a loop inside a copy that already has pointers (it uses those). Debug builds check the disjointness at the top of the copy and report a violation as a compiler bug. `all` drops the overlap test and the copy-on-write before every loop, so aliases overlap and can see a loop's writes, exists only for the sabotage test and is refused under the canonical profile |
| FASTC_LINEAR_CHECK | on | ADR 0067 O6, research builds only: `off` skips the check that every owned block is used up exactly once, so the sabotage test can show debug builds catch a double free (the live-block set), a leak (the tracker) and a use after free (AddressSanitizer). Not an optimization; it never changes generated code for a program the check accepts |
| FASTC_REGION_CHECK | on | ADR 0067 O5, research builds only: `off` skips the check refusing values that escape a `region`, so the sabotage test can show debug builds catch an escape (AddressSanitizer on the freed region). Not an optimization; it never changes generated code for a program the check accepts |
| FASTC_STRING_MATCH | on | Lifetime and classifier audit |
| FASTC_FORCE_RESUMABLE | off | ADR 0107 C1, research builds only: `1` lowers every function to a stackless frame, `yield` also suspends once at every call, so every resume point is taken. The differential oracle of the suspending lowering (`crates/cli/tests/resumable.rs`); not an optimization, never on in a build. Debug builds of a program that can suspend also read `FASTC_CANCEL_AT` and `FASTC_CANCEL_SITE` (runtime/include/fastc/task.h), which cancel its root task for the cancellation tests |
| FASTC_PAR_CUTOFF | on | ADR 0117 P0, read at run time by programs importing std.par (not by the compiler): inputs under 8192 elements run on the calling thread. `0` turns the cutoff off so tests split even small inputs; `1` is the default; anything else exits 2 before `main`. Results don't depend on it, by construction |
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
