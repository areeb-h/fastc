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
