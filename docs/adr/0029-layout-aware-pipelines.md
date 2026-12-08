# ADR 0029: Layout-aware local pipelines

Experimental first phase of narrow physical storage research. Extend
existing local array representation whitelist only to direct source
occurrences of proven map/filter/reduce chains. Count each exact HIR
source occurrence once; every other use must remain an existing supported
indexed read. No function argument, alias, return, escaping closure,
arbitrary each operation, or mutation beyond existing whitelist.
Preserve global conservative rejection of calls/inline expressions in
this first phase. Do not use this as interprocedural escape analysis.

Extend inserted-value bounds to checked add/sub/mul of independently
bounded subexpressions, retaining original evaluation and failure order.
Positive literal modulo bounds describe successful results only, not
totality of its operand. Physical narrowing must never remove checks.

For eligible direct local pipeline sources, both materialized fallback
(first stage only) and fused scalar loop must load through the physical
element C type and widen to logical i64. All materialized stage outputs
retain ordinary i64 layout. Do not enable existing i64 SIMD helpers for
narrow sources. Other consumers and ABI unchanged. Existing local
narrowing policy applies; new pipeline layout extension is controlled
by a separate emitter option, default off. Compare against full-width
storage with symbolic mode both off and on.

This phase deliberately separates layout correctness from SIMD kernel
work. Direct narrow vector loads and interprocedural specialization
require later specifications. Test aliases, calls, unsupported consumers,
signed storage, overflow behavior, indexed reads, repeated reductions,
and materialized/fused parity. Benchmark local pipelines independently;
do not claim performance for the prior cross-function benchmark.

### Layout validation failure and corrective checkpoint

User gate at c3c99db stopped at stage 5 after 22s; native 530 and sanitized 528 checks passed, compiler warnings and Clippy passed, GCC integration 25/26 passed including the new layout reference test. Existing golden lambdas.fc failed in both debug/release with discarded-qualifiers in generated C, six assertions from the same root cause. Layout-aware each_from_layout emitted `const {physical} *`, which incorrectly qualifies the pointee when physical is a pointer-valued element. 97cbe47 changes this to `{physical} const *`, preserving element type while making the slot read-only. No suppression or changed expectations. Benchmark did not execute. Re-run full gate and layout benchmark; do not graduate or add direct narrow SIMD until validated. Fix not locally compiled here.

### Local layout validation checkpoint

User gate at a9c66b77cc85286c1fd27701004adb14d03e4312 passed all 10 stages in 44s: native 530, sanitized 528, GCC/Clang integration 26 each, unit suites 12/3/8. Growth arrays 1.9–2.6x, maps 3.2–4.8x, strings 3.0–3.1x. Pointer qualifier correction validated. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 alternating runs, symbolic on, SIMD off. Both modes output 2700289920. Layout off min/median/max us 103234/106575/117410; on 106131/108641.5/110977. Median latency increase 1.939%; overlapping distributions, no significant performance claim. User-local samples target/layout-bench/run.lzmUhMe7. Includes construction/startup. Expected i16 payload 8 MB vs i64 32 MB, not measured RSS or independently inspected benchmark descriptor. Next inspect generated layout and implement direct narrow loads with independent arithmetic proof. No default promotion.
