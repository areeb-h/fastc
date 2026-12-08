# Semantic optimization research ledger

Status: experimental branch, not release evidence. Updated 2026-12-09.
Companion to [ADR 0014](adr/0014-semantic-optimization.md), not a change to language semantics.

## Implementation register

| Optimization | Implementation commits (abbreviated) | Evidence / remaining obligations |
|---|---|---|
| Tiny map index | 433700c | Existing gate passed; no measured win; cloning may demote despite initial one-way proposal. Need threshold and transition tests. |
| Fused map accumulation | 884b454, 8ac9d69, bc59b38 | Existing gate passed; wordcount ~328 to ~249 ms in historical runs. Need dedicated error/order/COW tests. |
| Recursive checked worker | b9b1238, 15f033f | Existing gate passed; finite induction proof, checked fallback. Need boundary and negative input tests. |
| Linker dead-section elimination | f361cdd | Existing gate passed; Linux host only. Historical stripped minimum 18,640 bytes. Cross-target behavior unverified. |
| Euclidean remainder fix | 95c4947, 5599a71, 9d512f3 | Avoid negating INT64_MIN; division goldens passed. Audit sized integer equivalents. |
| Shared intervals and collection facts | 89d4a52, 1d67064, 1c33917 | Widened endpoint calculations; exhaustive small interval and randomized boundary tests. |
| Native abs and guarded counters | b27e2fb, c4550d28, 2b28b82 | Gate and independent reduction oracle passed. |
| Release O3 | e6c828e, 0de5346 | C competitor corrected to O3 as well. Native tuning not default. |
| Narrow array storage | 6ed832f, 7bdf4cd, e374786, 9f03c73, 28205a8, 2e933c7 | Gate passed; escape/unsupported-operation rejection; unsigned layout boundaries and independent oracle tested. Signed layout coverage incomplete. |
| Cached benchmark modes | adb1cda | Full/regression modes exercised; cached results not contemporaneous. No machine/toolchain fingerprint or persistent run history yet. |
| Bulk false append | d1a3c1d, e084a14, 0610976 | Gate passed; construction reference covers COW. Allocation failure timing/diagnostics may differ. |
| Capacity reservation | d095b0a, 3f0472a, ff0abbd | Gate passed; provisional 128 MiB per-array ceiling; skips shared arrays; incremental fallback. |
| Guarded direct construction | bacdcab, 6ef9fdf | Gate passed incl. GCC/Clang reference tests. Literal or index modulo positive literal, nonnegative range, unique storage and adequate capacity; checked fallback. |
| Narrow intermediate arithmetic | c7183f7 | Gate passed; no measurable gain alone. Signed 32-bit operand/result proof, widened logical result. |
| Bounded partial reductions | 203cd0a, 902fd52, d28c0fe | Benchmark output matches cached reference; subsequent full gate reported passed, including six Clang golden tests and multi-block reference tests. Exact block-boundary and negative initial totals added in d28c0fe; gate failed to compile the test because a literal newline escape was inserted outside a Rust string. Corrected in 11060af; subsequent full gate passed (six Clang golden tests). Overflow fallback coverage remains open. |

| Symbolic pair reductions | 8d0e3d6, ac72d64 | ADR 0015 proposed; independent Rust gap-count model passed all three tests, exhaustive/randomized/boundaries (0.17 s). Typed candidate recognition added in a4dac01 and 4d98e5b; matcher tests passed in subsequent full gate. Experimental opt-in rewrite added in b9ddb91, 36affa97, 2b60087, 687e1b0, ef59bf9; on/off oracle test 59972a3 and separate benchmark 557406d. Integration gate passed and symbolic median 0.649 ms vs quadratic 9.3815 ms (100 alternating runs). Runtime fallback tests added in 0c27577; subsequent full gate passed. Default remains quadratic. |

## Proof obligations

- Physical storage is not the logical type. Narrow layouts are private to local arrays whose accesses and mutations the compiler understands. Unknown use must reject narrowing. Every load widens and every store must be representable.
- Arithmetic narrowing requires both operands and the result to fit signed 32-bit; absolute value additionally excludes INT32_MIN. Preserve checked 64-bit behavior when no proof exists.
- Direct construction requires pure expressions, distinct local targets, unique ownership, sufficient capacity and nonnegative iteration range. No reads of the destination, callbacks or early exits. Keep checked fallback.
- For a nonnegative reduction with per-term upper bound M, block length B <= floor(INT32_MAX/M) guarantees each partial sum fits. Current cap is 65536 and minimum useful block is 256; both heuristic. Outer guard proves full 64-bit accumulation and indexes. Restrict to pure checked-safe expressions. No reassociation of floating point.
- Bulk allocation may move resource exhaustion earlier; this is an open semantic/diagnostic issue, not an established equivalence proof. Review allocator failures, empty ranges, COW and large requests.
- Do not claim vector instruction selection from timing alone; inspect assembly.

## Observed benchmark history

Milliseconds, user-reported local medians. Rows are successive observations, not a controlled ablation study. Cached competitors use different storage and allocation strategies. Hardware/toolchain metadata not supplied. No universal language-speed claim.

| Stage | k1 dot | k4 allpairs |
|---|---:|---:|
| Pre-narrow, C O3 comparison (50 runs) | 146.095 | 22.219 |
| Narrow storage, first full regression | 98.866 | 15.833 |
| Follow-up before reservation | 100.369 | 16.700 |
| Reservation | 97.439 | 15.818 |
| Direct construction | 86.687 | 15.795 |
| Narrow arithmetic | 87.278 | 15.913 |
| Bounded accumulation | 84.106 | 9.385 |

Latest bounded accumulation (30 runs): dot min/median/max 81.395/84.106/93.547 ms; allpairs 9.276/9.385/10.454 ms.
Cached C/Rust/Go references: dot 369.226/356.640/358.230 ms; allpairs 22.421/18.947/57.706 ms.
Sieve bulk initialization: 41.823 to 38.151 ms, latest spread 29.867–62.423 ms, C cached 36.010 ms. Mandelbrot apparent 86.676 ms regression reverted to 76.561 ms on 50-run retest. Wordcount latest recorded 249.060 ms; naive matmul 347.174 ms.
Full gate subsequently reported passed after the partial-reduction reference tests (six Clang golden tests). Growth ratios in that run: arrays 2.2–2.9x, maps 3.1–4.5x, strings 3.1–3.2x for 4x input.

## Reproduction

    git switch research/semantic-optimization
    git pull --ff-only
    bash scripts/gate.sh
    BENCH_RUNS=30 BENCH_STATS=1 bash bench/run.sh full
    KERNELS="k1_dot k4_allpairs" BENCH_RUNS=30 BENCH_STATS=1 bash bench/run.sh regression

Full rebuilds comparator baselines; regression uses cached outputs/timings. Use full after source, hardware or toolchain changes, regression for focused experiments, gate only for test/docs-only changes. Verify exit status and output. Keep raw logs with exact commit, CPU, OS, compiler versions/flags, allocation settings and repetitions. Collect RSS and page faults; interleave comparisons and include matched physical layout/native flags before publishing claims.

## Next work and release blockers

1. Gate after 11060af passed; add overflow fallback and emitted-code assertions.
2. Audit proof soundness and add differential tests (including deliberately disabled optimizations; independent evaluator still pending).
3. Inspect generated assembly; measure matched-width C/Rust/Go and resource consumption. Retain same-algorithm quadratic benchmark.
4. Symbolic all-pairs candidate: histogram h(v), prefix count C(v), prefix weighted sum P(v); sum h(v)*(v*C(v)-P(v)). For bounded integer domain k, O(n+k) vs O(n²). See [ADR 0015](adr/0015-symbolic-reductions.md) for the equivalent gap-count identity, widened arithmetic and fallback obligations. Prototype in experiments/symbolic/pair_distance.rs; run with `rustc --edition=2021 --test experiments/symbolic/pair_distance.rs -o target/pair-distance-test && target/pair-distance-test`. The prototype uses fixed scratch storage and does not implement the proposed profitability guard; opt-in production integration passed its initial gate and benchmark. See latest checkpoint below.
5. Continue map A3–A5, shared MIR, region/escape analysis, cache-aware computation only after separate design and correctness review. Modules and web service remain the product roadmap.

## Documentation rule for future changes

Before implementing a semantic change, update or create its ADR. For every optimization, record eligibility, fallback, proof, failure behavior, source files, tests, commit and measured result in this ledger (or linked focused design document). Keep unsuccessful experiments and regressions. Distinguish proposed, committed, gate-passed, benchmarked and independently validated. Do not advance a release status without evidence. Automating run metadata, documentation checks and optimization-off differential testing remains open.

## Continuation checkpoint

At 11060af, the latest confirmed full gate is the six-golden-test run before d28c0fe. The next gate failed at Rust test compilation, not at an optimization assertion; runtime sanitizer checks reported 144 checks, zero failures. Do not label the corrected tests passed until the gate is rerun. Independent symbolic tests are also pending. No production symbolic transformation is enabled. The next steps are gate, standalone symbolic oracle tests, then typed matcher and guarded integration with a separate same-algorithm baseline. Preserve the existing checked fallback, quadratic measurements, and ADR/ledger updates. No repeat full benchmark for a test-only fix.

### Latest continuation checkpoint

User-reported gate after 11060af passed (six Clang golden tests), with growth ratios arrays 2.2–2.6x, maps 3.2–4.5x, strings 3.1–3.2x at 4x input. Standalone symbolic prototype: all three tests passed in 0.17 s. Typed recognition in `crates/check/src/symbolic.rs` is a whitelist for zero-based exclusive nested ranges with immutable shared end and a single absolute-distance addition; structural recognition is not proof of valid bounds or safe arithmetic. Matcher tests cover positive and rejected shapes. Run gate before enabling any rewrite; preserve original quadratic benchmark. No benchmark needed for recognition-only changes.

### Experimental execution checkpoint

User reported full gate passed after typed matcher (six Clang golden tests; arrays 1.5–2.5x, maps 3.2–4.9x, strings 3.1x at 4x input). Runtime helper and emitter are now connected under FASTC_SYMBOLIC=1, with conservative integer room, domain, length, descriptor and profitability checks and original-loop fallback. See ADR 0015 for stack and arithmetic limits. The independent integration test checks generated guard and output for both flag values in debug/release. Run gate before benchmarking. The separate bench/symbolic.sh compares alternating off/on runs without updating quadratic cache. At this historical checkpoint no new integration test or timing had yet been observed. Remaining work: overflow/bounds fallback tests, matched algorithm competitors, stack budget, broader effects/ownership proofs.

### Symbolic validation checkpoint (ec55fa5)

Full gate reported passed, including seven Clang golden tests and on/off reference comparisons. Growth ratios: arrays 2.3–3.2x, maps 3.2–4.5x, strings 3.1x. Dedicated benchmark: 100 alternating runs per mode, identical output 37499962500; Linux 6.18.58.1-microsoft-standard-WSL2 x86_64, GCC 13.3.0 (Ubuntu 13.3.0-6ubuntu2~24.04.1). Quadratic min/median/max 9.224/9.3815/11.112 ms; symbolic 0.603/0.649/0.996 ms. Median 14.46x speedup, 93.08% lower time. Process startup included; no CPU model, RSS or matched-algorithm competitors yet. Do not mix these numbers into the same-algorithm quadratic table. New runtime fallback and descriptor tests in 0c27577 subsequently passed the full gate; no production behavior change. Next: validate these tests, matched algorithm comparisons, stack budget and error-equivalence tests before default promotion.

### Fallback validation checkpoint

User reported full gate passed following 0c27577 and its documentation commits: seven Clang golden tests, growth ratios arrays 1.4–3.7x, maps 3.1–5.0x, strings 3.0–3.1x. Direct symbolic helper success and rejection tests now gate-passed. No new performance measurement. Symbolic remains opt-in; matched algorithm comparisons, error-equivalence and stack-budget evaluation remain open.

## Periodic reduction validation checkpoint

At 17bb493da7f7e64b5e64ecffb94c4f30d2e3b161, user reported full gate passed (eight Clang golden tests), including emitted-guard checks, matcher rejection and independent on/off debug/release reference tests. Previous integration-only gate at d57f4b8 also passed. Latest growth ratios at 4x input: arrays 2.3–2.8x, maps 3.2–4.3x, strings 3.0–3.1x.

`BENCH_RUNS=30 bash bench/symbolic.sh k1_dot`: Linux 6.18.58.1-microsoft-standard-WSL2 x86_64; Ubuntu GCC 13.3.0-6ubuntu2~24.04.1; 30 alternating runs per mode, process startup included. Identical output 105599878134. Off min/median/max 83331/85270.5/190420 us; on 629/778.5/899 us. Median ratio 109.53x (99.087% lower time). This is an algorithmic transformation comparison on identical fastc source, not same-algorithm language throughput. CPU model, peak RSS, allocation counts and matched-algorithm competitors remain unmeasured. Theoretical payload eliminated: two 50M byte arrays = 100,000,000 bytes; 8633 term evaluations instead of 50M. These are derived, not measured memory or instruction counts.

Implementation: 668f9b5 (ADR), 44a46a1 (typed matcher), e702912/f12cfbd (runtime interface/helper), a024ffb/d57f4b8 (emission and signed literals), 339781a (oracle), 9c0a5bb (benchmark), 17bb493 (matcher rejection). Direct runtime test commit 87b7686 adds 360 scalar cases and integer-boundary/fallback checks; not yet run. No runtime algorithm change in that commit. Next gate only; no benchmark repetition required.

Important limitation: the emitter currently places the original array declarations and cleanup in a private C region even when FC_SYMBOLIC is off. Thus the default path retains the original computation but shortens the lifetime of the two proven-dead arrays, and is not byte-for-byte original code generation. Resource exhaustion behavior can change in either mode. Keep symbolic off by default and address baseline lifetime preservation before promotion. The region matcher is deliberately narrow, not general escape analysis or general loop fusion. Error-equivalence, resource/stack policy, matched algorithm competitors and measured memory remain open.

### Exact overflow-guard correction

The gate at ed8caef stopped at the ordinary C runtime test: 527 checks, one failure (test_main.c:632). The original conservative bound n*(p-1)*(q-1) was 2 for n=p=q=2, but the exact increment was 1, so the guard rejected a valid final INT64_MAX result. The test required successful optimization rather than safe fallback. This is not an incorrect computed value or undefined behavior; it exposed avoidable rejection. Commit f0534a2 replaces the loose precheck with an exact post-scan division guard: period and tail sums are bounded below 2^48, then check tail <= room and full <= (room-tail)/sum before multiplying. room is capped at INT64_MAX to preserve representable signed increment. Nonnegative terms ensure intermediate accumulation cannot overflow when final addition fits. Commit a60552a adds true overflow rejection, huge safe n, and maximal-period overflow cases. The new full gate has not run. Earlier 0.7785 ms measurement belongs to the prior implementation; rerun focused symbolic dot only after validation if updated timing is required. No default promotion or change to allocation lifetime policy.

### Lifetime correction checkpoint

User reported full gate passed at ac66cad: native runtime 530 checks, sanitizer runtime 528 checks, zero failures; eight GCC and eight Clang golden tests; warnings, clippy, strict compilation, hygiene and growth passed. Exact overflow correction is validated. Growth ratios arrays 1.4–2.3x, maps 3.2–4.6x, strings 3.0–3.1x. Commit 036e18a moves virtual-array pointer slots into the original function scope, initializes them to NULL, allocates only in the original computation branch, and registers ordinary scope cleanup for both paths. This restores original allocation lifetime when disabled or rejected; accepted optimization releases null pointers safely. Scalar constant initialization still moves earlier, and resource exhaustion equivalence for successful elimination remains unresolved. Commit 3f5ca07 extends generated-C assertions for original-scope cleanup. New changes await gate. No benchmark repetition necessary for this validation stage.

### Semantic planning checkpoint

Full gate at 75ab228 passed: 530 native / 528 ASan+UBSan checks, zero failures; eight golden tests each under GCC and Clang; hygiene, strict compilation and growth passed (arrays 1.8–2.5x, maps 3.2–4.6x, strings 3.0–3.1x). This validates original-scope periodic cleanup. Resource exhaustion on successful elimination remains unresolved. ADR 0017 (7bc8177) defines shared guarded semantic plans; 26f4569 introduces ordered nonoverlapping regions and shared histogram eligibility, 3a45880 exports the module, d30619c integrates it into lowering. No new optimization or timing claim; prior measured symbolic results are unchanged historical observations. New planner unit test and full gate pending. Next: effect summaries with conservative unknown effects, reusable local-use facts, stable identities and proof obligations; avoid claiming complete MIR. No benchmark rerun for this extraction unless generated execution changes.

### Effect analysis checkpoint

User supplied a partial gate log after 1145464: eight Clang golden tests passed, hygiene and strict benchmark compilation reached, growth arrays 2.2–2.8x, maps 3.1–4.3x, strings 3.1x, formatting reached. Final GATE PASSED marker absent; do not record a complete gate from this excerpt alone. ADR update 8f451e7 specifies observational may-effects; 4c5e095 adds effects.rs with deterministic local read/write/definition sets and conservative allocation, failure, output, unknown-call and control flags, and a nested place-mutation test. bf52499 exports the module. No transformation consumes the new summary yet. The summary is syntactic and not path-sensitive, does not establish termination or interprocedural effects, and is not sufficient to authorize reordering. Pattern binding and catch binding definitions are not exhaustively represented; further audit needed before using definitions for liveness. Gate pending. No benchmark repetition necessary.

### Pipeline fusion checkpoint

Full gate at 109b7ef passed: 530 native / 528 sanitized runtime checks, eight GCC and Clang golden tests; growth arrays 2.3–3.1x, maps 3.2–4.9x, strings 3.1–3.2x. This validates shared local-reference escape checks (45556a5) and pattern/catch definitions (109b7ef), following the earlier full gate at d0c1e5b. ADR 0018 (2f3bde8), a333d6e typed filter/reduce recognition, 1a9303a fused lowering, and 28113db differential tests subsequently passed the full gate at 28113db: 530 native / 528 sanitized checks; nine GCC and Clang golden tests; arrays 1.8–2.1x, maps 3.2–4.8x, strings 3.0–3.2x. Four eligible and two rejected cases matched independent expectations in both modes. Restriction: existing ordinary i64 array local, literal integer seed, total predicate whitelist, ordered checked addition. Materialized branch currently releases the filtered temporary at the end of the fused expression rather than the original surrounding statement; successful elimination and this lifetime difference leave resource exhaustion semantics unresolved. No default promotion. b0095e1 adds a 10M-element filter benchmark, c5a7b4b enables it in symbolic.sh; expected output 372500000, theoretical 40 MB intermediate element payload eliminated. ba0efd2 adds checked overflow equivalence including exact exit status/stdout/stderr. New tests and benchmark pending. Next gate and BENCH_RUNS=30 bash bench/symbolic.sh pipeline_filter. No performance claim yet.

### First pipeline performance measurement

User reported benchmark at c4a637a12575dc6a841203b0d38aa8cd3cef9c0c: `BENCH_RUNS=30 bash bench/symbolic.sh pipeline_filter`, Linux 6.18.58.1-microsoft-standard-WSL2 x86_64, Ubuntu GCC 13.3.0-6ubuntu2~24.04.1, 30 alternating runs per mode including startup and input construction. Identical output 372500000. Off min/median/max 19806/20558.0/52235 us; on 14222/14663.5/20161 us. Median speedup 1.4020x, latency reduction 28.67%. Theoretical intermediate payload eliminated: 5M i64 values = 40 MB, excluding spare capacity. RSS and allocation counts not measured. The user supplied benchmark output, not the latest gate output; ba0efd2 overflow equivalence remains unconfirmed. Earlier gate at 28113db passed. No default promotion. Next: restore materialized temporary lifetime, validate failure equivalence, then expand eligible producer expressions. Keep historical timings separate from subsequent implementations.

### Pipeline fallback ownership correction

Commit c53b2e7 replaces the prematurely ended fallback frame with a nullable array slot registered in the original expression frame. The fallback evaluates the filter normally, transfers ownership of the intermediate into the slot, and reduces from the already evaluated value; the successful fused branch leaves the slot NULL. Ordinary reverse-order frame cleanup releases the slot once. The shared each_from_value lowering separates traversal from source evaluation. Commit 4c18daa extends the existing differential test with two eligible reductions in one expression and asserts both final slots survive past the last guard. New implementation and regression test await gate; the earlier overflow-equivalence test ba0efd2 is also awaiting explicit gate evidence. Successful materialization elimination still changes allocation/resource exhaustion behavior. The 1.4020x measurement belongs to c4a637a, not this implementation. No new timing claim and no default promotion. Next: validate gate before broadening pipeline eligibility.

### Range-aware pipeline implementation checkpoint

Full gate at a103920 passed with 530 native and 528 sanitized checks and ten GCC/Clang golden tests, including overflow diagnostic equivalence and original statement-frame lifetime. Multi-stage planner ca13dfe, lowering 45183de and differential tests dc38d5d passed the full gate at dc38d5d: 530 native / 528 sanitized checks; eleven golden tests under each compiler; arrays 2.3–2.6x, maps 3.2–4.6x, strings 3.0x growth at 4x input. ADR extension 2a34d74 specifies range propagation. b143877 now traverses ordered producer stages from a full i64 domain, refines conjunctions and integer comparisons with checked strict endpoints, and recursively proves add/subtract/multiply and positive modulo via widened Interval arithmetic. Bitwise complement transforms endpoints; other bitwise operations conservatively return the full interval. Unproven arithmetic, contradictory bounds, and impossible strict endpoints reject fusion. Disjunction and negation remain unrefined. 642e027 adds ten on/off differential cases with independent reference calculations and five expected fused markers. These new changes await full gate. Existing checked lowering remains unchanged; proofs authorize fusion only, not check removal. No new performance measurement, no default promotion. Resource-exhaustion equivalence on eliminated allocations is unresolved. Next gate before benchmark or further eligibility expansion.

### Native arithmetic lowering checkpoint

Full gate at c5844ba passed: 530 native / 528 sanitized runtime checks, twelve GCC and twelve Clang golden tests, compiler warnings/clippy, strict benchmarks, hygiene and formatting. Growth at 4x input arrays 2.2–2.9x, maps 3.1–5.4x, strings 3.0–3.1x. This validates range-aware fusion eligibility and the ten new differential cases. ADR update 653738a specifies scoped stage-input proofs. Commit 0409b72 stores each stage's input interval in the plan, and aeb6794 installs that fact only during fused lambda emission, restoring the previous fact immediately after. This reuses existing int_bound-based native i64 and proven i32 add/subtract/multiply lowering; expressions unsupported by that lowering remain checked. No stage facts are installed for the materialized branch or reduction accumulator. Commit 4ba01ba asserts narrowed native arithmetic, no multiplication helper in the first fused case, and checked addition in reduction and original multiplication/addition in fallback. New changes await gate; no new performance claim. Resource-exhaustion equivalence on successful allocation elimination remains unresolved. Next: benchmark a range-proven multi-stage pipeline after validation, then evaluate bounded reduction partials and vectorization without reassociating potentially overflowing reductions.

### Validated native arithmetic and range benchmark baseline

Full gate at 7245f57 passed: 530 native / 528 sanitized checks, twelve GCC and twelve Clang golden tests, compiler warnings, clippy, hygiene, strict benchmarks and formatting. Growth arrays 2.1–2.7x, maps 3.2–4.7x, strings 3.0–3.1x. This validates scoped stage facts and generated native map arithmetic while preserving checked accumulation and fallback checks. b3a4dac adds pipeline_range.fc (10M inputs i%200, four producer stages), e07cab1 enables the alternating benchmark harness. Independent expected output: 281050000 (50000 periods, each summing 73 terms 2x+5 for x=0..72). Intermediate element payload 149.2 MB in the materialized path, zero in fused path; input, capacity, allocator overhead and RSS excluded. Benchmark pending. Next: BENCH_RUNS=30 bash bench/symbolic.sh pipeline_range. Before reduction specialization, preserve this baseline. Future candidate: use length and final nonnegative interval to prove every prefix fits i64 with a checked guard; fallback to ordered checked accumulation if proof fails. No implementation of that guard or SIMD yet. No default promotion; resource exhaustion policy unresolved.

### Guarded accumulation implementation checkpoint

User benchmark at ceac42f5fa45535b7ee8ef2b815390660998ad5e: pipeline_range, WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs including input construction/startup. Equal output 281050000, off min/median/max 36920/41128.5/83032 us, on 14466/15185.5/19009 us. Median speedup 2.7084x, latency reduction 63.08%. Theoretical intermediate payload saved 149.2 MB; RSS not measured. ADR 98a3e39 specifies guarded bounded accumulation. 7a23b54 records final interval and computes safe count bounds for nonnegative seed/terms, with unit tests for zero, boundary, negative and invalid intervals. cbaa5fa emits distinct i32, i64 and ordered checked loops selected by source length, avoiding any multiplication in the runtime guard; zero upper bound uses unconditional i64 to avoid a tautological size comparison. Materialized fallback unchanged. 9ba97f5 adds width-transition, empty and zero-valued input, conservative guard failure with successful checked execution, and exact overflow diagnostic equivalence tests. New changes await full gate. No new performance claim or SIMD claim. Resource exhaustion equivalence remains unresolved; default remains off. Next: gate, then repeat pipeline_range benchmark to compare with the historical 15.1855 ms fused median; inspect assembly for vectorization rather than assuming it.

### Bounded accumulator validation and measurement

User supplied full GATE PASSED marker at 4ad7e7f; visible excerpt contains fourteen passing golden tests and passing hygiene, strict compilation, growth and formatting. Growth arrays 2.5–2.9x, maps 3.0–5.2x, strings 3.0–3.2x. Earlier runtime counts are not repeated in this excerpt. Benchmark at 4ad7e7f4ee68cc6bd3788a6e2baa73a8b46e2a38: WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs including startup and construction, output 281050000. Off min/median/max 38687/42064.0/93178 us; on 14834/15136.0/19753 us. Same-run median speedup 2.7790x, latency reduction 64.02%. Historical fused median 15185.5 us at ceac42f; improvement 49.5 us (0.33%), no meaningful incremental performance gain established. Do not attribute cost to construction or lack of SIMD without evidence. Commit 5ba9f73 adds diagnostic bench/inspect_pipeline.sh, storing generated C, both native binaries, stdout and disassembly under target/pipeline-inspect. Requires local objdump. Script not run in assistant environment. Next: inspect actual hot loop and isolate construction cost; consider branchless safe predication or producer virtualization only after reviewing evidence. No default promotion; allocation semantics unresolved.

### Native assembly evidence and next research direction

User ran bench/inspect_pipeline.sh at c9e1e2e with GCC 13.3.0 and identical output 281050000, then supplied Intel-syntax main disassembly for both modes. Mode 1: length guard at 1631, scalar i32 hot loop 1658–1678, unsigned compare against 99 rejects negative and >99 inputs, LEA computes 2*x+5 and conditional move selects accumulator update for x'<150. No packed integer arithmetic or overflow branch in that loop. i64 native loop 1750–1774; ordered checked loop 1708–173e retains jno and fc_panic. XMM zeroing at 1610–162c is initialization, not SIMD reduction. Producer fast loop 17a0–17e4 stores i%200 via reciprocal multiplication and updates array length per element; original i64 array 80 MB logical payload remains. Mode 0: materialized stages allocate at 16c6, 174f, 17ef, 1895; map multiplication seto at 17a8, addition seto at 1853, checked accumulation jo at 1942. These are static instruction observations, not sampled time attribution. No SIMD claim. Next research: producer virtualization for exclusively consumed local arrays, followed by periodic evaluation for total bounded transformations. Require exact source-order matching, no external references or aliases, preserve seed and checked reduction behavior, ordinary materialized fallback and ownership lifetime, and opt-in allocation policy. No implementation or benchmark claim yet.

### Periodic pipeline folding implementation checkpoint

ADR 0019 (635ac9f) records a three-statement, top-level, exclusively consumed array region. 318855e implements a separate checked integer/predicate interpreter and widened i128 prefix summary; the extrema of complete-period prefixes occur at first/last period offsets, and the incomplete tail is checked separately. Counts are nonnegative i64, period <=65536, and stages <=16. Only literal range ends or earlier immutable literal bindings are recognized; only a direct single-argument print of an eligible reduction is accepted. Existing pipeline proof is required, and any evaluation failure or out-of-range prefix rejects folding rather than suppressing the original failure. INT64_MIN final result is conservatively rejected pending C literal spelling audit. 79a8bf6 registers module, f782f30 adds ordered three-statement region action, d342805 emits constant print via original statement lowering and ordinary fallback with original function-scope nullable array slot. 399b82b adds seven oracle cases (empty, partial, exact, repeated periods and literal-bound locals) and escape rejection; independent prefix tests compare positive, negative, zero and overflowing periods against sequential checked addition. All new changes await local gate; assistant has not built or executed the Rust compiler. Next: full gate then BENCH_RUNS=30 bash bench/symbolic.sh pipeline_range; compare historical fused median 15136 us at 4ad7e7f, not same-run isolated speedup. Expected benchmark 281050000, at most 200 compile-time element evaluations, no runtime collection payload in folded branch; no runtime timing claim yet. No general virtual producer, runtime-variable periodic count, arbitrary consumer or default promotion. Allocation exhaustion equivalence remains unresolved.

### Strict C warning regression

User gate after 464c388 stopped at GCC golden tests: 14 passed, one failed (folded_periodic_pipeline_reference). Native sanitizer excerpt reports 528 checks / zero failures; Rust build with warnings as errors and Clippy passed. Generated C rejected with -Werror=unused-variable for all seven immutable length bindings n0 through n6 in the folded branch. This is a code-generation regression: the original declarations remain but the only references are preprocessed away by FC_SYMBOLIC. Commit a9f9066 emits (void)name in the folded branch for the recognized immutable local range end. The literal end needs no such use. This preserves declarations, does not change runtime observable behavior or disable diagnostics, and retains existing regression coverage. Full gate still pending after correction; no performance claim. Next: git pull --ff-only, bash scripts/gate.sh, then if successful BENCH_RUNS=30 bash bench/symbolic.sh pipeline_range.
