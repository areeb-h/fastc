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
