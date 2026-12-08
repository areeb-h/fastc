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

### Independent accumulator gate and benchmark checkpoint

User gate at 06fed975628acebead37813c2b203af9bb48890a passed 10/10 stages in 48s; native 530/530, sanitizer 528/528, GCC and Clang golden 25/25 each, unit suites 10/3/8. Growth arrays 2.0–2.2x, maps 3.3–5.5x, strings 3.1–3.2x. WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 alternating runs with symbolic, all vector widths and mask elision enabled, predication disabled. Both modes produced independent oracle 2700289920. Unroll off min/median/max us 17844/19074/27931; on 17949/18655/20147. Median ratio 1.02246x, latency reduction 2.1967%, 419 us absolute. Timing ranges overlap; no statistically established effect. Includes startup/construction; user-local samples and disassembly target/unroll-simd-bench/run.0dlLUwFh. Independent accumulator registers and spill behavior still require assembly inspection. Mask elision assembly also outstanding. Next proof-driven narrow lanes and physical storage research, followed by graduation criteria. No default change. Documentation only.

### Mask and independent accumulator native verification

User-supplied disassembly at 06fed97, target/unroll-simd-bench/run.0dlLUwFh. Both modes enable mask elision. Mode 0 AVX-512 hot loop 2dc0–2e01 advances 64 bytes, computes one affine add at 2de5 (previous 3cb94f4 masked implementation had repeated adds at 2e1c/2e2f); second filter and masked multiplication 2deb/2df2. AVX2 helper 2e88–2ec8 likewise uses one affine add and no vpblendvb in its hot loop. This is cross-revision assembly evidence, not a matched mask-off/on disassembly comparison. Mode 1 AVX-512 loop 2dd8–2e54 loads two batches at 2dd8/2e10, advances 128 bytes, updates independent zmm1 and zmm6 at 2e25/2e4b, merges at 2e5d, and retains complete-vector remainder 2ec0–2f01. No stack spills visible in supplied AVX-512 hot loop. Confirms intended instruction structure; modest 2.20% unroll and 1.33% mask median gains remain statistically unestablished. AVX2 unrolled helper not supplied. Next proof-driven 32-bit lanes and physical storage, then graduation. No compiler/default changes in this checkpoint.
