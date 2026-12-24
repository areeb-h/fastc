# Optimization roadmap

Development is governed by the [foundational principles](principles.md).

Status as of 2026-12-09; AVX2 validation at 88521b7.
This is the actionable backlog; the [ledger](semantic-optimization-ledger.md)
records historical evidence. ADRs define semantics. Update this checklist
when work is implemented, measured, validated, or promoted; these are
distinct states.

## SIMD backlog

| Work | Status | Acceptance evidence |
|---|---|---|
| Baseline SSE2 packed arithmetic, two i64 lanes | Validated, opt-in | 98734e9 gate, 1.53053x benchmark, verified packed hot loop |
| Packed signed i64 comparisons | Validated on x86-64 GCC | Actual vpcmpgtq/equivalent packed instructions in eligible hot loop |
| 256-bit four-lane execution | Validated (3.276x), packed hot loop | GCC/Clang gate, independent oracle, matched baseline timing, assembly |
| CPU feature detection | Implemented; gate passed on AVX2 host | AVX2 dispatch engagement and non-AVX2 fallback test |
| Portable scalar/baseline fallback | Implemented; wider dispatch unverified | Disable wide mode, test CPU without AVX2 and non-x86 builds |
| Multiple independent vector accumulators | Correctness and assembly validated; modest measured gain | Lane-subset overflow proof, odd lengths, throughput benchmark |
| Proof-driven 32-bit vector lanes | Mixed precision correctness validated; performance regression, do not promote | Prove all intermediate values fit, exact input conversion or reject, widened/bounded sums; 4/8/16-lane experiments |
| Redundant mask elimination | Correctness and assembly validated; modest measured gain | Prove inactive lanes cannot raise or revive; compare code size and instruction mix |
| AVX-512 execution | Validated on tested x86-64 GCC host | Separate CPU/OS feature guard, 512-bit helper, frequency-sensitive comparison against AVX2 |
| ARM-specific optimization | Planned | AArch64 NEON native execution and correctness, benchmark; SVE research only if justified |
| Virtual-range SIMD | Planned | Independent induction/producer bounds, exact tail and guard fallback |
| General vector expression coverage | Planned | Explicit totality proof for new operations; no speculative divide/modulo |
| Horizontal reduction and helper deduplication | Planned | Preserve seed once and whole-sum proof; measure instruction/code-size benefit |
| Narrow physical array vector loads | Validated on tested x86-64 GCC host | Validate signed/unsigned layout conversion and tail bounds |
| Isolated hot-loop measurements | Planned | Separate construction/startup, CPU time, RSS, page faults, repeatable inputs |

Relevant specifications: [ADR 0022](adr/0022-predicated-pipelines.md),
[ADR 0023](adr/0023-vector-pipelines.md), [ADR 0024](adr/0024-vector-dispatch.md).
Scalar predication is validated but had a null result (1.000413x); do not
promote solely because it exists.

## Graduation to default execution

Goal: ordinary release builds select eligible optimizations automatically.
Experimental flags remain test controls during research, not a permanent
developer requirement. Existing defaults are unchanged by this document.

- [x] Validate AVX2 gate, actual dispatch/instructions and performance on AVX2 host.
- [ ] Establish independent reference semantics and generated differential tests.
- [ ] Audit exact failure order, overflow, ownership, aliasing, and allocation
  exhaustion semantics; decide resource-failure policy in an ADR.
- [ ] Establish per-pass engagement/rejection tests and sabotage checks. Phase timings of check and emit exist (ADR 0095, `FASTC_TIMING_FILE`); measured priorities are in [research/meta-optimization.md](research/meta-optimization.md); position-independent C for reuse below the whole program is proposed in [ADR 0105](adr/0105-position-independent-code.md).
- [ ] Compare default candidate against explicit disabled/reference paths in
  GCC/Clang, debug/release, sanitizers and supported target architectures.
- [ ] Promote eligible fusion, virtual collections, periodic and polynomial
  summaries, pairwise substitution, baseline SIMD and AVX2 individually
  when justified; retain a reliable disable/reference mechanism.
- [ ] Document public optimization profiles and flag compatibility in an ADR.
- [ ] Fresh matched benchmark suite against C, Rust, Go and Helix; report
  distributions, CPU/allocator/ISA settings, memory and correctness.
- [ ] Keep optimization work alongside language hardening, modules, interop
  and real application exit criteria in [the language roadmap](roadmap.md).

No item is considered completed merely because code was committed.
Performance claims are workload-specific, and no universal faster-than-C
claim follows from the existing benchmarks.

### AVX2 validation and benchmark checkpoint

User gate at 88521b7aa218b584c0e899b06c5f23227021208a passed all 10 stages in 33s: native 530, sanitized 528, GCC and Clang golden 25 each, unit suites 10/3/8, strict build, Clippy, hygiene, benchmark builds and formatting. Growth arrays 2.2–2.8x, maps 3.1–4.9x, strings 3.0–3.1x. WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 alternating runs per mode, symbolic and baseline SIMD on, predication off. Output 2700289920 in both modes matches independent oracle. Wide off min/median/max 69437/71334/76534 us; wide on 20577/21774.5/28687 us; median ratio 3.27603x, latency reduction 69.4753%. Historical scalar median 108357.5 us at 98734e9 gives approximately 4.976x across sessions, not a matched three-way comparison. Includes startup and construction. CPU flags show AVX2 and AVX512F/DQ/BW/VL among others. Samples and disassembly user-local target/wide-simd-bench/run.3vVrrwPr. Packed comparisons and actual dispatch still require hot-helper assembly verification; unsupported-CPU fallback and ARM native execution remain untested. No defaults changed. AVX-512 is feasible for a controlled experiment on this host, but not assumed faster. Next inspect wide helper and dispatch; then prioritize mask simplification, accumulators and measured wider-vector extensions under existing safety proofs.

### AVX2 native instruction verification

User-supplied disassembly of 88521b7 mode-1, target/wide-simd-bench/run.3vVrrwPr: fc_wide_0 at 2d50; hot loop 2d78–2dc5 loads 32 bytes with vmovdqu, advances index by four, uses vpcmpgtq at 2d81/2d86/2da2 for signed comparisons, vpand and vpblendvb for masks and safe operands, vpsllq/vpaddq for affine transforms, vpaddq at 2dbe for packed accumulation. Only loop-control conditional branch in hot loop. Horizontal reduction uses vpsrldq, vextracti128 and vpaddq at 2dc7–2ddf, then vmovq/vzeroupper/ret. Confirms generated AVX2 kernel with packed comparisons and no per-element scalar comparisons. Together with prior gate, matching output and 3.276x measured gain over SSE2, validates AVX2 on tested x86-64 GCC host. Dispatch call-site disassembly and non-AVX2 hardware fallback not independently inspected; do not claim cross-platform validation. Next AVX-512 controlled comparison, mask elimination and independent accumulators; all remain experimental pending graduation. Documentation only.

### Matched Rust comparison before AVX-512

edbeae2 adds bench/pipeline_predicate.rs: safe Rust lazy iterators and explicit loop (cfg loop_baseline), identical i64 data, pseudorandom recurrence, four million elements, eight reductions and output. 6e2c60f adds bench/simd_rust.sh, comparing bounded scalar Fastc, AVX2 Fastc, Rust baseline/native iterators with and without overflow checks, and native checked loop. All seven validate independent oracle 2700289920, retain disassembly and timing samples, rotate/reverse execution order and record compiler versions. Rust native may exploit AVX-512 while Fastc currently uses AVX2: useful practical comparison, not strictly equal ISA. Checked variants are closer to Fastc semantics, but panic formatting/resource failure/allocator behavior differ. Includes startup and construction, Vec growth differs from Fastc, and compiler may eliminate or hoist repeated pure calls; inspect assembly before claiming equivalent executed work. No matched Rust measurements yet. Next BENCH_RUNS=30 bash bench/simd_rust.sh, then AVX-512 experiment and explicit hand-vectorized Rust comparison if useful. Existing optimization defaults unchanged.

### AVX-512 implementation checkpoint

0d61f16 specifies eight-lane AVX-512F/DQ dispatch; 7be2965 generalizes target helper generation to 4/8 lanes, processes complete nonoverlapping prefixes in descending width, then existing baseline and scalar tail. Runtime feature checks require both AVX512F and DQ; no vector ABI crosses target boundary. f706fc4 adds FASTC_SIMD_MAX default off with strict invalid setting handling. 8b17493 extends 34-length independent oracle to 12 flag configurations, including disabled parents and all tail residues, debug/release. bb1987b adds bench/simd_max.sh with matched AVX2/AVX-512 runs, independent output 2700289920, retained disassembly. Earlier isolated benchmark scripts now explicitly disable newer flags. New implementation not compiled or measured here; user local full gate and BENCH_RUNS=30 bash bench/simd_max.sh required. Rust comparison remains committed but unmeasured; run bench/simd_rust.sh for seven matched configurations. AVX-512 may not improve bandwidth-limited workloads; mask lowering, accumulator unrolling, narrower lanes and helper deduplication remain pending. No defaults changed.

### AVX-512 gate and Rust comparison results

User full gate at 3cb94f471dd8bcb6078571be266265bf1d0f9be2 passed 10/10 in 38s, native 530/530, sanitizer 528/528, GCC/Clang golden 25/25 each, unit suites 10/3/8; arrays 2.3–2.4x, maps 3.0–4.8x, strings 3.1–3.2x growth. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 alternating runs, matched AVX2 vs AVX-512 min/median/max us 20419/21266.5/24575 vs 18459/19147.5/24301, ratio 1.11067x, latency reduction 9.9640%. Both output 2700289920. Samples user-local target/max-simd-bench/run.pYLaDgOi. Actual ZMM hot-loop and dispatch call site not yet inspected.

Rust comparison at a3eed7a and 3cb94f4, rustc 1.100.0 (0ef1bc386059596dada8fb65b50425aab2ea637a, 2026-11-09), LLVM 23.1.5 as reported by user's toolchain. 30 rotated/reversed runs per configuration, all oracle-correct. Order: Fastc scalar, Fastc AVX2, Rust iterator, Rust iterator checked, Rust native, Rust native checked, Rust native loop checked. First run min/median/max us: 107676/109324.5/117330; 20441/21350/35953; 96072/98368.5/108242; 83023/84630.5/92966; 25989/27950.5/31057; 81124/83441.5/92500; 81036/83392.5/86549. Samples target/simd-rust/run.QzJUepJb. Second run: 105166/109111/115843; 20494/21293/27630; 95771/98217/101001; 81751/84361.5/88536; 27210/28721/33202; 81372/84015.5/90030; 80745/83705/85527. Samples target/simd-rust/run.WEkfiWT2. Second matched AVX2 speedup vs native unchecked 1.34885x and native checked 3.94569x; scalar vs AVX2 5.12427x. AVX-512 vs Rust ratios would be cross-session, not matched. Includes allocation/construction and startup; native Rust may use wider ISA, unchecked release semantics differ, allocation behavior differs, actual executed work and Rust instruction mix unverified. No universal language speed claim or default promotion. Next inspect max helper, dispatch call sites and Rust hot loops, then mask elimination and narrower lanes. Documentation only.

### AVX-512 native instruction verification

User-supplied disassembly of mode-1 at 3cb94f4, target/max-simd-bench/run.pYLaDgOi: fc_max_0 at 2db0, hot loop 2df0–2e44 advances eight i64 elements, vmovdqu64 loads ZMM, vpcmpleq/vpcmpnltq at 2e01/2e08 use k1 and merge masking, vmovdqa64{k1}{z} zeroes rejected lanes, vpsllq and masked vpaddq implement affine arithmetic, vpmullq{k1}{z} at 2e35 is native packed i64 multiplication, vpaddq at 2e3b accumulates eight lanes. Only loop-control conditional branch in hot loop. Horizontal reduction 2e46–2e89 uses packed extracts/adds, followed by vzeroupper/ret. AVX2 helper also present. Together with prior full gate and 1.11067x matched gain, confirms initial AVX-512 implementation on tested host. Dispatch call site and unsupported CPU fallback not independently inspected. Notable opportunity: repeated masked affine add at 2e1c and 2e2f; total filter predicates need not sanitize inactive operands, and maps may omit replacement only with a separate full-input proof. Next mask simplification experiment, independent accumulators, narrow lanes and graduation. No default change.

### Mask elision implementation checkpoint

ADR 0026 a3f8b11 defines separate physical-lane interval propagation and permanent active mask. 7be4392 adds vector_replacements in semantic.rs, starting FULL for physical i64 arrays; filters never narrow physical lanes, maps use map_bound over physical interval when possible, otherwise substitute stage.input.lo for inactive lanes and propagate the proven active output interval. 57b4d8a emits independent FC_SIMD_MASK branches only at stages whose substitutions can be elided, for two/four/eight lanes. Final live mask retained. c0f14a1 adds FASTC_SIMD_MASK default off and invalid-value rejection. 032c51d extends oracle to all three widths with mask elision; 91176b3 adds signed intermediate and later rejection pipeline, 34 lengths, extreme rejected inputs, independent Rust sums. 6d93edf adds bench/simd_mask.sh holding symbolic and all vector widths on, predication off; earlier benchmark scripts pin mask off. No compilation or benchmark execution here. Next local gate and BENCH_RUNS=30 bash bench/simd_mask.sh; inspect both hot loops for redundant masked affine addition elimination. Subsequent independent accumulators and narrow lanes remain planned. No default promotion or relaxed arithmetic semantics.

### Mask elision gate and benchmark checkpoint

User gate at 321c7eee9fb1576a5d42d2b5943e76a9939bea05 passed 10/10 stages in 43s; native 530/530, sanitizer 528/528, GCC/Clang golden 25/25 each, unit suites 10/3/8. Growth arrays 2.0–2.2x, maps 3.2–4.8x, strings 3.1x. GCC 13.3.0 on WSL2 Linux 6.18.58.1 x86_64, 30 alternating runs, symbolic and all vector widths enabled, predication disabled. Both modes produced independent oracle 2700289920. Mask off min/median/max us 18425/18982.5/24202; on 18043/18729.5/22110. Median ratio 1.01351x, reduction 1.3328%, 253 us absolute. Small observed improvement, not a statistically established effect; raw samples/disassembly user-local target/mask-simd-bench/run.LcsZhzFt. Includes construction/startup. Need inspect helper instruction differences, particularly repeated masked affine add; do not claim removed machine instructions yet. Next independent accumulators and narrow lanes. No default changes. Documentation only.

### Independent accumulator implementation checkpoint

349ddbe specifies two independent wide vector accumulators under the existing nonnegative whole-sum proof. 0707133 extracts shared batch rendering and adds a two-batch loop in AVX2/AVX-512 helpers, separate live masks and accumulators, merge followed by complete-vector remainder; baseline SSE2/NEON and scalar tails unchanged. Index guards use n-j >= batch size. 15ad9da adds FASTC_SIMD_UNROLL default off with invalid-value rejection. 734a0b3 adds four unrolled configurations (both wide widths and both mask settings) to the independent 34-length, two-pipeline oracle, debug/release; existing modes explicitly disable unrolling. 7f39210 adds bench/simd_unroll.sh comparing unroll off/on with symbolic, SIMD widths and mask elision enabled, predication disabled; prior benchmark scripts pin unroll off. No compiler build or timing performed here. Next local gate, BENCH_RUNS=30 bash bench/simd_unroll.sh, inspect helper for independent accumulators and spills. Mask elision assembly comparison still pending; 1.33% observed gain not statistically established. Narrow lanes and graduation remain planned. No changed defaults or relaxed semantics.

### Independent accumulator gate and benchmark checkpoint

User gate at 06fed975628acebead37813c2b203af9bb48890a passed 10/10 stages in 48s; native 530/530, sanitizer 528/528, GCC and Clang golden 25/25 each, unit suites 10/3/8. Growth arrays 2.0–2.2x, maps 3.3–5.5x, strings 3.1–3.2x. WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 alternating runs with symbolic, all vector widths and mask elision enabled, predication disabled. Both modes produced independent oracle 2700289920. Unroll off min/median/max us 17844/19074/27931; on 17949/18655/20147. Median ratio 1.02246x, latency reduction 2.1967%, 419 us absolute. Timing ranges overlap; no statistically established effect. Includes startup/construction; user-local samples and disassembly target/unroll-simd-bench/run.0dlLUwFh. Independent accumulator registers and spill behavior still require assembly inspection. Mask elision assembly also outstanding. Next proof-driven narrow lanes and physical storage research, followed by graduation criteria. No default change. Documentation only.

### Mask and independent accumulator native verification

User-supplied disassembly at 06fed97, target/unroll-simd-bench/run.0dlLUwFh. Both modes enable mask elision. Mode 0 AVX-512 hot loop 2dc0–2e01 advances 64 bytes, computes one affine add at 2de5 (previous 3cb94f4 masked implementation had repeated adds at 2e1c/2e2f); second filter and masked multiplication 2deb/2df2. AVX2 helper 2e88–2ec8 likewise uses one affine add and no vpblendvb in its hot loop. This is cross-revision assembly evidence, not a matched mask-off/on disassembly comparison. Mode 1 AVX-512 loop 2dd8–2e54 loads two batches at 2dd8/2e10, advances 128 bytes, updates independent zmm1 and zmm6 at 2e25/2e4b, merges at 2e5d, and retains complete-vector remainder 2ec0–2f01. No stack spills visible in supplied AVX-512 hot loop. Confirms intended instruction structure; modest 2.20% unroll and 1.33% mask median gains remain statistically unestablished. AVX2 unrolled helper not supplied. Next proof-driven 32-bit lanes and physical storage, then graduation. No compiler/default changes in this checkpoint.

### Mixed precision SIMD implementation checkpoint

239cf66 specifies a full-width filter prefix, exact inactive-lane replacement and conversion, sixteen i32 lanes under existing bounded i32 accumulation guard. 8bc4224 adds recursive narrow_vector_start proof of every integer literal/subexpression and stage input, not only final outputs; rejects wide intermediate arithmetic and unsupported maps. 47f2485 emits private AVX512F/DQ helpers loading two eight-lane i64 vectors, applying leading total filters, sanitizing before conversion, combining exact i32 halves and masks via compiler vector builtins, using mandatory safe substitutions for later stages and widening horizontal sum to i64. Consume full sixteen-element groups then existing vector and scalar tails. Only bounded i32 arm eligible, physical array remains i64. 678fcc3 adds FASTC_SIMD_NARROW default off; b3625f8 adds extreme rejected inputs that alias valid i32 values if truncated and mixed precision configurations to oracle. 924ba52 adds proof unit cases, including rejection of wide intermediate and comparison literal even if final result fits. e12754e adds bench/simd_narrow.sh; earlier scripts pin narrow off. No compilation or timing performed here. Next local gate and BENCH_RUNS=30 bash bench/simd_narrow.sh; inspect packed dword instructions and conversion costs. Narrow helper does not use unrolling or mask elision internally; those remain active on fallback. AVX2 narrow execution, narrow physical storage, virtual SIMD, and optimization graduation outstanding. No defaults changed.

### Mixed precision validation and negative performance result

User gate at 291485bc0a27be7dec877cefd9b3fd9112116924 passed 10/10 stages in 50s, native 530/530, sanitizer 528/528, GCC/Clang golden 25/25 each, compiler suites 11/3/8. Growth arrays 1.5–2.2x, maps 3.2–5.1x, strings 3.1–3.2x. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 alternating runs, all previous vector flags including mask/unroll enabled, predication disabled. Both modes matched independent oracle 2700289920. Narrow off min/median/max us 17507/18533/21944; on 20562/21254/24243. Median ratio 0.87198x; latency increase 14.6819%, 2721 us absolute. Negative observed result: do not graduate current mixed precision strategy. User-local samples and disassembly target/narrow-simd-bench/run.xOKixIUt. Includes construction/startup. Conversion and packing overhead are plausible causes, not verified; narrow helper also lacks internal mask elision/unrolling, so this is a whole-strategy comparison, not isolated arithmetic width. Preserve recursive width proofs for direct narrow storage research. Inspect generated helper; next prioritize physical storage and direct narrow loads with sound representation/escape proof, then matched benchmarks and graduation. No production/default changes in this checkpoint.

### Layout validation failure and corrective checkpoint

User gate at c3c99db stopped at stage 5 after 22s; native 530 and sanitized 528 checks passed, compiler warnings and Clippy passed, GCC integration 25/26 passed including the new layout reference test. Existing golden lambdas.fc failed in both debug/release with discarded-qualifiers in generated C, six assertions from the same root cause. Layout-aware each_from_layout emitted `const {physical} *`, which incorrectly qualifies the pointee when physical is a pointer-valued element. 97cbe47 changes this to `{physical} const *`, preserving element type while making the slot read-only. No suppression or changed expectations. Benchmark did not execute. Re-run full gate and layout benchmark; do not graduate or add direct narrow SIMD until validated. Fix not locally compiled here.

### Local layout validation checkpoint

User gate at a9c66b77cc85286c1fd27701004adb14d03e4312 passed all 10 stages in 44s: native 530, sanitized 528, GCC/Clang integration 26 each, unit suites 12/3/8. Growth arrays 1.9–2.6x, maps 3.2–4.8x, strings 3.0–3.1x. Pointer qualifier correction validated. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 alternating runs, symbolic on, SIMD off. Both modes output 2700289920. Layout off min/median/max us 103234/106575/117410; on 106131/108641.5/110977. Median latency increase 1.939%; overlapping distributions, no significant performance claim. User-local samples target/layout-bench/run.lzmUhMe7. Includes construction/startup. Expected i16 payload 8 MB vs i64 32 MB, not measured RSS or independently inspected benchmark descriptor. Next inspect generated layout and implement direct narrow loads with independent arithmetic proof. No default promotion.

### Direct narrow storage SIMD implementation checkpoint

User explain-c at a9c66b7 confirms fc_arr_new(&fc_t_i16,0), checked int16_t pushes, widened int16_t reads in all scalar arms and first materialized stage, subsequent stages fc_t_int. Four million stored elements imply 8 MB raw payload versus 32 MB for i64 (not peak RSS). 7ef4734 specifies direct narrow loads; 85ad16c extracts reusable narrow expression proof and checks every stage against the entire physical type domain, ignoring filter narrowing. cceebc4 emits scalar-ABI AVX512F/DQ/BW helpers, exact signed/unsigned 8/16-bit widening to sixteen i32 lanes, total maps and permanent live mask, widened horizontal sum. 5dd1afa dispatches only in existing bounded i32 arm; scalar tails and materialized fallback retain physical layout. Existing flags control this path; slower mixed precision flag not required. d891ee1 expands oracle lengths to 35 and scalar parity, all six descriptors retained, direct kernels eligible only for four 8/16-bit types. 6343268/4956bc6 add bench/pipeline_direct.sh with three matched modes: full-width SIMD, narrow scalar, narrow SIMD; rotated runs, independent output, assembly, optional one-run peak RSS. No compilation or measurement performed here. Next gate and BENCH_RUNS=30 bash bench/pipeline_direct.sh. Dedicated proof rejection tests and complete tail matrix still outstanding. Direct helper currently single accumulator, no AVX2/ARM narrow implementation, and i32/u32 physical layouts use scalar fallback. No defaults changed.

### Direct narrow storage SIMD validation

User gate at 5b58aeca4acc9d49f7fe390ed7797fc9888c73df passed 10/10 stages in 47s: runtime 530/530, sanitizer 528/528, GCC/Clang integration 26/26 each, compiler suites 12/3/8. Growth arrays 2.0–2.3x, maps 3.2–4.8x, strings 3.1x. WSL2 Linux 6.18.58.1 x86_64 GCC 13.3.0, 30 rotated runs per mode, same local workload, independent oracle 2700289920. Full-width SIMD min/median/max us 17216/18700/25449, narrow scalar 103457/109566/112571, direct narrow SIMD 14074/15028.5/16001. Direct vs full-width median ratio 1.24430x, latency reduction 19.6337%; direct vs narrow scalar 7.29055x. Direct maximum below full-width minimum in observed samples. Separate single-run peak RSS KiB 34272/9672/9692 respectively, direct vs full-width reduction 71.7204%. User-local raw timing and assembly target/direct-simd-bench/run.CgnvOZHB. Includes construction/startup; RSS is whole-process, not array-only. Current local i16 workload differs in function structure from earlier cross-function Rust comparison, so no matched Rust claim. Direct helper packed widening and dword instructions still require inspection. Dedicated proof rejection, complete tails, unsupported CPU fallback and ARM execution outstanding. Next native verification and narrow AVX2 portability, then graduation. No production/default changes in this checkpoint.

### Direct narrow SIMD native verification

User disassembly of 5b58aec mode-2 at target/direct-simd-bench/run.CgnvOZHB confirms fc_direct_0 hot loop 2a58–2aaa, advancing 32 bytes per iteration for sixteen signed i16 elements. vmovdqu16, two vpmovsxwd, vextracti128 and vinserti64x4 form sixteen i32 lanes; vpcmpled/vpcmpnltd refine k1, vpslld/vpaddd implement affine arithmetic, vpmulld{k1}{z} masks rejected elements, vpaddd accumulates. Only loop-control branch. GCC uses split widening rather than a single ZMM widening load, and scalar lane extraction/sign extension/addition in horizontal reduction starting 2aac. Next evaluate explicit widening intrinsics and packed horizontal reduction under existing whole-sum proof, plus narrow AVX2 fallback. Horizontal i32 subset sums are safe only under current nonnegative bounded i32 arm. No new performance claim, defaults unchanged. Full gate and matched timing/RSS evidence already recorded. Unsupported CPU fallback and ARM execution remain untested.

### Direct narrow portability checkpoint

4a164d3 specifies direct AVX2 and tuned AVX-512; 3763b0b implements 8/16 lane helpers, exact-sized memcpy into intrinsic input, signed/unsigned widening, packed shuffle/add horizontal reduction, descending width dispatch and scalar tail. 1559b8f adds FASTC_SIMD_DIRECT_TUNE default off; bd28fe2/1e85e2f isolate flag and exercise AVX2-only and tuned AVX-512 configurations on existing layout oracle. 8251556 adds bench/pipeline_direct_tune.sh comparing original AVX-512, tuned AVX-512 and direct AVX2 with identical narrow storage; earlier benchmarks pin tuning off and cross-function benchmarks pin layout off. No compilation or timing performed here. Next full gate and 30-run tune benchmark, inspect instructions and fallback. Full-domain proof and bounded i32 guard unchanged; no default promotion. Exhaustive tail/proof rejection tests, ARM and unsupported-CPU execution remain outstanding.

### Direct narrow portability validation

User gate at db1076dfd6d7f4da74114b05c79183de2707d6bf passed 10/10 in 45s; native 530/530, sanitized 528/528, GCC/Clang integration 26/26 each, compiler suites 12/3/8. Growth arrays 2.4–2.6x, maps 3.1–4.9x, strings 3.0–3.2x. WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 rotated runs, same local i16 workload, all output 2700289920. Original AVX512 min/median/max us 14725/15377/16164, tuned AVX512 14411/14771.5/15731, direct AVX2 14997/15495.5/16182. Tuned latency reduction 3.9377%, 605.5 us absolute; AVX2 latency relative to tuned 1.04901x. Peak RSS single-run KiB 9696/9688/9692. Samples and assembly user-local target/direct-tune-bench/run.3utP8uJP. Overlapping timing distributions; no established statistical significance. AVX2-only configuration tested on AVX512-capable host, not older physical hardware. Explicit widening and packed horizontal reduction assembly still to inspect. Next independent generated differential tests, exhaustive tails and proof rejection, resource-failure semantics ADR and per-pass graduation. Do not add more switches or promote current negative mixed precision experiment. No compiler/default changes in this checkpoint.

### Tuned direct narrow native verification

User-supplied disassembly at db1076d, target/direct-tune-bench/run.3utP8uJP: tuned AVX-512 fc_direct_0 hot loop 2aa8–2ae3 uses a single memory-source vpmovsxwd into ZMM (16 signed i16 to i32 lanes), 32-byte pointer advance, packed comparisons with k1, vpslld/vpaddd/vpmulld and packed accumulation. The earlier split widening sequence (vmovdqu16, two vpmovsxwd, extract, insert) is replaced by one instruction. Horizontal reduction 2ae5–2b22 uses four shuffle/add stages (vshufi32x4/vpshufd and vpaddd), then one vmovd and sign extension; no individual scalar lane extraction. AVX2-only mode fc_direct_avx2_3384 loop 2a50–2a8a uses memory-source vpmovsxwd into YMM, 16-byte advance, vpcmpgtd/vpand/vpslld/vpaddd, and packed reduction 2a8c–2ab1 via vperm2i128/vpshufd/vpaddd. Confirms both intended native kernels on tested GCC x86-64 host. Prior gate 10/10 and matched timing 15.377/14.7715/15.4955 ms original AVX512/tuned AVX512/AVX2; modest overlapping timing results, not statistical significance. AVX2-only flag configuration is not a test on older physical hardware. Unsupported CPU and ARM remain untested. Initial x86 SIMD milestone complete; prioritize independent reference and differential testing, resource failure semantics and staged default graduation. No compiler or default changes.

### Semantic resource planning research

7b7cb29 adds [research proposal](research/semantic-resource-planning.md): jointly analyze value existence, range/shape, lifetime, aliasing/escape, effects, initialization, representation and cost; select legal storage/execution strategies with conservative fallback. References Perceus, Lean RC, Swift SIL, MLIR bufferization and WASI capabilities. No novelty/superiority claim, new allocator, IR rewrite, language semantics, flags or defaults. R0 independent differential oracle, R1 resource failure and graduation, R2 ownership instrumentation, R3 local lifetime verifier, R4 reuse/regions, R5 interprocedural summaries after modules and authority/packaging after interop. Existing service milestone remains binding. Research proposal only.

### R0 independent oracle checkpoint

586515b specifies stage-major test semantics; 56f1007 implements separate i128 integer expression and collection model; 6ab9e4d generates 272 success cases (seven storage domains times 34 lengths plus 34 modulo cases), nine explicit execution configurations in debug/release, and six failure cases in three configurations in debug/release; c651f65 registers tests in existing GCC/Clang gate. Nominal 4896 success comparisons and 36 failing-process comparisons per C compiler. Independent stage materialization, deterministic PRNG, first failure operands/source line and preceding stdout sentinel. Generated artifacts retained on failure. No production compiler or defaults changed. Gate not executed here; verify runtime/compile time and diagnostic spelling locally. Coverage restricted to generated integer pipelines, no allocation-failure or general effects/ownership oracle yet. Next full gate, then proof rejection/engagement and sabotage evidence before graduation.


### Restricted ownership-transfer lowering (historical, retired)

Retired by ADR 0067 O3 (2026-12-13): `FASTC_OWNERSHIP_TRANSFER` and its
lowering are removed, and its case is a move under `FASTC_OWNERSHIP_MOVE`.
The record below is kept as written.

The cleanup ledger verifier now supports an opt-in generated-C lowering through
`FASTC_OWNERSHIP_TRANSFER=1`. It accepts only an immutable literal `[int]` local
immediately returned from an otherwise two-statement non-failing function.
Exactly one matching cleanup obligation must be removed before bypassing retain;
unsupported cases keep canonical lowering. Existing emitter APIs remain canonical.
No runtime layout or allocation changes. See [subset and validation](research/semantic-storage.md#experimental-fresh-array-return-transfer-2026-12-09).

Generated-C engagement/rejection tests, caller/COW/repeated-return integration in
strict debug/release, workspace unit tests, and 76 golden programs in both flag
modes pass on GCC 14.2.0 / Rust 1.100.1 / Linux x86-64. Runtime ASan/UBSan: 546
checks, zero failures, with LeakSanitizer disabled for process-tracing limitations
and Fastc's own tracker enabled. Clang and the full gate remain unvalidated here.
No measured speedup or promotion is claimed. Next bounded inline scalar storage
and borrowed-view proofs; general path-sensitive transfers remain later work.

### First measured scanner self-hosting experiment

Added `research/selfhost-scanner/`: real Fastc keyword recognition and restricted
ASCII token/span scanning, linked to a Rust differential/timing harness through a
test-only C adapter. No production lexer dispatch changes. Both Fastc variants
pass 4,217 keyword cases, 2,135 scanner cases and 300 overlapping comparisons with
the production Rust lexer, including generated-C/runtime ASan/UBSan checks.

On the tested GCC 14.2 / Rust 1.100.1 / EPYC 7763 virtual host, copying string slices
and sequential string-match calls make the ordinary Fastc port slower than Rust.
(Measured before ADR 0050. Its views start at 64 bytes, so a scanner's short
token slices still copy, and this result still stands.)
An explicit allocation-free byte-span version reduces scanner allocations from
thousands to 13–14 calls/resizes and measures roughly 1.08–1.39× faster than the
current Rust restricted baseline across the tested workloads. A matched Rust
byte-span control and raw samples are included. These are synthetic microbenchmarks,
not a full lexer replacement, end-to-end compiler gain, or general language ranking.
See [method and results](../research/selfhost-scanner/RESULTS.md).

Prioritize internal borrowed substring matching and length-aware string-match
lowering to make the demonstrated gain available through ordinary source syntax.
Keep the Rust production path until the full lexical/diagnostic contract and
integration overhead are covered.

### Automatic literal string matching and scoped substring views

Added opt-in `FASTC_STRING_MATCH=1`: bounded length-dispatched string-literal
matches with constant integer results, plus non-escaping slice views for complete,
structurally verified read-only classifiers. Immutable source leaves and effect-free
integer bounds only; guards, bindings, effects, escaping strings and unproven calls
fall back. Existing emitter APIs and defaults remain canonical; `EmitOptions`
provides an explicit experimental configuration entry point.

The unchanged Fastc scanner now runs about 3.35–4.35× faster than its canonical
lowering on three synthetic corpora in the same process, and keyword lookup improves
about 7×. Allocations/resizes fall to 13–14 per scan, matching manual span storage
counts. Relative to Rust, identifier-heavy scanning improves in this run, while
keyword lookup is slightly slower; no general superiority or compiler-wide gain.

Exact scanner differentials, strict debug/release output and panic parity tests,
GCC ASan/UBSan plus Fastc leak tracking, 558 runtime checks, unit tests, warnings-as-
errors build and all 76 golden programs off/on pass. LeakSanitizer is disabled for
the process-traced host. Clang, full gate, allocation-failure semantics and default
promotion remain open. [Implementation, raw evidence and limits](../research/selfhost-scanner/AUTOMATIC.md).

### Dispatched literal match arms

Every build now lowers a run of `match` arms on string literals, integer
literals and ranges, or sum-type variants (and `|` of those) as one dispatch on
the value instead of a test per arm (`crates/emit_c/src/keyed.rs`): a `switch`
on a tag or an integer, a dense table or interval search past 256 integer
labels, a length `switch` and `memcmp` or a compiler-built hash table for
strings, and a static table for arms that only yield a literal. Arm order,
guards (evaluated only for arms whose key matched) and bindings are unchanged;
runs of fewer than 4 keys keep the per-arm tests. At 16,000 string arms a
lookup takes about 15 ns instead of about 30 µs and the build about 1 s instead
of 33 s (GCC) or 58 s (Clang); 16,000 arms with distinct bodies still take tens
of seconds in the C compiler. [Measurements](performance/2026-12-24-match-dispatch.md).
