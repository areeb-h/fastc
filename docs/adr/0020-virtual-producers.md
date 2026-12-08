# ADR 0020: Virtual range producers

Status: experimental, opt-in under FC_SYMBOLIC.

Full gate at 9b6283c passed: 530 native and 528 sanitizer runtime checks,
19 GCC and 19 Clang golden tests, including 4200 signed-period oracle
cases. Growth arrays 2.2–2.7x, maps 3.1–4.4x, strings 3.0–3.2x.

Recognize the same exclusive three-statement array producer/consumer
region as ADR 0019, but allow an arbitrary total integer expression of
the induction variable. Initial range is zero-based exclusive, end is
a literal or immutable local. Prove producer totality over [0, MAX-1]
for dynamic lengths, or a tighter literal-length interval. Reuse the
existing interval arithmetic whitelist; reject calls, captured locals,
unsafe arithmetic and all references to the array outside the region.
The consumer must be a direct print or return of an existing eligible
integer pipeline reduction. Periodic folding has priority.

Emit a single scalar range loop under FC_SYMBOLIC, evaluating the
producer, stages and original checked reducer in source order. Since
all producer and stage expressions are total, only reduction arithmetic
can fail; preserve its source location. No speculative computation of
rejected filter values. Retain ordinary array ownership slot and original
materialized fallback under #else. Successful branch owns no collections.
Time O(n), auxiliary space O(1); no claim of sublinear execution or SIMD.
Allocation-exhaustion equivalence remains unresolved. No default promotion.

### Virtual range implementation checkpoint

Full gate at 9b6283c passed: 530 native / 528 sanitized checks, 19 GCC and 19 Clang golden tests, including 4200 signed periodic mathematical oracle cases, strict compiler and benchmark checks. Growth arrays 2.2–2.7x, maps 3.1–4.4x, strings 3.0–3.2x. ADR 0020 bba31ed specifies exclusive virtual range regions. 903ee23 adds region recognition after periodic optimization, proves producer totality with shared interval arithmetic over the exclusive induction domain, requires existing pipeline eligibility, and rejects external array references. 6e4e2b2 shares per-element lowering. 7623d97 emits a single checked reduction loop with nullable original-scope array slot and materialized fallback, installs and restores the induction interval only for producer lowering, and preserves consumer diagnostic location and normal print/return cleanup. ac26ed7 adds independent reference tests for 120 dynamic lengths, negative length, literal-bound squares, escape rejection, reduction overflow and producer overflow rejection with exact diagnostic comparison. New changes await full gate. No timing or SIMD claim yet. Existing pipeline proofs still start at full i64 rather than using producer output facts; dynamic producer arithmetic is limited by the full nonnegative induction domain. No default promotion; resource exhaustion equivalence unresolved. Next: gate, then nonperiodic benchmark and producer-derived interval propagation.

### Validated baseline and next proof extension

Gate at db4680b passed all ten stages in 26 seconds: 530 native and 528 sanitizer checks, 21 GCC and 21 Clang golden tests. Growth arrays 2.2–2.8x, maps 3.2–4.9x, strings 3.1–3.2x. Modernized gate output verified on user terminal. Next extend virtual region plan with induction and producer-output intervals and an optional exclusive-length guard. Search for the largest safe induction interval using monotone interval proof success (conservative, not exact). For dynamic lengths, require producer and all stages total over that interval; guard before any virtual computation. For literal lengths prove directly. If no positive safe bound, retain original. Use producer-output interval as initial pipeline fact, not full signed range. Nonnegative reduction count proofs select native i32 or i64 accumulators, with original ordered checked addition when count exceeds proof. Preserve source line and ownership on both branches. Periodic plans retain priority. Polynomial and SIMD work require independent evidence and separate ADRs; not implemented in this checkpoint.

### Guarded virtual producers checkpoint

User gate at db4680b passed 10/10 stages in 26s, native 530/530, sanitized 528/528, GCC/Clang golden 21 each. Growth arrays 2.2–2.8x, maps 3.2–4.9x, strings 3.1–3.2x. Gate presentation verified on local terminal. 417155b specifies the next proof extension. 54e470a carries induction/source intervals and optional maximum count in VirtualRange, reuses the pipeline proof with independently established producer interval, and searches for a sound guarded interval when full-domain proof fails. Search is heuristic; proof success need not be monotonic because contradictory filter bounds can reject otherwise safe empty domains. Every selected interval is explicitly proven. b191192 emits guard and original fallback. 4aed879 selects bounded native i32/i64 accumulation or ordered checked accumulation using existing nonnegative count proofs. 2207b6d extends regression tests with guarded square producer, expected exclusive bound 3037000500, source-derived mapper safety, native width selection, and earlier producer-overflow fallback. All new code awaits gate; no timing or assembly claim. Existing symbolic opt-in and allocation-exhaustion caveat remain. Polynomial closed forms and SIMD are separate future research steps; do not claim them implemented. Next full gate, then nonperiodic benchmark and independent polynomial proof.
