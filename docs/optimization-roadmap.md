# Optimization roadmap

Status as of 2026-12-09, research/semantic-optimization at 88521b7.
This is the actionable backlog; the [ledger](semantic-optimization-ledger.md)
records historical evidence. ADRs define semantics. Update this checklist
when work is implemented, measured, validated, or promoted; these are
distinct states.

## SIMD backlog

| Work | Status | Acceptance evidence |
|---|---|---|
| Baseline SSE2 packed arithmetic, two i64 lanes | Validated, opt-in | 98734e9 gate, 1.53053x benchmark, verified packed hot loop |
| Packed signed i64 comparisons | AVX2 implemented, validation pending | Actual vpcmpgtq/equivalent packed instructions in eligible hot loop |
| 256-bit four-lane execution | Implemented, validation pending | GCC/Clang gate, independent oracle, matched baseline timing, assembly |
| CPU feature detection | Implemented, validation pending | AVX2 dispatch engagement and non-AVX2 fallback test |
| Portable scalar/baseline fallback | Implemented; wider dispatch unverified | Disable wide mode, test CPU without AVX2 and non-x86 builds |
| Multiple independent vector accumulators | Planned | Lane-subset overflow proof, odd lengths, throughput benchmark |
| Proof-driven 32-bit vector lanes | Planned | Prove all intermediate values fit, exact input conversion or reject, widened/bounded sums; 4/8/16-lane experiments |
| Redundant mask elimination | Planned | Prove inactive lanes cannot raise or revive; compare code size and instruction mix |
| AVX-512 execution | Planned | Separate CPU/OS feature guard, 512-bit helper, frequency-sensitive comparison against AVX2 |
| ARM-specific optimization | Planned | AArch64 NEON native execution and correctness, benchmark; SVE research only if justified |
| Virtual-range SIMD | Planned | Independent induction/producer bounds, exact tail and guard fallback |
| General vector expression coverage | Planned | Explicit totality proof for new operations; no speculative divide/modulo |
| Horizontal reduction and helper deduplication | Planned | Preserve seed once and whole-sum proof; measure instruction/code-size benefit |
| Narrow physical array vector loads | Planned | Validate signed/unsigned layout conversion and tail bounds |
| Isolated hot-loop measurements | Planned | Separate construction/startup, CPU time, RSS, page faults, repeatable inputs |

Relevant specifications: [ADR 0022](adr/0022-predicated-pipelines.md),
[ADR 0023](adr/0023-vector-pipelines.md), [ADR 0024](adr/0024-vector-dispatch.md).
Scalar predication is validated but had a null result (1.000413x); do not
promote solely because it exists.

## Graduation to default execution

Goal: ordinary release builds select eligible optimizations automatically.
Experimental flags remain test controls during research, not a permanent
developer requirement. Existing defaults are unchanged by this document.

- [ ] Validate AVX2 gate, actual dispatch/instructions and performance.
- [ ] Establish independent reference semantics and generated differential tests.
- [ ] Audit exact failure order, overflow, ownership, aliasing, and allocation
  exhaustion semantics; decide resource-failure policy in an ADR.
- [ ] Establish per-pass engagement/rejection tests and sabotage checks.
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
