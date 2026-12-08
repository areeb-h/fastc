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

### Independent accumulator implementation checkpoint

349ddbe specifies two independent wide vector accumulators under the existing nonnegative whole-sum proof. 0707133 extracts shared batch rendering and adds a two-batch loop in AVX2/AVX-512 helpers, separate live masks and accumulators, merge followed by complete-vector remainder; baseline SSE2/NEON and scalar tails unchanged. Index guards use n-j >= batch size. 15ad9da adds FASTC_SIMD_UNROLL default off with invalid-value rejection. 734a0b3 adds four unrolled configurations (both wide widths and both mask settings) to the independent 34-length, two-pipeline oracle, debug/release; existing modes explicitly disable unrolling. 7f39210 adds bench/simd_unroll.sh comparing unroll off/on with symbolic, SIMD widths and mask elision enabled, predication disabled; prior benchmark scripts pin unroll off. No compiler build or timing performed here. Next local gate, BENCH_RUNS=30 bash bench/simd_unroll.sh, inspect helper for independent accumulators and spills. Mask elision assembly comparison still pending; 1.33% observed gain not statistically established. Narrow lanes and graduation remain planned. No changed defaults or relaxed semantics.
