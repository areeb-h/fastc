# Engineering targets

Helix is a reference baseline, not an architectural ceiling. Fastc should improve equivalent user outcomes rather than mechanically copy features. These are objectives, not measured claims or release guarantees.

## Evaluation

Compare matched semantics, correctness, workload, hardware, toolchain and deployment requirements. Record cold and warm build/run latency, CPU time, peak RSS, allocation counts, artifact and toolchain sizes, dependency bytes, and task completion. Report regressions and unsupported workloads alongside wins. For agent workflows measure task success, tokens, tool calls and latency. Do not claim universal superiority from selected benchmarks.

## Architecture

Reuse resolved definitions, types, effects, lifetimes and dependency edges across checking, resource planning, linking and inspection where measured useful. Avoid a mandatory heavyweight duplicate IR. Keep canonical lowering and independent verification. Optimization is deterministic, bounded and inspectable; no autonomous training, self-modification, remote inference or telemetry.

## Delivery order

1. Finish local modules: nominal types, visibility, source provenance, qualified references, native build and validation.
2. Declarative manifests, exact dependency identities, offline locked builds, multiple version isolation, content verification and explicit acquisition. No dependency scripts or implicit network.
3. Definition reachability, verified sharing and exact incremental artifact reuse. Measure before adding persistent infrastructure.
4. Native interop, structured concurrency, useful standard libraries and application deployment. Preserve explicit authority and failure semantics.
5. Agent-native inspection, compact revision-bound projections and reproducible diagnostics throughout these milestones, not a mandatory AI dependency.
6. Portable targets and self-contained toolchain distribution, with independent backend validation.

Prefer working vertical slices over speculative infrastructure. Do not promise zero overhead or elimination of fundamental trade-offs. Testing is currently deferred by the project owner; all unvalidated implementation remains provisional.
