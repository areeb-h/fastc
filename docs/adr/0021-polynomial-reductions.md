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
