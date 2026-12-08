# ADR 0016: Periodic reductions over virtual collections

Status: Proposed, experimental; initial integration, differential gate and benchmark passed. Builds on ADR 0014 and 0015.

Recognize a top-level consecutive region: two empty local integer arrays,
one exclusive zero-based producer loop appending i % p and i % q,
a literal integer accumulator declaration, and a matching exclusive
zero-based consumer loop adding the product of corresponding elements.
Both loops must share an immutable bound. Reject any other array use or
mutation, including subsequent reads, escaping references and captures.
No other statements may be moved. No new syntax.

For positive p,q, L=lcm(p,q) is a period. For n>=0 the sum is
floor(n/L)*S(L)+S(n mod L). Accumulate period and tail together in one
pass. Bound p,q and L to 65536. Each term is below 2^32 and at most 2^16 terms are scanned, so period and tail sums are below 2^48. Let room be min(INT64_MAX, INT64_MAX-initial), computing the difference in unsigned arithmetic. Reject if tail_sum > room or if period_sum is nonzero and full_periods > (room-tail_sum)/period_sum. This proves the exact increment fits signed i64 and the final addition cannot overflow. Fall back when the guard fails. Negative n is an empty range.
All terms are nonnegative and both modulo operations are defined.
Use unsigned arithmetic within proven bounds, then signed final addition.

Emit a guarded region before the array declarations, with the original
original computation in a guarded branch on failure. Declare the final
accumulator and nullable array slots in the enclosing scope; original arrays have no subsequent use. Keep ordinary scope cleanup.
Keep original computations in default builds (FASTC_SYMBOLIC=0); see historical lifetime limitation and correction below.
Eliminated allocations can change resource exhaustion behavior; this is
an explicitly unresolved experimental semantic policy, not strict
equivalence in the presence of allocation failure. No default promotion.

Validate matcher rejection, emitted guard, independent numeric oracle,
on/off debug/release, and runtime fallback. Separate timing from existing
same-algorithm baselines. The optimization is not a general escape
analysis or a general loop fusion pass.

## Periodic reduction validation checkpoint

At 17bb493da7f7e64b5e64ecffb94c4f30d2e3b161, user reported full gate passed (eight Clang golden tests), including emitted-guard checks, matcher rejection and independent on/off debug/release reference tests. Previous integration-only gate at d57f4b8 also passed. Latest growth ratios at 4x input: arrays 2.3–2.8x, maps 3.2–4.3x, strings 3.0–3.1x.

`BENCH_RUNS=30 bash bench/symbolic.sh k1_dot`: Linux 6.18.58.1-microsoft-standard-WSL2 x86_64; Ubuntu GCC 13.3.0-6ubuntu2~24.04.1; 30 alternating runs per mode, process startup included. Identical output 105599878134. Off min/median/max 83331/85270.5/190420 us; on 629/778.5/899 us. Median ratio 109.53x (99.087% lower time). This is an algorithmic transformation comparison on identical fastc source, not same-algorithm language throughput. CPU model, peak RSS, allocation counts and matched-algorithm competitors remain unmeasured. Theoretical payload eliminated: two 50M byte arrays = 100,000,000 bytes; 8633 term evaluations instead of 50M. These are derived, not measured memory or instruction counts.

Implementation: 668f9b5 (ADR), 44a46a1 (typed matcher), e702912/f12cfbd (runtime interface/helper), a024ffb/d57f4b8 (emission and signed literals), 339781a (oracle), 9c0a5bb (benchmark), 17bb493 (matcher rejection). Direct runtime test commit 87b7686 adds 360 scalar cases and integer-boundary/fallback checks; not yet run. No runtime algorithm change in that commit. Next gate only; no benchmark repetition required.

Important limitation: the emitter currently places the original array declarations and cleanup in a private C region even when FC_SYMBOLIC is off. Thus the default path retains the original computation but shortens the lifetime of the two proven-dead arrays, and is not byte-for-byte original code generation. Resource exhaustion behavior can change in either mode. Keep symbolic off by default and address baseline lifetime preservation before promotion. The region matcher is deliberately narrow, not general escape analysis or general loop fusion. Error-equivalence, resource/stack policy, matched algorithm competitors and measured memory remain open.

### Exact overflow-guard correction

The gate at ed8caef stopped at the ordinary C runtime test: 527 checks, one failure (test_main.c:632). The original conservative bound n*(p-1)*(q-1) was 2 for n=p=q=2, but the exact increment was 1, so the guard rejected a valid final INT64_MAX result. The test required successful optimization rather than safe fallback. This is not an incorrect computed value or undefined behavior; it exposed avoidable rejection. Commit f0534a2 replaces the loose precheck with an exact post-scan division guard: period and tail sums are bounded below 2^48, then check tail <= room and full <= (room-tail)/sum before multiplying. room is capped at INT64_MAX to preserve representable signed increment. Nonnegative terms ensure intermediate accumulation cannot overflow when final addition fits. Commit a60552a adds true overflow rejection, huge safe n, and maximal-period overflow cases. The new full gate has not run. Earlier 0.7785 ms measurement belongs to the prior implementation; rerun focused symbolic dot only after validation if updated timing is required. No default promotion or change to allocation lifetime policy.

### Lifetime correction checkpoint

User reported full gate passed at ac66cad: native runtime 530 checks, sanitizer runtime 528 checks, zero failures; eight GCC and eight Clang golden tests; warnings, clippy, strict compilation, hygiene and growth passed. Exact overflow correction is validated. Growth ratios arrays 1.4–2.3x, maps 3.2–4.6x, strings 3.0–3.1x. Commit 036e18a moves virtual-array pointer slots into the original function scope, initializes them to NULL, allocates only in the original computation branch, and registers ordinary scope cleanup for both paths. This restores original allocation lifetime when disabled or rejected; accepted optimization releases null pointers safely. Scalar constant initialization still moves earlier, and resource exhaustion equivalence for successful elimination remains unresolved. Commit 3f5ca07 extends generated-C assertions for original-scope cleanup. New changes await gate. No benchmark repetition necessary for this validation stage.

### Lifetime validation

Full gate passed at 75ab228: native 530 checks, ASan/UBSan 528 checks, zero failures; eight GCC and eight Clang golden tests, including all periodic generated-code lifetime assertions. Growth ratios arrays 1.8–2.5x, maps 3.2–4.6x, strings 3.0–3.1x. Original fallback allocation lifetime is now gate-validated. Successful elimination resource-exhaustion policy remains unresolved.
