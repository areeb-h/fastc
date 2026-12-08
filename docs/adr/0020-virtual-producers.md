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
