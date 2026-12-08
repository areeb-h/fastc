# ADR 0024: Runtime-dispatched wider vectors

Experimental; existing FASTC_SIMD=1 enables baseline vectors. A separate
FASTC_SIMD_WIDE=1 enables AVX2 dispatch within that mode. Default off.
Retain baseline SSE2/NEON and scalar tails. On GNU-compatible x86-64
compilers, emit private target("avx2") functions taking only scalar ABI
arguments (pointer and length); no vector crosses the dispatch boundary.
Select with __builtin_cpu_supports("avx2"), including OS vector-state
support supplied by compiler runtime. No global -mavx2 or -march=native.
Unsupported platforms compile out the wider helper and dispatch.
Use four i64 lanes, full batches only, memcpy loads, existing stage
totality proof and safe inactive lane values. Horizontal sum is safe
because each contribution is nonnegative and the caller's count proof
bounds the entire sum including seed. Return sum of complete batches;
caller adds seed once and handles remainder with baseline vector/scalar
path. AVX2 supports packed signed i64 comparisons; general i64 multiply
may still need multiple instructions. No claim of AVX-512 support.
Avoid duplicate helpers for i32/i64 arms when practical. Compare
baseline and wide modes on identical data, verify actual packed
comparisons and arithmetic in the helper, and check CPU fallback.
No default promotion or changed semantics.

### Wider vector implementation checkpoint

3b685c7 specifies CPU-dispatched AVX2. 9d6ee2e generalizes vector expression rendering to 2/4 lanes and emits private noinline target("avx2") helpers with scalar ABI, complete four-element batches and __builtin_cpu_supports("avx2") dispatch. bc5592c guards helpers with symbolic mode and handles unused definitions. 7076597 adds FASTC_SIMD_WIDE flag, default off, documented, invalid nonempty settings rejected. 8b24545 extends existing oracle tests to eight flag configurations, including wide with symbolic disabled, odd/even lengths, extreme rejected values and invalid setting. bench/simd_wide.sh compares baseline SIMD and AVX2 with symbolic enabled and predication disabled, checks independent oracle, retains timing samples and disassembly. Baseline 98734e9 full gate passed and SSE2 instructions verified, 1.5305x end-to-end speedup over scalar. New wider implementation awaits local gate, native assembly inspection and performance measurement; CPU fallback on non-AVX2 hardware and ARM execution not yet empirically validated. General multiplication may be synthesized, horizontal sum remains scalar or compiler-selected, helpers currently duplicated per native width arm. No default promotion. Next: gate and BENCH_RUNS=30 bash bench/simd_wide.sh.

### AVX2 validation and benchmark checkpoint

User gate at 88521b7aa218b584c0e899b06c5f23227021208a passed all 10 stages in 33s: native 530, sanitized 528, GCC and Clang golden 25 each, unit suites 10/3/8, strict build, Clippy, hygiene, benchmark builds and formatting. Growth arrays 2.2–2.8x, maps 3.1–4.9x, strings 3.0–3.1x. WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 alternating runs per mode, symbolic and baseline SIMD on, predication off. Output 2700289920 in both modes matches independent oracle. Wide off min/median/max 69437/71334/76534 us; wide on 20577/21774.5/28687 us; median ratio 3.27603x, latency reduction 69.4753%. Historical scalar median 108357.5 us at 98734e9 gives approximately 4.976x across sessions, not a matched three-way comparison. Includes startup and construction. CPU flags show AVX2 and AVX512F/DQ/BW/VL among others. Samples and disassembly user-local target/wide-simd-bench/run.3vVrrwPr. Packed comparisons and actual dispatch still require hot-helper assembly verification; unsupported-CPU fallback and ARM native execution remain untested. No defaults changed. AVX-512 is feasible for a controlled experiment on this host, but not assumed faster. Next inspect wide helper and dispatch; then prioritize mask simplification, accumulators and measured wider-vector extensions under existing safety proofs.

### AVX2 native instruction verification

User-supplied disassembly of 88521b7 mode-1, target/wide-simd-bench/run.3vVrrwPr: fc_wide_0 at 2d50; hot loop 2d78–2dc5 loads 32 bytes with vmovdqu, advances index by four, uses vpcmpgtq at 2d81/2d86/2da2 for signed comparisons, vpand and vpblendvb for masks and safe operands, vpsllq/vpaddq for affine transforms, vpaddq at 2dbe for packed accumulation. Only loop-control conditional branch in hot loop. Horizontal reduction uses vpsrldq, vextracti128 and vpaddq at 2dc7–2ddf, then vmovq/vzeroupper/ret. Confirms generated AVX2 kernel with packed comparisons and no per-element scalar comparisons. Together with prior gate, matching output and 3.276x measured gain over SSE2, validates AVX2 on tested x86-64 GCC host. Dispatch call-site disassembly and non-AVX2 hardware fallback not independently inspected; do not claim cross-platform validation. Next AVX-512 controlled comparison, mask elimination and independent accumulators; all remain experimental pending graduation. Documentation only.
