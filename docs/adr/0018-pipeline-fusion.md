# ADR 0018: Integer collection pipeline fusion

Status: Proposed, experimental.

Start with an integer array followed by filter and reduce. Fuse only when
the filter predicate is total, pure, and allocation-free, and the starting
value is a literal integer. Allow checked reduction arithmetic in its
original selected-element order. Moving the reduction across future
predicate evaluations is then safe with respect to ordinary checked
failure, because those evaluations cannot fail or have effects.

Initially accept predicates built solely from integer literals, the
predicate parameter, integer comparisons, and boolean connectives.
Accept a reduction body consisting of integer addition of its two
parameters, preserving checked addition and source location. Require
ordinary i64 array representation; do not read narrowed arrays as i64.
The source expression is evaluated once before the traversal, in both paths.

Keep the original materialized path available under FASTC_SYMBOLIC=0.
As with ADR 0016, eliminated allocations may affect resource exhaustion;
no default promotion until the policy is settled. No general map fusion
until we can prove that the mapping expression is total and effect-free.
No reassociation, early termination, or parallelization.

First implement a typed candidate recognizer and rejection tests.
Then lower it through the shared semantic planner and existing ownership
mechanism, and verify generated code and independent on/off results.

### Pipeline fusion checkpoint

Full gate at 109b7ef passed: 530 native / 528 sanitized runtime checks, eight GCC and Clang golden tests; growth arrays 2.3–3.1x, maps 3.2–4.9x, strings 3.1–3.2x. This validates shared local-reference escape checks (45556a5) and pattern/catch definitions (109b7ef), following the earlier full gate at d0c1e5b. ADR 0018 (2f3bde8), a333d6e typed filter/reduce recognition, 1a9303a fused lowering, and 28113db differential tests subsequently passed the full gate at 28113db: 530 native / 528 sanitized checks; nine GCC and Clang golden tests; arrays 1.8–2.1x, maps 3.2–4.8x, strings 3.0–3.2x. Four eligible and two rejected cases matched independent expectations in both modes. Restriction: existing ordinary i64 array local, literal integer seed, total predicate whitelist, ordered checked addition. Materialized branch currently releases the filtered temporary at the end of the fused expression rather than the original surrounding statement; successful elimination and this lifetime difference leave resource exhaustion semantics unresolved. No default promotion. b0095e1 adds a 10M-element filter benchmark, c5a7b4b enables it in symbolic.sh; expected output 372500000, theoretical 40 MB intermediate element payload eliminated. ba0efd2 adds checked overflow equivalence including exact exit status/stdout/stderr. New tests and benchmark pending. Next gate and BENCH_RUNS=30 bash bench/symbolic.sh pipeline_filter. No performance claim yet.

### First pipeline performance measurement

User reported benchmark at c4a637a12575dc6a841203b0d38aa8cd3cef9c0c: `BENCH_RUNS=30 bash bench/symbolic.sh pipeline_filter`, Linux 6.18.58.1-microsoft-standard-WSL2 x86_64, Ubuntu GCC 13.3.0-6ubuntu2~24.04.1, 30 alternating runs per mode including startup and input construction. Identical output 372500000. Off min/median/max 19806/20558.0/52235 us; on 14222/14663.5/20161 us. Median speedup 1.4020x, latency reduction 28.67%. Theoretical intermediate payload eliminated: 5M i64 values = 40 MB, excluding spare capacity. RSS and allocation counts not measured. The user supplied benchmark output, not the latest gate output; ba0efd2 overflow equivalence remains unconfirmed. Earlier gate at 28113db passed. No default promotion. Next: restore materialized temporary lifetime, validate failure equivalence, then expand eligible producer expressions. Keep historical timings separate from subsequent implementations.

### Pipeline fallback ownership correction

Commit c53b2e7 replaces the prematurely ended fallback frame with a nullable array slot registered in the original expression frame. The fallback evaluates the filter normally, transfers ownership of the intermediate into the slot, and reduces from the already evaluated value; the successful fused branch leaves the slot NULL. Ordinary reverse-order frame cleanup releases the slot once. The shared each_from_value lowering separates traversal from source evaluation. Commit 4c18daa extends the existing differential test with two eligible reductions in one expression and asserts both final slots survive past the last guard. New implementation and regression test await gate; the earlier overflow-equivalence test ba0efd2 is also awaiting explicit gate evidence. Successful materialization elimination still changes allocation/resource exhaustion behavior. The 1.4020x measurement belongs to c4a637a, not this implementation. No new timing claim and no default promotion. Next: validate gate before broadening pipeline eligibility.

### Total map and multi-stage extension

Gate at a103920 passed: 530 native / 528 sanitized runtime checks, ten GCC and Clang golden tests, including exact overflow diagnostic equivalence and fallback statement-frame lifetime. Growth arrays 2.0–2.6x, maps 3.1–4.5x, strings 3.1–3.2x.

Generalize the plan to an ordered list of total filter and map stages over an existing i64 array local. Initially allow map expressions consisting of integer literals, the element parameter, bitwise operations, and Euclidean remainder by a positive integer literal. All such operations are total for signed i64 inputs. No checked add/multiply, shifts, unknown calls, captures, or indexing in producers. The reduction remains ordered checked addition with literal seed. Preserve one nullable ownership slot per materialized producer stage, in original evaluation order. In fallback, evaluate each stage once using ordinary lowering from the previous stage's value, transferring ownership into its slot. Release slots in the original statement frame. In the fused branch, perform stages in source order within one loop, continuing on rejected filters. No general arithmetic range propagation yet. Preserve the existing one-stage filter marker for regression tests and add a separate multi-stage/map marker. No default promotion.

### Range-aware extension

Full gate at dc38d5d passed: 530 native and 528 sanitized checks, eleven GCC and Clang golden tests, including mixed pipelines, negative Euclidean remainder, empty input and fallback ownership. Growth arrays 2.3–2.6x, maps 3.2–4.6x, strings 3.0x. ca13dfe, 45183de and dc38d5d implement and validate ordered stages. No multi-stage performance measurement yet.

Start with the full signed i64 interval, independent of backend facts. Process stages in source order. A total filter may refine the surviving interval through conjunctions and comparisons of its parameter to an integer literal, in either operand order. Disjunctions and negations may conservatively leave the interval unchanged. Contradictory bounds may conservatively reject fusion; never use an invalid interval as proof. Strict inequalities use checked endpoint adjustment. A map recursively computes an interval using widened existing Interval arithmetic for checked add/subtract/multiply and positive literal modulo. Bitwise expressions remain total but may yield the full interval. Reject any intermediate arithmetic whose interval does not fit i64, even if a later expression would cancel overflow. Preserve existing checked C lowering initially; these proofs authorize fusion, not removal of checks. No allocation policy or default setting change.

### Range-aware pipeline implementation checkpoint

Full gate at a103920 passed with 530 native and 528 sanitized checks and ten GCC/Clang golden tests, including overflow diagnostic equivalence and original statement-frame lifetime. Multi-stage planner ca13dfe, lowering 45183de and differential tests dc38d5d passed the full gate at dc38d5d: 530 native / 528 sanitized checks; eleven golden tests under each compiler; arrays 2.3–2.6x, maps 3.2–4.6x, strings 3.0x growth at 4x input. ADR extension 2a34d74 specifies range propagation. b143877 now traverses ordered producer stages from a full i64 domain, refines conjunctions and integer comparisons with checked strict endpoints, and recursively proves add/subtract/multiply and positive modulo via widened Interval arithmetic. Bitwise complement transforms endpoints; other bitwise operations conservatively return the full interval. Unproven arithmetic, contradictory bounds, and impossible strict endpoints reject fusion. Disjunction and negation remain unrefined. 642e027 adds ten on/off differential cases with independent reference calculations and five expected fused markers. These new changes await full gate. Existing checked lowering remains unchanged; proofs authorize fusion only, not check removal. No new performance measurement, no default promotion. Resource-exhaustion equivalence on eliminated allocations is unresolved. Next gate before benchmark or further eligibility expansion.

### Scoped native arithmetic proofs

Full gate at c5844ba passed: 530 native / 528 sanitized runtime checks, twelve GCC and Clang golden tests, all compiler and hygiene checks. Growth arrays 2.2–2.9x, maps 3.1–5.4x, strings 3.0–3.1x. The ten range-aware cases are validated.

Carry the input interval for each stage in the plan. Install it only while emitting the corresponding fused lambda, restoring the previous emitter fact immediately afterwards. Reuse existing int_bound-based native add/subtract/multiply lowering, including 32-bit narrowing when both operands and the result fit. No new unchecked expression lowering. Do not install stage facts for materialized fallback or for the accumulator, whose intermediate range is not proved. Test emitted native arithmetic and retained fallback checked arithmetic, along with existing on/off oracle cases. No new default setting or allocation semantics.

### Native arithmetic lowering checkpoint

Full gate at c5844ba passed: 530 native / 528 sanitized runtime checks, twelve GCC and twelve Clang golden tests, compiler warnings/clippy, strict benchmarks, hygiene and formatting. Growth at 4x input arrays 2.2–2.9x, maps 3.1–5.4x, strings 3.0–3.1x. This validates range-aware fusion eligibility and the ten new differential cases. ADR update 653738a specifies scoped stage-input proofs. Commit 0409b72 stores each stage's input interval in the plan, and aeb6794 installs that fact only during fused lambda emission, restoring the previous fact immediately after. This reuses existing int_bound-based native i64 and proven i32 add/subtract/multiply lowering; expressions unsupported by that lowering remain checked. No stage facts are installed for the materialized branch or reduction accumulator. Commit 4ba01ba asserts narrowed native arithmetic, no multiplication helper in the first fused case, and checked addition in reduction and original multiplication/addition in fallback. New changes await gate; no new performance claim. Resource-exhaustion equivalence on successful allocation elimination remains unresolved. Next: benchmark a range-proven multi-stage pipeline after validation, then evaluate bounded reduction partials and vectorization without reassociating potentially overflowing reductions.

### Validated native arithmetic and range benchmark baseline

Full gate at 7245f57 passed: 530 native / 528 sanitized checks, twelve GCC and twelve Clang golden tests, compiler warnings, clippy, hygiene, strict benchmarks and formatting. Growth arrays 2.1–2.7x, maps 3.2–4.7x, strings 3.0–3.1x. This validates scoped stage facts and generated native map arithmetic while preserving checked accumulation and fallback checks. b3a4dac adds pipeline_range.fc (10M inputs i%200, four producer stages), e07cab1 enables the alternating benchmark harness. Independent expected output: 281050000 (50000 periods, each summing 73 terms 2x+5 for x=0..72). Intermediate element payload 149.2 MB in the materialized path, zero in fused path; input, capacity, allocator overhead and RSS excluded. Benchmark pending. Next: BENCH_RUNS=30 bash bench/symbolic.sh pipeline_range. Before reduction specialization, preserve this baseline. Future candidate: use length and final nonnegative interval to prove every prefix fits i64 with a checked guard; fallback to ordered checked accumulation if proof fails. No implementation of that guard or SIMD yet. No default promotion; resource exhaustion policy unresolved.

### Bounded reduction specialization

Benchmark at ceac42f5fa45535b7ee8ef2b815390660998ad5e: WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs including construction/startup, equal output 281050000. Off min/median/max 36920/41128.5/83032 us, on 14466/15185.5/19009 us, median 2.7084x (63.08% reduction). Theoretical eliminated payload 149.2 MB, not measured RSS.

Carry final element interval and use a compile-time maximum safe input length for a nonnegative seed and nonnegative final interval. For signed width W, if seed <= MAX_W and upper > 0, floor((MAX_W-seed)/upper) bounds the input count; upper=0 is safe at any count. Filtered count cannot exceed input count. Every prefix is nonnegative and <= MAX_W, including arbitrary partial sums, so checked addition may be replaced with native addition inside a separately generated loop. Prefer i32 only when the final upper and seed fit i32; otherwise use i64. If length exceeds the chosen bound, run the original ordered checked fused loop, not a failing speculative reduction. Keep materialized mode unchanged. Initial scope excludes negative final bounds; no SIMD claim without assembly evidence. Preserve existing regression markers and checked slow path. No default promotion or resource policy change.

### Guarded accumulation implementation checkpoint

User benchmark at ceac42f5fa45535b7ee8ef2b815390660998ad5e: pipeline_range, WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs including input construction/startup. Equal output 281050000, off min/median/max 36920/41128.5/83032 us, on 14466/15185.5/19009 us. Median speedup 2.7084x, latency reduction 63.08%. Theoretical intermediate payload saved 149.2 MB; RSS not measured. ADR 98a3e39 specifies guarded bounded accumulation. 7a23b54 records final interval and computes safe count bounds for nonnegative seed/terms, with unit tests for zero, boundary, negative and invalid intervals. cbaa5fa emits distinct i32, i64 and ordered checked loops selected by source length, avoiding any multiplication in the runtime guard; zero upper bound uses unconditional i64 to avoid a tautological size comparison. Materialized fallback unchanged. 9ba97f5 adds width-transition, empty and zero-valued input, conservative guard failure with successful checked execution, and exact overflow diagnostic equivalence tests. New changes await full gate. No new performance claim or SIMD claim. Resource exhaustion equivalence remains unresolved; default remains off. Next: gate, then repeat pipeline_range benchmark to compare with the historical 15.1855 ms fused median; inspect assembly for vectorization rather than assuming it.

### Bounded accumulator validation and measurement

User supplied full GATE PASSED marker at 4ad7e7f; visible excerpt contains fourteen passing golden tests and passing hygiene, strict compilation, growth and formatting. Growth arrays 2.5–2.9x, maps 3.0–5.2x, strings 3.0–3.2x. Earlier runtime counts are not repeated in this excerpt. Benchmark at 4ad7e7f4ee68cc6bd3788a6e2baa73a8b46e2a38: WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0 Ubuntu 24.04.1, 30 alternating runs including startup and construction, output 281050000. Off min/median/max 38687/42064.0/93178 us; on 14834/15136.0/19753 us. Same-run median speedup 2.7790x, latency reduction 64.02%. Historical fused median 15185.5 us at ceac42f; improvement 49.5 us (0.33%), no meaningful incremental performance gain established. Do not attribute cost to construction or lack of SIMD without evidence. Commit 5ba9f73 adds diagnostic bench/inspect_pipeline.sh, storing generated C, both native binaries, stdout and disassembly under target/pipeline-inspect. Requires local objdump. Script not run in assistant environment. Next: inspect actual hot loop and isolate construction cost; consider branchless safe predication or producer virtualization only after reviewing evidence. No default promotion; allocation semantics unresolved.
