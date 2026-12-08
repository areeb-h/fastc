# ADR 0025: AVX-512 pipelines

Experimental; FASTC_SIMD_MAX=1 enables 512-bit helpers only alongside
FASTC_SYMBOLIC=1, FASTC_SIMD=1 and FASTC_SIMD_WIDE=1. Default off.
Use the same expression whitelist, stage interval proofs, safe inactive
operands and nonnegative whole-reduction count bound as ADR 0024.
Generate eight i64 lanes in a private noinline target("avx512f,avx512dq")
function with scalar pointer/length ABI. Require both features via
__builtin_cpu_supports before entering the helper. Compiler runtime
accounts for OS vector-state support; no global ISA flags.
Consume complete groups of eight, then AVX2 groups of four, then
baseline pairs and scalar tail. Each helper returns only its consumed
contributions; seed added once by caller. No unchecked reassociation
outside the existing proof. Target guard must exclude non-x86 builds.
Benchmark against matched AVX2, not historical results. Inspect ZMM
instructions, packed masks and actual call site; wider is not assumed
faster due to bandwidth and frequency effects. Retain AVX2 fallback.
Test lengths 0–33, including all tail residues and extreme rejected
inputs, debug/release, GCC/Clang. No default promotion yet; see
optimization-roadmap.md for graduation criteria.
