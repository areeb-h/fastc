# ADR 0027: Independent vector accumulators

Experimental FASTC_SIMD_UNROLL=1, default off. Applies to target-specific
AVX2 and AVX-512 helpers only. Reuse identical vector stage lowering for
two independent vector batches per iteration. Each batch has its own
live mask and safe operands. Accumulate into two independent registers,
then merge lane-wise. Handle any remaining complete vector with the
original single-batch loop; scalar and narrower-width tails unchanged.
Use n-j >= 2*lanes to avoid overflowing index arithmetic.

Safety: caller already proves seed >= 0 and all accepted contributions
nonnegative, with total bounded by chosen signed width. Every subset
sum, including merged lanes and horizontal sum, is bounded by that
same total. No seed in helper; caller adds it once. No changed failure
ordering, allocation or dispatch semantics.

Measure independently with mask elision enabled in both modes. Compare
assembly for independent accumulators, register spills and loop body
size. More unrolling is not automatically faster; reject regressions.
Test exact boundaries, every tail residue, extreme rejected inputs,
signed intermediate maps and both mask settings. Keep baseline helper
when switch disabled; do not require extra CPU features. Default
graduation is tracked separately in optimization-roadmap.md.
