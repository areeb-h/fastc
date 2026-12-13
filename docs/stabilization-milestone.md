# Optimization stabilization milestone

Status: candidate stabilization; eleven controls enabled on research branch, mixed precision disabled. Merge certification outstanding.

Scope: optimization switches only. Language features, commands and std modules are promoted by [ADR 0065](adr/0065-stability-contract.md), with their levels in [stability.md](stability.md).

## Exit sequence

1. Pin research and main revisions; restore full gate with GCC, Clang, sanitizers and generated oracle. Quick gate is diagnostic only.
2. Resolve allocation/resource failure semantics in an accepted ADR; audit evaluation order, aliasing, overflow, cleanup and fallback for each pass.
3. Inventory all experimental switches and dependencies. For each, record engagement, rejection, differential and sabotage tests; classify as promote, repair, or retire. Test combinations and unsupported CPU fallback; validate ARM on native hardware before claiming support.
4. Promote proven profitable passes individually. Keep a canonical reference profile. Mixed-precision conversion regression and null-result predication are not automatic promotion candidates. Self-host scanner remains experimental until complete lexical/diagnostic parity and integration measurements.
5. Run full gate again on the exact release candidate; verify clean build and cache invalidation. No skipped stages. Resolve main divergence and test the actual merge candidate before merging.
6. Record Fastc-only baseline on the candidate and repeat on merged main. Preserve historical external-language comparisons without presenting them as current measurements.

## Fastc-only performance record

Measure default and canonical reference profiles on identical sources and host, with clean environment and pinned revision. Include arithmetic, sieve, recursion, errors, dot product, Mandelbrot, Basel, pair reduction, Monte Carlo, word count, matrix multiplication, collection pipelines, allocation/ownership and scanner workloads where applicable. Separate compile time (cold/warm), startup and execution where feasible. Validate independent expected output before timing. Retain at least 30 alternating runs for comparisons, raw samples, median/p95/min/max, peak RSS, CPU time, binary size, allocation counts where instrumented, compiler/toolchain versions, CPU/ISA, OS, flags and cache state. Report missing metrics explicitly. Do not combine different workload variants into speedup claims. Store revision-keyed results and link them from README. Do not overwrite historical evidence.

## Release gate

Every experiment has a disposition and evidence; no unresolved correctness defect in promoted paths; full candidate gate passes; default/reference outputs and failures agree under accepted semantics; performance regressions are explained or repaired; release results recorded. Merge only after these conditions hold. No new optimization research is required for this milestone.

## Candidate checkpoint — 2026-12-09

- Full correctness stages passed at `7f2cb3b`; hygiene failure repaired; quick gate 10/10 at `bdbf437`.
- User reports local `origin/main...HEAD` divergence 0/628 at `401cbe3`; refresh the explicit remote-tracking ref before relying on this. Empty diff-stat output is unexplained; inspect two-endpoint diff and merge base.
- Untracked root `FETCH_HEAD` reported; inspect before removing. Require clean working tree for final gate.
- Candidate baseline recorded in `docs/performance/2026-12-09-b38d050.md`. Resource semantics, research isolation and exact full gate remain open.

- Subsequent user screenshot confirms diff-stat output: 211 files changed, 15,741 insertions, 214 deletions. Empty output concern resolved; refreshed ancestry and clean working tree still require confirmation.

- Confirmed refreshed main `cb33cb0a08a5472a772c649fbb499572715d163e` and research `17165db2c11d5eb3331a579fc3e281db3970cd81`: divergence 0/630. Fast-forward integration possible at these revisions. Root FETCH_HEAD is zero bytes and untracked; remove before final gate. No merge performed.
