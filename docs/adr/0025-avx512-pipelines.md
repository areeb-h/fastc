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

### AVX-512 implementation checkpoint

0d61f16 specifies eight-lane AVX-512F/DQ dispatch; 7be2965 generalizes target helper generation to 4/8 lanes, processes complete nonoverlapping prefixes in descending width, then existing baseline and scalar tail. Runtime feature checks require both AVX512F and DQ; no vector ABI crosses target boundary. f706fc4 adds FASTC_SIMD_MAX default off with strict invalid setting handling. 8b17493 extends 34-length independent oracle to 12 flag configurations, including disabled parents and all tail residues, debug/release. bb1987b adds bench/simd_max.sh with matched AVX2/AVX-512 runs, independent output 2700289920, retained disassembly. Earlier isolated benchmark scripts now explicitly disable newer flags. New implementation not compiled or measured here; user local full gate and BENCH_RUNS=30 bash bench/simd_max.sh required. Rust comparison remains committed but unmeasured; run bench/simd_rust.sh for seven matched configurations. AVX-512 may not improve bandwidth-limited workloads; mask lowering, accumulator unrolling, narrower lanes and helper deduplication remain pending. No defaults changed.
