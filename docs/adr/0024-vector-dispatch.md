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
