# Semantic execution contract

Status: research proposal, not implemented. Complements semantic-resource-planning.md.
Do not change existing language semantics or delay modules indefinitely.

## Principle

The compiler should derive execution plans from observable semantics, not
require programmers to choose allocation strategies, scheduling mechanisms,
or optimization levels for individual operations.

## Research directions

1. Semantic dependency graph: stable function/interface identities, explicit
   dependencies on bodies only where optimization consumes them. First deliver
   module boundaries; measure edit-to-executable latency and peak compiler RSS.
2. Resource certificates: conservative facts about allocation, lifetime,
   uniqueness, bounds and effects. Unknown is valid; never silently treat an
   estimate as a bound. Independently verify facts used to remove checks.
3. Representation planning: select inline, borrowed, unique, shared or region
   storage where observable value semantics permit. Preserve failure ordering,
   aliasing, destruction and resource exhaustion contracts. Measure allocation
   count, copied bytes, retain/release operations and peak live bytes.
4. Execution budgets: explore explicit resource-limited scopes with defined
   exhaustion outcomes. Separate deterministic operation/allocation budgets
   from platform-dependent elapsed time and RSS. No hard real-time claims.
5. Structured concurrency: scope-owned tasks, cancellation and bounded queues;
   infer safe parallelism only when effects, failure ordering and cost justify
   it. No implicit unbounded task creation. Requires an explicit concurrency ADR.
6. Capability-aware packages: declared external effects and dependency
   provenance; distinguish static auditing from OS-enforced isolation.
   Native FFI is an explicit trust boundary, not automatically sandboxed.
7. Backend independence: keep C as reference native backend. Consider a fast
   development backend only after measuring incremental C builds and defining
   a backend-neutral verified contract. Do not duplicate semantics casually.

## First experiments

Follow existing R0/R1/R2 ordering: validate the independent oracle, settle
resource exhaustion semantics, instrument ownership and allocation, then
introduce a local lifetime verifier. Establish modules before interprocedural
planning. Each optimization needs engagement, rejection, sabotage and
differential tests where applicable.

Compare equivalent Fastc, Go and Rust programs on cold and incremental build
time, compiler peak RSS, runtime latency, allocation count, peak live bytes
and executable size. Report safety settings, toolchains and workload.
No language-wide superiority claims from individual kernels.

## Non-goals

Do not claim these techniques are impossible in Rust or Go. Many have
precedents in existing compilers and libraries. The research hypothesis is
that integrating them under one default semantic contract can provide a
better combination of guarantees and developer experience.

Remote validation is currently blocked. This document authorizes research,
not unvalidated production semantic changes.
