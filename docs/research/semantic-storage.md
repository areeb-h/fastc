# Semantic storage and execution

Status: proposed research milestone; existing accepted ADRs remain authoritative.
This work does not block modules or change language syntax.

## Model

Separate logical values from physical representation. A plan describes independent
dimensions: materialization (virtual, symbolic, physical), placement (inline,
stack, heap, region), ownership (borrowed, unique, shared COW), and element
encoding (canonical or proven narrow). These are not mutually exclusive kinds.
The existing canonical representation is the conservative fallback.

A plan records definition identity, lifetime and escape facts, alias and mutation
constraints, size/alignment bounds, initialization, cleanup and failure edges.
An independent verifier rejects unsupported facts and selects canonical lowering.
Do not treat a cost estimate as a correctness proof.

## Implementation order

| Step | Deliverable | Required evidence |
|---|---|---|
| SS0 | Storage plan contract and verifier design | Accepted ADR and negative proof cases |
| SS1 | Resource exhaustion policy | Accepted ADR, fault injection and observable failure ordering |
| SS2 | Virtual and fused collection graduation | Independent oracle, proof engagement/rejection, sabotage, GCC/Clang sanitizers |
| SS3 | Local inline scalar collections | Bounded size, alignment, no escape, no invalidation, fallback |
| SS4 | Local borrowed read-only views | Source lifetime and mutation proof, UTF-8 boundaries, no escape |
| SS5 | Unique ownership lowering | Exactly-once destruction, alias and failure-edge tests |
| SS6 | Narrow physical layouts | Exact conversion, boundary tests, measured memory and CPU |
| SS7 | Representation transitions | Explicit materialization and ownership transfer, failure atomicity |
| SS8 | Bounded regions | No escaping allocations, ordered cleanup, peak memory bounds |
| SS9 | Cross-module plans | Stable definition identities and conservative effect summaries |
| SS10 | Thread-aware storage | Structured concurrency and race validation |

Start with local fixed-size scalar collections rather than changing the public
string or array ABI. Borrowed views initially remain internal to expressions;
do not change the documented copying semantics of slices. Unique lowering
initially retains the existing runtime layout. Regions initially exclude values
with observable destruction or external handles.

## Promotion policy

Experimental means opt-in. Stable means supported and validated for a documented
subset. Default additionally requires measured benefit and bounded regressions.
Promote each optimization independently, never by flipping all flags together.

Candidates: virtual collections, fusion, polynomial and periodic summaries,
narrow layouts, AVX2/AVX512 dispatch, mask elimination. Mixed precision and tuning
remain experimental until matched measurements justify them.

For every promotion record the tested commit, compiler and CPU, independent
oracle results, proof engagement and rejection, sabotage results, failure
ordering, sanitizer results, code size, compile time, execution time, requested
allocation bytes and peak RSS. Retain a canonical differential path. CPU-specific
code must never execute on unsupported hardware.

Physical allocation exhaustion and deterministic logical budgets are distinct;
the resource exhaustion proposal must be resolved before graduating allocation
elimination. No new budget semantics are accepted here.

## Current constraint

Full validation is blocked. Historical benchmark evidence is not validation of
the current head. No optimization is promoted by this document. Modules and
self-hosting experiments may proceed independently.
