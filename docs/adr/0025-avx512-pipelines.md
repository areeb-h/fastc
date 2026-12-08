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

### AVX-512 gate and Rust comparison results

User full gate at 3cb94f471dd8bcb6078571be266265bf1d0f9be2 passed 10/10 in 38s, native 530/530, sanitizer 528/528, GCC/Clang golden 25/25 each, unit suites 10/3/8; arrays 2.3–2.4x, maps 3.0–4.8x, strings 3.1–3.2x growth. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 alternating runs, matched AVX2 vs AVX-512 min/median/max us 20419/21266.5/24575 vs 18459/19147.5/24301, ratio 1.11067x, latency reduction 9.9640%. Both output 2700289920. Samples user-local target/max-simd-bench/run.pYLaDgOi. Actual ZMM hot-loop and dispatch call site not yet inspected.

Rust comparison at a3eed7a and 3cb94f4, rustc 1.100.0 (0ef1bc386059596dada8fb65b50425aab2ea637a, 2026-11-09), LLVM 23.1.5 as reported by user's toolchain. 30 rotated/reversed runs per configuration, all oracle-correct. Order: Fastc scalar, Fastc AVX2, Rust iterator, Rust iterator checked, Rust native, Rust native checked, Rust native loop checked. First run min/median/max us: 107676/109324.5/117330; 20441/21350/35953; 96072/98368.5/108242; 83023/84630.5/92966; 25989/27950.5/31057; 81124/83441.5/92500; 81036/83392.5/86549. Samples target/simd-rust/run.QzJUepJb. Second run: 105166/109111/115843; 20494/21293/27630; 95771/98217/101001; 81751/84361.5/88536; 27210/28721/33202; 81372/84015.5/90030; 80745/83705/85527. Samples target/simd-rust/run.WEkfiWT2. Second matched AVX2 speedup vs native unchecked 1.34885x and native checked 3.94569x; scalar vs AVX2 5.12427x. AVX-512 vs Rust ratios would be cross-session, not matched. Includes allocation/construction and startup; native Rust may use wider ISA, unchecked release semantics differ, allocation behavior differs, actual executed work and Rust instruction mix unverified. No universal language speed claim or default promotion. Next inspect max helper, dispatch call sites and Rust hot loops, then mask elimination and narrower lanes. Documentation only.

### AVX-512 native instruction verification

User-supplied disassembly of mode-1 at 3cb94f4, target/max-simd-bench/run.pYLaDgOi: fc_max_0 at 2db0, hot loop 2df0–2e44 advances eight i64 elements, vmovdqu64 loads ZMM, vpcmpleq/vpcmpnltq at 2e01/2e08 use k1 and merge masking, vmovdqa64{k1}{z} zeroes rejected lanes, vpsllq and masked vpaddq implement affine arithmetic, vpmullq{k1}{z} at 2e35 is native packed i64 multiplication, vpaddq at 2e3b accumulates eight lanes. Only loop-control conditional branch in hot loop. Horizontal reduction 2e46–2e89 uses packed extracts/adds, followed by vzeroupper/ret. AVX2 helper also present. Together with prior full gate and 1.11067x matched gain, confirms initial AVX-512 implementation on tested host. Dispatch call site and unsupported CPU fallback not independently inspected. Notable opportunity: repeated masked affine add at 2e1c and 2e2f; total filter predicates need not sanitize inactive operands, and maps may omit replacement only with a separate full-input proof. Next mask simplification experiment, independent accumulators, narrow lanes and graduation. No default change.
