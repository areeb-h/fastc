# ADR 0019: Periodic producer–consumer evaluation

Status: Experimental, opt-in (FASTC_SYMBOLIC).

A first implementation may fold a top-level region of three consecutive
statements: an empty mutable integer array, a zero-based exclusive range
with a single push of induction variable modulo a positive literal, and
a direct print of an eligible integer pipeline reduction. The range end
must be an integer literal or an earlier immutable local bound to an
integer literal. No array references outside the region. The existing
typed pipeline planner establishes purity and totality of map/filter
stages; reject any other consumer.

Interpret one period (at most 65536 elements) using checked integer
operations and exact predicate semantics, independently of C lowering.
Use widened i128 prefix sums and extrema, including the empty prefix.
For N=max(end,0), split into complete periods and a remainder. Verify
every original checked reduction prefix fits signed i64: the extrema of
complete-period prefixes occur in the first or last complete period
because each period starts at an arithmetic progression of sums.
Also verify the tail prefixes. If any arithmetic or prefix proof fails,
retain original execution, preserving its diagnostic and source line.
No speculative execution or overflow cancellation. Bound compile-time
work by limiting the number of stages and period size.

Emit a guarded constant-result branch and an ordinary materialized
fallback. Keep the array's nullable ownership slot in the original
function scope; fallback allocates and runs the original producer and
consumer; successful folding prints the computed scalar via the normal
print lowering. Preserve the original consumer statement's source line.
Allocation failure equivalence remains unresolved (ADR 0018).
No claim that arbitrary data or runtime-variable lengths can be folded.
Future work: dynamic length period summaries, general virtual producers,
non-print consumers and a reusable semantic interpreter.

### Periodic pipeline folding implementation checkpoint

ADR 0019 (635ac9f) records a three-statement, top-level, exclusively consumed array region. 318855e implements a separate checked integer/predicate interpreter and widened i128 prefix summary; the extrema of complete-period prefixes occur at first/last period offsets, and the incomplete tail is checked separately. Counts are nonnegative i64, period <=65536, and stages <=16. Only literal range ends or earlier immutable literal bindings are recognized; only a direct single-argument print of an eligible reduction is accepted. Existing pipeline proof is required, and any evaluation failure or out-of-range prefix rejects folding rather than suppressing the original failure. INT64_MIN final result is conservatively rejected pending C literal spelling audit. 79a8bf6 registers module, f782f30 adds ordered three-statement region action, d342805 emits constant print via original statement lowering and ordinary fallback with original function-scope nullable array slot. 399b82b adds seven oracle cases (empty, partial, exact, repeated periods and literal-bound locals) and escape rejection; independent prefix tests compare positive, negative, zero and overflowing periods against sequential checked addition. All new changes await local gate; assistant has not built or executed the Rust compiler. Next: full gate then BENCH_RUNS=30 bash bench/symbolic.sh pipeline_range; compare historical fused median 15136 us at 4ad7e7f, not same-run isolated speedup. Expected benchmark 281050000, at most 200 compile-time element evaluations, no runtime collection payload in folded branch; no runtime timing claim yet. No general virtual producer, runtime-variable periodic count, arbitrary consumer or default promotion. Allocation exhaustion equivalence remains unresolved.

### Strict C warning regression

User gate after 464c388 stopped at GCC golden tests: 14 passed, one failed (folded_periodic_pipeline_reference). Native sanitizer excerpt reports 528 checks / zero failures; Rust build with warnings as errors and Clippy passed. Generated C rejected with -Werror=unused-variable for all seven immutable length bindings n0 through n6 in the folded branch. This is a code-generation regression: the original declarations remain but the only references are preprocessed away by FC_SYMBOLIC. Commit a9f9066 emits (void)name in the folded branch for the recognized immutable local range end. The literal end needs no such use. This preserves declarations, does not change runtime observable behavior or disable diagnostics, and retains existing regression coverage. Full gate still pending after correction; no performance claim. Next: git pull --ff-only, bash scripts/gate.sh, then if successful BENCH_RUNS=30 bash bench/symbolic.sh pipeline_range.

### Periodic pipeline benchmark result

User benchmark at be2a4363280f9766716105b2aa1fc4c4575fc8d0: WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs per mode including process startup and construction in the materialized case. Both outputs 281050000. Off min/median/max 36797/38338.0/71723 us; on 586/756.5/969 us. Median speedup 50.68x, latency reduction 98.03%. Relative to historical guarded fused median 15136 us at 4ad7e7f, approximately 20.01x, not a matched isolated comparison. Theoretical collection payload avoided 229.2 MB including original input (80 MB) and intermediate stages (149.2 MB); RSS not measured. Compiler interprets at most 200 residues for this benchmark; runtime constant print is not a general arbitrary-data throughput result. Latest benchmark builds and output equivalence passed after a9f9066 warning correction; user did not paste the post-fix full gate result, so full gate status remains unconfirmed. Next: runtime-dependent periodic summaries with prefix-overflow guards, retaining materialized fallback on rejection. No default promotion or resource-exhaustion equivalence claim.

### Runtime length extension, first portable implementation

For an immutable int local range end whose value is not statically known, reuse the same three-statement region recognition. Also accept a direct return of the eligible reduction in an int-returning function, with ordinary return lowering preserving cleanup and error ABI. For runtime lengths, restrict the first implementation to nonnegative seed and nonnegative interpreted terms, with period <=4096 and period sum <=INT64_MAX. Precompute the cumulative sum table including zero prefix. A positive runtime length n yields q=n/k, r=n%k; accept only if tail <= INT64_MAX-seed and q <= (INT64_MAX-seed-tail)/period_sum (zero sum handled separately). Nonpositive n returns seed. Every original prefix then fits because all selected terms are nonnegative. Use uint64_t division guards before multiplication; no nonportable __int128 dependency in C. On rejection, run ordinary producer and consumer with original source locations and scope ownership. Constant folding keeps its more general signed-prefix proof. Runtime tables are static read-only data emitted in the guarded branch, bounded to 4097 entries; no runtime allocation. No new default promotion. Tests must include parameter lengths, partial periods, negative length, overflow diagnostics, nonnegative guard rejection and return cleanup. Mixed-sign runtime summaries deferred.

### Runtime periodic implementation checkpoint

ADR extension 061e3d3 specifies portable runtime summaries. f1da0f7 adds RuntimePeriod with cumulative i64 prefixes (zero included), nonnegative seed and terms, period <=4096, checked period sum; also recognizes direct int returns. 4535360 carries the non-Copy plan in semantic regions. 917aaef emits static uint64_t tables under FC_SYMBOLIC, clamps negative length to zero, uses short-circuit tail/quotient guards before multiplication, handles zero period sum without division, and reuses normal print/return lowering via a scoped scalar temporary. Original producer and consumer execute when the guard rejects or symbolic mode is disabled; source array retains original scope lifetime. fb264f6 adds 30 consecutive lengths, negative length, zero period sum, exact MAX and overflowing return cases with differential output/diagnostics. All new changes await gate. Latest measured constant benchmark 50.68x at be2a436 remains historical; no runtime-length timing claim yet. Mixed-sign runtime terms, negative seeds, periods >4096 and arbitrary consumers remain unsupported by this extension; compile-time signed proof unchanged. No default promotion or resource-exhaustion equivalence claim. Next: full gate, then add a runtime-length benchmark with a nonconstant input source and inspect code to ensure constant propagation does not obscure the measurement.

### Runtime summary validation and benchmark checkpoint

User supplied GATE PASSED after 871e8ab, with 17/17 Clang golden tests visible, strict benchmark compilation, hygiene and formatting. Growth arrays 2.3–3.4x, maps 3.1–4.5x, strings 3.1x. Earlier runtime and GCC counts not visible in excerpt. This validates parameterized periodic summaries, direct returns and overflow fallback. 13fd5ce adds bench/pipeline_runtime.fc, eight varying calls totaling 10,001,036 source elements, expected output 281089532 from an independent period/tail calculation. 95f88f0 registers the benchmark. C optimizer may propagate caller constants; benchmark is parameterized, not external-input throughput, and assembly must establish residual runtime calculations. No new timing claim. Next: BENCH_RUNS=30 bash bench/symbolic.sh pipeline_runtime. Mixed-sign runtime summaries and external-input harness remain outstanding; allocation exhaustion equivalence unresolved; opt-in unchanged.

### Parameterized periodic benchmark result

User benchmark at 946b60c3651d3e2e41c9b9d3d6aeba63f5883377: WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs per mode including startup. Eight calls with lengths 1250000+j*37 for j=0..7 (10,001,036 source elements). Independent oracle and both modes agree on 281089532. Off min/median/max 44008/47393.0/56927 us; on 616/772.5/1050 us. Median speedup 61.35x, latency reduction 98.37%. Parameterized Fastc source and runtime summary lowering validated by prior gate, but caller constants may be propagated by C optimizer; not an external-input throughput measurement. No universal performance claim, no RSS measurement or default promotion. Next research: mixed-sign runtime prefix extrema with portable guarded arithmetic and an independently controlled input harness. Allocation-exhaustion equivalence remains unresolved.

### Signed runtime prefix proof

Retain the existing nonnegative fast path. For signed periods, compute cumulative sums, minimum and maximum prefixes including zero; reject if any period prefix does not fit i64. For each possible remainder r, calculate at compile time the inclusive interval of safe complete-period counts q>=1. With period sum S, full-period prefix extrema occur at offsets 0 and (q-1)S; tail extrema occur at qS. Each constraint is affine in q, hence intersecting their integer solutions gives a single interval. Since q=1 includes the first complete period and adding periods moves monotonically in the sign of S, safe counts form a prefix of positive integers (or empty). Calculate maximum count by binary search in 0..=i64::MAX/k, using widened Rust arithmetic and the existing exact repeat proof. Handle q=0 separately: only the tail executes. Emit a static table of maximum safe counts, tail sums and q=0 safety flags. After guard, use unsigned modulo-2^64 arithmetic for seed+q*S+tail, then decode the signed result without implementation-defined unsigned-to-signed narrowing: if bits<=INT64_MAX cast directly, else INT64_MIN+(int64_t)(bits-2^63). All source prefixes have already been proved safe; wrap arithmetic is internal representation only. No C __int128. Bound signed table period to 256 initially to cap compile-time work and data footprint. Keep original fallback and nonnegative path unchanged. Negative literal seeds are deferred because existing pipeline matcher requires HExprKind::Int. Tests must cover zero/positive/negative period drift, tail-only safety, exact limits and cancellation after intermediate overflow. No default promotion.

### Signed runtime summary implementation checkpoint

855d880 specifies signed prefix-count proofs. 5afef56 builds remainder-indexed safe complete-period counts using binary search and exact widened repeat proof; q=0 safety is separate. Monotonicity follows because the first q periods and tail form a prefix of the first q+1 periods and tail for fixed remainder. The upper count is bounded by (INT64_MAX-r)/k, so widened arithmetic remains within i128. d73e3f5 emits a static three-u64-entry row per remainder, checks q against the precomputed bound, then computes the result in unsigned modular arithmetic and decodes to signed without implementation-defined narrowing. Original nonnegative path remains unchanged. 740f410 tests 4200 ordered-reference cases across seven signed periods and six seeds, including extreme seeds and cancellation; 920926b adds native differential tests for positive, negative and zero drift, nonpositive lengths, and cancellation after a failing prefix. New changes await full gate; no signed performance measurement yet. Scope: periods <=256 for signed tables (maximum 6144 bytes), period prefixes must fit i64, nonnegative literal seed in actual runtime matcher (negative seed tested only in independent summary helper). Original fallback retained on rejection, and allocation-exhaustion equivalence remains unresolved. No default promotion. Next: gate, then signed parameterized benchmark and independent external-input harness.
