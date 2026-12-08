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
