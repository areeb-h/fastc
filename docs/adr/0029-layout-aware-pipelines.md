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
