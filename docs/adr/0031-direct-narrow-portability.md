# ADR 0031: Direct narrow portability and instruction selection

Retain ADR 0030's physical-domain and bounded i32 accumulation proofs.
Generate private AVX2 eight-lane helpers for all four 8/16-bit storage
types. AVX-512 sixteen-lane helper remains preferred when enabled and
supported; AVX2 consumes complete remaining groups, scalar handles tail.
Use explicit x86 widening intrinsics with memcpy into the exact input
width, no alignment or out-of-bounds assumptions. For AVX2 byte loads
read exactly eight bytes into a zero-initialized 128-bit input. Horizontal
reduction uses packed shuffle/add tree, safe because all accepted
contributions are nonnegative and the caller bounds the whole sum to
INT32_MAX including seed. Existing SIMD flags control widths.
Keep a separate FASTC_SIMD_DIRECT_TUNE experiment switch for explicit
widening and packed horizontal reduction in AVX-512, default off, to
compare against the validated old kernel. AVX2 uses the tuned lowering
from inception. No global ISA flags or vector ABI across dispatch.
Require runtime AVX2 or AVX512F/DQ/BW as appropriate.
Test all eligible layouts, lengths, scalar fallback and both tuning
settings. Compare identical local workload with AVX-512 tuning off/on
and AVX2. Verify packed widening, reductions and measured performance.
No default promotion.

### Direct narrow portability checkpoint

4a164d3 specifies direct AVX2 and tuned AVX-512; 3763b0b implements 8/16 lane helpers, exact-sized memcpy into intrinsic input, signed/unsigned widening, packed shuffle/add horizontal reduction, descending width dispatch and scalar tail. 1559b8f adds FASTC_SIMD_DIRECT_TUNE default off; bd28fe2/1e85e2f isolate flag and exercise AVX2-only and tuned AVX-512 configurations on existing layout oracle. 8251556 adds bench/pipeline_direct_tune.sh comparing original AVX-512, tuned AVX-512 and direct AVX2 with identical narrow storage; earlier benchmarks pin tuning off and cross-function benchmarks pin layout off. No compilation or timing performed here. Next full gate and 30-run tune benchmark, inspect instructions and fallback. Full-domain proof and bounded i32 guard unchanged; no default promotion. Exhaustive tail/proof rejection tests, ARM and unsupported-CPU execution remain outstanding.
