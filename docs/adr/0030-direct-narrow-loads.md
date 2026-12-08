# ADR 0030: Direct narrow loads

Experimental, under existing FASTC_PIPELINE_LAYOUT and symbolic/SIMD/wide/max
settings. No new flag: disabling SIMD gives the narrow scalar reference.
Do not require FASTC_SIMD_NARROW (the slower mixed precision experiment).

Initially support signed/unsigned 8- and 16-bit physical local arrays.
Prove all integer subexpressions fit i32 for the entire physical type
domain, ignoring filter refinement. Filters are total; rejected lanes
remain rejected by ANDing live masks. All lanes can execute maps without
substitution because the full physical interval is independently proven.
Reject unsupported operations and any failed proof. Only enter in the
existing bounded nonnegative i32 accumulation arm. Use exact signed or
unsigned widening from sixteen stored values to sixteen signed i32
lanes, memcpy loads, private scalar ABI AVX512F/DQ/BW target helper and
runtime feature guard. Complete batches only; scalar tail and materialized
fallback retain physical layout. Widen horizontal sum to i64; seed once.
No i64 helper may read a narrow array. No changes to public ABI or
defaults. i32/u32 physical storage support deferred.

Test all four eligible layouts, signed boundaries, tail lengths, rejected
lanes and wide intermediate rejection. Compare narrow scalar, narrow SIMD
and full-width SIMD on identical local workload; record descriptor,
assembly, timings and memory separately. User explain-c at a9c66b7
confirmed i16 allocation, checked writes and correct scalar/materialized
loads for pipeline_layout.fc (8 MB logical payload vs 32 MB).

### Direct narrow storage SIMD implementation checkpoint

User explain-c at a9c66b7 confirms fc_arr_new(&fc_t_i16,0), checked int16_t pushes, widened int16_t reads in all scalar arms and first materialized stage, subsequent stages fc_t_int. Four million stored elements imply 8 MB raw payload versus 32 MB for i64 (not peak RSS). 7ef4734 specifies direct narrow loads; 85ad16c extracts reusable narrow expression proof and checks every stage against the entire physical type domain, ignoring filter narrowing. cceebc4 emits scalar-ABI AVX512F/DQ/BW helpers, exact signed/unsigned 8/16-bit widening to sixteen i32 lanes, total maps and permanent live mask, widened horizontal sum. 5dd1afa dispatches only in existing bounded i32 arm; scalar tails and materialized fallback retain physical layout. Existing flags control this path; slower mixed precision flag not required. d891ee1 expands oracle lengths to 35 and scalar parity, all six descriptors retained, direct kernels eligible only for four 8/16-bit types. 6343268/4956bc6 add bench/pipeline_direct.sh with three matched modes: full-width SIMD, narrow scalar, narrow SIMD; rotated runs, independent output, assembly, optional one-run peak RSS. No compilation or measurement performed here. Next gate and BENCH_RUNS=30 bash bench/pipeline_direct.sh. Dedicated proof rejection tests and complete tail matrix still outstanding. Direct helper currently single accumulator, no AVX2/ARM narrow implementation, and i32/u32 physical layouts use scalar fallback. No defaults changed.

### Direct narrow storage SIMD validation

User gate at 5b58aeca4acc9d49f7fe390ed7797fc9888c73df passed 10/10 stages in 47s: runtime 530/530, sanitizer 528/528, GCC/Clang integration 26/26 each, compiler suites 12/3/8. Growth arrays 2.0–2.3x, maps 3.2–4.8x, strings 3.1x. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 rotated runs per mode, same local workload, independent oracle 2700289920. Full-width SIMD min/median/max us 17216/18700/25449, narrow scalar 103457/109566/112571, direct narrow SIMD 14074/15028.5/16001. Direct vs full-width median ratio 1.24430x, latency reduction 19.6337%; direct vs narrow scalar 7.29055x. Direct maximum below full-width minimum in observed samples. Separate single-run peak RSS KiB 34272/9672/9692 respectively, direct vs full-width reduction 71.7204%. User-local raw timing and assembly target/direct-simd-bench/run.CgnvOZHB. Includes construction/startup; RSS is whole-process, not array-only. Current local i16 workload differs in function structure from earlier cross-function Rust comparison, so no matched Rust claim. Direct helper packed widening and dword instructions still require inspection. Dedicated proof rejection, complete tails, unsupported CPU fallback and ARM execution outstanding. Next native verification and narrow AVX2 portability, then graduation. No production/default changes in this checkpoint.

### Direct narrow SIMD native verification

User disassembly of 5b58aec mode-2 at target/direct-simd-bench/run.CgnvOZHB confirms fc_direct_0 hot loop 2a58–2aaa, advancing 32 bytes per iteration for sixteen signed i16 elements. vmovdqu16, two vpmovsxwd, vextracti128 and vinserti64x4 form sixteen i32 lanes; vpcmpled/vpcmpnltd refine k1, vpslld/vpaddd implement affine arithmetic, vpmulld{k1}{z} masks rejected elements, vpaddd accumulates. Only loop-control branch. GCC uses split widening rather than a single ZMM widening load, and scalar lane extraction/sign extension/addition in horizontal reduction starting 2aac. Next evaluate explicit widening intrinsics and packed horizontal reduction under existing whole-sum proof, plus narrow AVX2 fallback. Horizontal i32 subset sums are safe only under current nonnegative bounded i32 arm. No new performance claim, defaults unchanged. Full gate and matched timing/RSS evidence already recorded. Unsupported CPU fallback and ARM execution remain untested.
