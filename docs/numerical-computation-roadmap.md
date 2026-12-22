# Native numerical computation roadmap

Status: owner-directed execution priority, 2026-12-11. Baseline 3b61881:
217 active Rust tests passed, two ignored; release build and development gate
passed, not release qualification. Existing ADRs remain authoritative.
No new public numeric semantics are accepted by this document.
Proposed detailed designs: [ADR 0132](adr/0132-std-tensor.md) (`std.tensor`,
ADR 0064's slices 3 and 5) and [ADR 0133](adr/0133-std-frame.md) (`std.frame`
and `std.csv`, slice 6), 2026-12-22.

[ADR 0064](adr/0064-numeric-foundations.md), direction accepted 2026-12-13,
reorders NC0–NC13 (storage planning before kernels, NC3 deferred) and add
frames and a REPL experiment; each slice's details are accepted when it
starts.

## Architecture

Extend existing typed HIR and native lowering with verified numerical regions.
Keep ordinary programs on their existing execution path. Use packed storage,
checked shapes and strides, ownership-aware views, explicit precision contracts,
cost-aware fusion and lifetime-based buffer planning. Use proven BLAS kernels
where superior; portable scalar implementations are the reference. CPU first.
No mandatory ML runtime, no implicit approximate arithmetic, no syntax redesign.
Dynamic shapes have checked fallback paths; static shapes permit specialization.
Automatic differentiation is a compiler transformation of supported regions,
with explicit rejection of unsupported effects and defined derivative rules.

## Ordered delivery gates

| ID | Deliverable | Required evidence |
|---|---|---|
| NC0 | Inventory, numeric contracts, benchmark harness | Independent oracles, reproducible baseline, negative controls |
| NC1 | Packed physical numeric representations | Layout, conversion, overflow, IEEE edge cases, native parity |
| NC2 | Dense storage and views | Checked size/stride arithmetic, alias safety, sanitizer tests |
| NC3 | Numerical IR and verifier | Shape/type/effect validation, scalar equivalence |
| NC4 | CPU kernels | Dot, reductions, GEMM, scalar/SIMD parity and matched BLAS benchmarks |
| NC5 | Fusion and storage planning | Alias and lifetime proofs, allocation and RSS evidence |
| NC6 | Automatic differentiation | Analytical and finite-difference checks, unsupported-effect rejection |
| NC7 | Parallel execution | Bounded workers, deterministic mode, race and cancellation tests; `std.par` in [ADR 0117](adr/0117-std-par.md) (accepted for P0–P2 on 2026-12-19); P0 and P1 (bounded pool, `FASTC_THREADS`, maps and reductions with one order at every thread count, TSan script) implemented, experimental; cancellation and P2–P5 pending |
| NC8 | Neural network primitives | Dense layers, activations, stable softmax/loss, gradient parity |
| NC9 | Training | Seeded regression, MLP and MNIST convergence and optimizer parity |
| NC10 | Mixed precision and quantization | Explicit rounding, accumulation, accuracy and memory budgets |
| NC11 | Accelerator backends | Optional backend, CPU fallback, transfer cost and numerical parity |
| NC12 | Model deployment | Standalone inference, bounded weight loading, size/startup measurements |
| NC13 | Qualification | Cross-platform correctness, security, performance and reproducibility gates |

NC0–NC2 precede new numerical syntax or tensor APIs. Each batch updates affected
checker, emitter, runtime, tooling, docs and examples under the language change
contract. Preserve SE0–SE8 and SL0–SL12; numerical work supersedes their immediate
execution order, not their requirements.

## NC0 execution checklist

1. Inventory scalar types, literal inference, conversions, arithmetic semantics,
   runtime layout, array ownership, CPU profiles, compiler optimization and
   existing benchmark fixtures. Initial checker inventory: int, float, bool,
   str, i8, i16, i32, byte, u16, u32, u64. No f32 builtin in that registry.
2. Record existing behavior separately from proposed semantics. Audit NaN,
   infinity, signed zero, subnormal, overflow, division, rounding, contraction,
   reduction order and conversion behavior. Do not assume C lowering guarantees.
3. Define strict default contracts in an ADR before changing behavior. Separate
   optional reassociation, FMA contraction, approximation and reproducibility.
4. Build deterministic scalar reference workloads: dot, affine+activation,
   reductions, rectangular GEMM and one training step. Include zero dimensions,
   odd lengths, tails, overflow in shape arithmetic and nonfinite values.
5. Add independent exact/analytical fixtures and tolerance-based differential
   checks. Use absolute plus relative tolerances appropriate to precision and
   operation; separately test NaN/Inf/signed-zero rules. Finite differences
   supplement analytical gradients, not replace them.
6. Measure existing Fastc before optimization against pure CPython, NumPy,
   PyTorch CPU and optimized C/BLAS where installed. Record versions, compiler
   flags, CPU/ISA, OS, thread count, dtype, shapes, seed and timing boundaries.
   Missing comparators are explicitly unavailable, never invented.
7. Record warm/cold timings, median and tail latency, peak RSS, allocation
   counts where instrumented, executable size and accuracy. Separate compile,
   initialization, data conversion, execution and end-to-end time. Use identical
   input data and thread budgets; report failures and raw samples.
8. Run development and relevant native gates. NC0 closes only with reproducible
   evidence, reviewed numeric contracts and a documented baseline.

## Promotion policy

No blanket speedup claims. Compare equal workloads and accuracy. Packed FP32
storage is not a unique advantage over NumPy/PyTorch. Target reduced dispatch,
memory traffic, intermediates and deployment overhead. Track regressions by
workload; use stable hardware and noise-aware thresholds before enforcing
performance gates. Do not make optional accelerators or Python dependencies
mandatory for building ordinary Fastc applications.

## Validated checkpoints

- dd6a3e2: six dot fixtures, 66 native executions, exact oracle parity;
  217 Rust tests passed, two ignored, development gate and release build passed.
- 3076237: 16 dot, affine/ReLU and rectangular GEMM fixtures, 176 native
  executions with exact output parity.
- 4bced7e: 17 fixtures, 51 executions, including ten scalar arithmetic and
  rounding outputs. Owner-supplied Linux x86-64 WSL2 logs confirm parity.
  These are process-level measurements, not isolated kernel throughput.

## Helix comparison

Include Helix at a pinned revision as an additional comparator when equivalent
workloads are available. Compare matched precision, data, thread budgets,
accuracy, native execution time, peak RSS, allocation counts and deployment
size. Do not inherit Helix implementation choices without evidence. Record
unsupported workloads as unavailable, not as zero performance. No superiority
claim is accepted without measurements.

## Sustained baseline (428d56d)

Owner validation on Linux x86-64 WSL2, GCC 13.3, CPython 3.12.3,
2000 repeats, five measured samples after warmup, exact oracle parity.
Median process-inclusive milliseconds:

| Elements | Fastc | C | CPython |
|---:|---:|---:|---:|
| 127 | 1.063411 | 0.852699 | 36.890858 |
| 1024 | 1.954457 | 2.183718 | 197.629630 |
| 4093 | 6.012073 | 4.706236 | 667.500202 |

C flags: -O3 -ffp-contract=off -fno-fast-math. Compiler SHA256:
821b55c391db5e51f27fe77851f30650703d4b51b8607bf5b2c4ee4144000e0f.
These shifted-index loops include modulo, initialization and process overhead;
not BLAS or isolated kernel measurements. No general C superiority claim.
