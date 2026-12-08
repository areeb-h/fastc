# ADR 0015: Guarded symbolic integer pair reductions

Status: Proposed; experimental opt-in implementation, initial integration gate and benchmark passed.
Date: 2026-12-09. Builds on ADR 0012 and 0014.

## Decision under evaluation

For a pure read-only reduction of every unordered pair of an integer
array over the same contiguous interval, replace the quadratic traversal
with a bounded-domain histogram only after proving eligibility. No new
syntax. Retain the original checked path.

For sorted domain values v, let h(v) count occurrences, C(v) count
elements strictly smaller than v, and P(v) sum those smaller elements.
The contribution is h(v)*(v*C(v)-P(v)); equal pairs contribute zero.
Alternatively, with shifted values in [0,k-1], sum across consecutive
integer gaps: C(t)*(n-C(t)) for t=0..k-2, where C includes t. Each pair
crosses exactly |x-y| gaps. This avoids signed weighted prefix sums.

## Safety

Require exact loop coverage, immutable bounds, unchanged array, no
effects beyond a single nonnegative accumulator update, no early exit,
no aliasing with the accumulator, and valid indexes. Match only typed
operations, not source text. Prove the maximum difference fits i64
and the conservative total increment n*(n-1)/2*(k-1) fits the remaining
signed accumulator room, using widened checked arithmetic. If a proof
fails, keep original evaluation order and panic behavior. Empty and
singleton intervals return zero increment without reading elements.
The prototype checks actual domain membership; production must prove
it or use a nonobservable guarded scan and fallback. No float rewrite.

Bound histogram storage to 4096 bins (32 KiB with u64 counts).
Use a cost guard: only attempt when n*(n-1)/2 exceeds n+k.
This heuristic is not a measured crossover. Allocation failure must
fallback rather than add a new observable panic. Production integration
must address allocation policy and stack budget before promotion.

## Complexity and alternatives

O(n+k) time, O(k) scratch; sorting gives O(n log n) for wider domains
but requires separate proof and allocation policy. Existing bounded
quadratic accumulation remains the baseline. Do not compare a symbolic
fastc kernel against only quadratic C/Rust/Go as a language speed claim.
Measure identical algorithms, same flags and physical layouts separately.

## Validation

Independent Rust reference experiment under experiments/symbolic/.
Test exhaustive small signed domains, repeated/extreme values, empty
ranges, invalid domains, overflow room, and randomized arrays.
Integration requires typed matcher rejection tests, emitted-code
assertions, optimization-off equivalence, GCC/Clang sanitizer gate and
separate benchmark. The default compiler retains quadratic execution. Experimental execution is enabled by FASTC_SYMBOLIC=1; see implementation checkpoint below.

## Implementation checkpoint (2026-12-09)

Matcher and independent model passed their gates. The experimental backend emits a conditional C path, compiled only with FC_SYMBOLIC (selected by FASTC_SYMBOLIC=1). The cache includes the C flags; unknown flag values fail. Runtime helper checks n, length, known descriptor, domain membership, profitability and accumulator room, then uses fixed 4096-bin scratch. It limits n to UINT32_MAX and the increment to INT64_MAX, a stricter sufficient bound than the proposed widened proof. Unsigned pair count, gap products and sum fit under those guards. No heap allocation or additional allocation-failure panic; fixed 32 KiB stack scratch is an experimental tradeoff, not yet evaluated on small-stack targets. Failed guards leave the accumulator unchanged. n<=1 is a successful no-op since original inner loops read nothing. Default-off preserves the quadratic baseline. 

Integration tests compare on/off under debug and release, assert emitted guard presence, and use an independent Rust reference. Run `bash scripts/gate.sh` then `bash bench/symbolic.sh` for alternating same-source comparisons. This script does not overwrite cached quadratic baselines; timing includes process launch. Matched C/Rust/Go histogram competitors and direct runtime fallback tests remain pending. Measured symbolic speedup: see validation checkpoint below.

## Measured validation checkpoint

At ec55fa5838d81f7f8d90ec409f999f6594c022b6 the user reported a full passing gate (seven Clang golden tests) and 100 alternating runs per mode. Linux 6.18.58.1-microsoft-standard-WSL2 x86_64; cc Ubuntu GCC 13.3.0-6ubuntu2~24.04.1. Output in both modes: 37499962500. Off min/median/max 9224/9381.5/11112 us; on 603/649/996 us. Median ratio 14.46x, reduction 93.08%. Includes process startup. This demonstrates algorithm substitution, not a language-vs-language same-algorithm speedup. CPU model and resource measurements remain missing. Direct runtime fallback tests added in 0c27577; not yet gate-validated. Keep opt-in until stack budget and fallback validation are complete.
