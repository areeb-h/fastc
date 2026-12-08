# ADR 0021: Polynomial reductions

Experimental, FC_SYMBOLIC only. Baseline gate at 9bf59ea passed 10/10
stages in 27s, 530 native/528 sanitized runtime checks, 22 GCC and
22 Clang golden tests. Growth arrays 1.7–2.3x, maps 3.2–4.7x, strings
3.0–3.2x.

Build on ADR 0020 virtual range proofs. Normalize the producer and each
map into a degree <=2 polynomial in the induction variable, using checked
coefficient arithmetic. Reject filters and non-polynomial operations.
Initially accept only nonnegative coefficients and seed. Original
expression totality is independently proved by the virtual planner.
For count n=max(end,0), compute c0*n+c1*C(n,2)+c2*sum(i^2).
Use a compile-time binary search for a safe maximum count, bounded by
the original virtual proof and exact widened sum <= INT64_MAX. Evaluate
the sum with checked u128 arithmetic during proof; overflow rejects a
candidate. Nonnegative terms imply every original accumulation prefix fits.
At runtime cancel denominator factors before multiplying; omit zero
coefficient terms entirely. Guard count before any arithmetic. All
remaining products and additions are nonnegative and bounded by the
proven sum. Avoid 2*n overflow by evaluating square formula only when
c2>0, which bounds n well below INT64_MAX. Handle n=0 before n-1.
Retain the virtual traversal for counts outside the closed-form guard,
and the ordinary materialized path when virtual proof fails.
No resource-exhaustion equivalence claim; no default promotion.

### Polynomial implementation checkpoint

User gate at 9bf59ea passed 10/10 in 27s; native 530/530, sanitized 528/528, GCC and Clang golden 22 each, growth arrays 1.7–2.3x, maps 3.2–4.7x, strings 3.0–3.2x. This validates guarded virtual producers, source interval propagation and bounded accumulation. ADR 0021 (2f7019a) specifies nonnegative degree<=2 closed forms. 45d25ae normalizes typed producer and map expressions by checked i128 coefficient operations, rejects filters and nonpolynomial stages, and uses checked u128 sum proof to find a safe maximum count. d32eedf registers module; d9f79a5 attaches optional summary to independently proven virtual region. 45bd744 emits denominator cancellation before multiplication, skips zero coefficients, guards before formula, handles nonpositive lengths, retains virtual and materialized fallback. 90d4c3f adds native reference and exact overflow diagnostic tests, supplementing 12500 small mathematical reference cases and extreme count unit cases in polynomial.rs. All new changes await gate. Scope: nonnegative final coefficients and literal nonnegative seed, no filters, direct print/return, original virtual proof prerequisite. No timings yet. No default promotion or allocation-exhaustion equivalence. Next: gate, then polynomial and nonperiodic virtual benchmarks; SIMD is separate research.

### Polynomial gate and benchmark checkpoint

User gate at 0fa5207 passed all ten stages in 27 seconds: 530 native and 528 sanitizer runtime checks, 24 GCC and 24 Clang golden tests, all compiler unit tests (including 12500 mathematical polynomial cases), strict benchmark builds, hygiene and formatting. Growth arrays 2.3–2.5x, maps 3.1–4.8x, strings 3.1x. 0b9a541 adds pipeline_polynomial: eight parameterized lengths 1000000+j*37, producer i*i, map 3*x+7, independent widened arithmetic oracle 8003096571971432232. d54c257 adds pipeline_virtual: eight lengths 1250000+j*37, nonperiodic producer i, filter i<1000000, maps i%997 and 3*x, oracle 11951893296. No polynomial or periodic closed-form plan for this virtual benchmark. 6242f2e registers both. New benchmarks await strict compilation and execution. Compare symbolic off/on with 30 alternating runs each; includes startup, C optimizer may propagate caller constants. No measured performance claim yet. SIMD research follows these baselines; allocation-exhaustion equivalence remains unresolved and symbolic mode remains opt-in.

### Polynomial and virtual benchmark results

User measurements at 503cb07807e4b1927c35c92c9cbd247c8c50fefd, WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 alternating runs per mode including process startup. Polynomial output 8003096571971432232 in both modes; independently verified with Python arbitrary-precision integers using sum(n*(n-1)*(2*n-1)//2+7*n for n in [1000000+j*37 for j in range(8)]). Corrects erroneous prior documentation oracle. Off min/median/max 30876/33301.5/45685 us, on 602/777/1124 us: 42.8591x, 97.67% latency reduction. Virtual output 11951893296 matches independent oracle; off 50137/51553.5/56557 us, on 5344/5561/6344 us: 9.2705x, 89.21% reduction. Both comparisons include construction and startup; caller constant propagation possible; no isolated SIMD or RSS claims. Virtual path remains O(n), polynomial successful path O(1). Next: inspect nonperiodic hot-loop assembly and develop separately controlled predicated lowering experiment. Allocation exhaustion equivalence unresolved; opt-in unchanged.
