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

### Direct narrow portability validation

User gate at db1076dfd6d7f4da74114b05c79183de2707d6bf passed 10/10 in 45s; native 530/530, sanitized 528/528, GCC/Clang integration 26/26 each, compiler suites 12/3/8. Growth arrays 2.4–2.6x, maps 3.1–4.9x, strings 3.0–3.2x. WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 rotated runs, same local i16 workload, all output 2700289920. Original AVX512 min/median/max us 14725/15377/16164, tuned AVX512 14411/14771.5/15731, direct AVX2 14997/15495.5/16182. Tuned latency reduction 3.9377%, 605.5 us absolute; AVX2 latency relative to tuned 1.04901x. Peak RSS single-run KiB 9696/9688/9692. Samples and assembly user-local target/direct-tune-bench/run.3utP8uJP. Overlapping timing distributions; no established statistical significance. AVX2-only configuration tested on AVX512-capable host, not older physical hardware. Explicit widening and packed horizontal reduction assembly still to inspect. Next independent generated differential tests, exhaustive tails and proof rejection, resource-failure semantics ADR and per-pass graduation. Do not add more switches or promote current negative mixed precision experiment. No compiler/default changes in this checkpoint.

### Tuned direct narrow native verification

User-supplied disassembly at db1076d, target/direct-tune-bench/run.3utP8uJP: tuned AVX-512 fc_direct_0 hot loop 2aa8–2ae3 uses a single memory-source vpmovsxwd into ZMM (16 signed i16 to i32 lanes), 32-byte pointer advance, packed comparisons with k1, vpslld/vpaddd/vpmulld and packed accumulation. The earlier split widening sequence (vmovdqu16, two vpmovsxwd, extract, insert) is replaced by one instruction. Horizontal reduction 2ae5–2b22 uses four shuffle/add stages (vshufi32x4/vpshufd and vpaddd), then one vmovd and sign extension; no individual scalar lane extraction. AVX2-only mode fc_direct_avx2_3384 loop 2a50–2a8a uses memory-source vpmovsxwd into YMM, 16-byte advance, vpcmpgtd/vpand/vpslld/vpaddd, and packed reduction 2a8c–2ab1 via vperm2i128/vpshufd/vpaddd. Confirms both intended native kernels on tested GCC x86-64 host. Prior gate 10/10 and matched timing 15.377/14.7715/15.4955 ms original AVX512/tuned AVX512/AVX2; modest overlapping timing results, not statistical significance. AVX2-only flag configuration is not a test on older physical hardware. Unsupported CPU and ARM remain untested. Initial x86 SIMD milestone complete; prioritize independent reference and differential testing, resource failure semantics and staged default graduation. No compiler or default changes.
