# ADR 0023: Explicit vector pipelines

Status: experimental. Predication at 37304a3 passed all gate stages but
GCC 13.3 generated effectively identical scalar hot loops in both modes:
main 1678–1699 (i32), 16d0–16f5 (i64), 171c–1758 (checked).
Packed instructions elsewhere did not belong to those loops. Median
109056.5 vs 109011.5 us is a null result.

Introduce FASTC_SIMD=1 (default off, requires symbolic mode). Use GNU C
128-bit signed i64 vector extensions on x86-64 with SSE2 or AArch64 with
NEON, with compile-time scalar fallback elsewhere. No host-specific
ISA flags or runtime feature detection needed for these baseline ISAs.
Initially physical i64 arrays only, inside existing nonnegative bounded
native accumulation arms. Vector expression whitelist: integer literals,
lambda parameter, add/subtract/multiply, bitwise operations; predicates:
integer comparisons, boolean literals, not/and/or. No divide/modulo,
calls, captures or unproven expressions. Reuse existing totality proof
and active mask with safe input lower endpoint for inactive lanes.
Use memcpy for unaligned vector loads (no pointer alias/alignment
assumption). Full batches of two only; scalar tail starts at consumed
count. Independent nonnegative lane sums and final horizontal sum
are bounded by the same existing whole-reduction proof. Seed once.
No changes to ordered checked reduction, ownership, or mathematical
summary paths. Vector syntax alone is not proof of packed instructions:
inspect hot loop and measure off/on, retaining raw samples.

### Explicit vector implementation checkpoint

User disassembly of 37304a3 confirms identical scalar i32 hot loop 1678–1699 and i64 loop 16d0–16f5 in predication modes 0/1, with checked fallback 171c–1758. Packed instructions outside main do not demonstrate pipeline SIMD. 45a55c3 specifies explicit vectors; 9275596 adds backend vector.rs, 57c326d registers module, b097294 invokes vector prefix only in bounded physical array reductions, 71da5ce adds FASTC_SIMD opt-in and invalid setting rejection. e343697 extends independent predication oracle to five flag configurations, odd/even lengths, extreme rejected inputs and invalid SIMD setting. New bench/simd.sh holds symbolic on and predication off, compares off/on and retains disassembly. Vector prefix uses complete pairs, memcpy loads, per-stage inactive replacement, signed 64-bit vector arithmetic and proven nonnegative accumulation, followed by scalar tail. Baseline x86-64 SSE2/AArch64 NEON only, no wider ISA requirements. Actual packed instruction mix and performance await local gate and benchmark; multiplication/comparisons may require scalarization on baseline targets. No default promotion; allocation exhaustion equivalence unresolved. Next gate and BENCH_RUNS=30 bash bench/simd.sh.

### Explicit vector validation and measured improvement

User gate at 98734e9d6c1253bd0cc9a85d6c294507655635ae passed all ten stages in 27 seconds: native 530/530, sanitizers 528/528, GCC and Clang golden 25/25 each, compiler unit suites 10/3/8, strict build, Clippy, hygiene, benchmarks and formatting. Growth arrays 2.2–2.7x, maps 3.2–4.8x, strings 3.1x. Explicit vector benchmark on WSL2 Linux 6.18.58.1 x86_64, GCC 13.3.0, 30 alternating runs, symbolic on and predication off in both modes. Both output 2700289920, equal to independent reference. SIMD off min/median/max 106910/108357.5/112418 us; on 69433/70797.5/73890 us. Median ratio 1.53053x, latency reduction 34.6630%. Includes construction and startup; no isolated kernel speedup or verified instruction mix yet. User-local samples and disassembly at target/simd-bench/run.8rUnXJ0W. Correctness and end-to-end performance validated for this configuration. Next inspect actual hot loop and record packed arithmetic evidence before closing initial SIMD milestone. Wider ISA, AArch64 execution validation, virtual range SIMD, generalized proof coverage and allocation exhaustion equivalence remain outstanding. All experimental flags remain off by default.

### Native instruction verification — initial SIMD milestone complete

User-supplied objdump of mode-1 at 98734e9, target/simd-bench/run.8rUnXJ0W, confirms actual SSE2 packed execution inside main. Bounded i32 arm loop 16d0–17c1 advances 16 bytes per iteration; movdqu at 16d4 loads two i64 values; pand at 172d combines masks; psllq at 1742 and paddq at 1747 implement packed affine arithmetic; pand/pandn/por at 179d–17a5 select safe operands; paddq at 17ba accumulates two lanes; horizontal extraction 17c7–17d6. Scalar remainder at 17f0–1811. Bounded i64 vector loop 1860–1941 also uses packed arithmetic and accumulation; scalar remainder 1978–199d. Checked fallback 19c0–19fc retains jno and fc_panic. Signed comparisons are still scalarized (cmp/setle, movq, punpcklqdq), as expected on baseline SSE2; no claim of fully vectorized predicates. Combined with the passing 10-stage gate and 1.5305x end-to-end improvement, this completes the initial experimental SIMD milestone on tested x86-64 GCC. Clang correctness passed, but Clang throughput and AArch64 native execution unmeasured. Wider SIMD and generalized coverage deferred; flags remain opt-in. Transition next to language hardening, independent reference semantics and generated differential verification. No production code changes in this checkpoint.
