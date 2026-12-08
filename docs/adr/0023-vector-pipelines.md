# ADR 0023: Explicit vector pipelines

Status: experimental. Predication at 37304a3 passed all gate stages but
GCC 13.3 generated effectively identical scalar hot loops in both modes:
main 1678–1699 (i32), 16d0–16f5 (i64), 171c–1758 (checked).
Packed instructions elsewhere did not belong to those loops. Median
109056.5 vs 109011.5 us is a null result.

Introduce FASTC_SIMD=1 (default off, requires symbolic mode). Use GNU C
128-bit signed i64 vector extensions on x86-64 with SSE2 or AArch64 with
NEON, with compile-time scalar fallback elsewhere. No host-specific
ISA flags or runtime feature detection needed for these baseline ISAs.
Initially physical i64 arrays only, inside existing nonnegative bounded
native accumulation arms. Vector expression whitelist: integer literals,
lambda parameter, add/subtract/multiply, bitwise operations; predicates:
integer comparisons, boolean literals, not/and/or. No divide/modulo,
calls, captures or unproven expressions. Reuse existing totality proof
and active mask with safe input lower endpoint for inactive lanes.
Use memcpy for unaligned vector loads (no pointer alias/alignment
assumption). Full batches of two only; scalar tail starts at consumed
count. Independent nonnegative lane sums and final horizontal sum
are bounded by the same existing whole-reduction proof. Seed once.
No changes to ordered checked reduction, ownership, or mathematical
summary paths. Vector syntax alone is not proof of packed instructions:
inspect hot loop and measure off/on, retaining raw samples.
