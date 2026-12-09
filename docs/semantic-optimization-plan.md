# Phase 2A implementation plan

All steps are experimental until measured. Keep the baseline selectable and do not change ADR 0013 semantics.

| Step | Deliverable | Exit |
|---|---|---|
| A0 | Baseline and ownership audit | Reproduce gate, k7, snapshot and nested mutation tests |
| A1 | Bounded tiny index | Differential tests, promotion boundaries, collision and removal tests |
| A2 | Fused map accumulation | One logical lookup; evaluation order and panic equivalence tests |
| A3 | Dense integer and bitmap indexes | Extreme signed keys, sparse domains, memory cap and migration tests |
| A4 | Persistent pages and directory | Shared update copy counts sublinear; snapshot and iteration tests |
| A5 | Frozen maps | Absent-key verification and deterministic builds |
| A6 | Semantic MIR and analyses | Baseline equivalence, ownership verifier, checked fallback |
| A7 | Regions and layout experiments | Escape proof, FFI restrictions, memory and throughput measurements |

## A1 pseudocode
    lookup(key):
        if tiny:
            for id in live_ids:
                if equal(storage[id].key, key): return id
            return absent
        return keyed_hash_lookup(key)

    insert(key, value):
        own key and value across mutation
        ensure unique map
        id = lookup(key)
        if present: replace value at id; return
        if tiny and count == limit: build hash index from live entries
        append entry and update index

Keep the limit small and benchmark 2, 4, 8, 16; no threshold is accepted before measurements. Do not demote initially.

## A2 pseudocode
    fuse only when same map place and equivalent pure key
    preserve original evaluation order and failure behavior
    locate once; compute checked new value; commit update
    invalidate cached locations on any structural mutation

## A4 pseudocode
    writable_path(root, page_id):
        consume owned root reference
        clone shared node and retain children
        recurse along radix digits
        clone shared leaf and retain managed entries
        return replacement root and writable leaf

Keep entry identifiers stable within each version; compaction must rebuild or remap index and order atomically. Test deletion/reinsertion, nested managed keys and values, aliasing, and iterator snapshots.

## Measurement protocol
Use identical key distributions and semantics. Test tiny maps, dense/sparse integers, random and repeated strings, collision stress, unique updates, shared updates, iteration, deletion churn, k7 and nested growth workloads. Record hardware, compiler, flags, repetitions, median and spread. Measure allocation and copied-byte counts separately from wall time. Run GCC/Clang and sanitizer gates. Do not merge unverified code.

## Research progress and evidence

See the [research ledger](semantic-optimization-ledger.md) for actual implementation commits, mathematical obligations, measured results, unsuccessful experiments and open validation work. Update the ledger with each optimization and keep design decisions in ADRs. The original map milestones above remain the plan, not a claim of completion.

## Initial prototype
A standalone bounded linear-index experiment is intentionally independent of the production ABI. Integrate only after correctness and crossover measurements. Later phases remain unchecked until implemented and verified.


## Execution priorities (2026-12-09)

The [semantic execution contract](research/semantic-execution-contract.md) unifies the research direction. Existing accepted ADRs remain authoritative; proposed syntax and execution strategies are not accepted semantics.

| Order | Deliverable | Exit evidence |
|---|---|---|
| V0 | Restore validation; review accumulated cache changes | Quick and full gates, GCC/Clang, no skipped oracle |
| V1 | Native build efficiency | Cold/warm timings, compiler invocations, peak RSS; exact cache identity and conservative invalidation |
| R1 | Resource exhaustion contract | Accepted ADR, failure-order and sabotage tests |
| R2 | Ownership instrumentation | Allocation, retain/release, copy and peak-live-byte baselines |
| M1 | Modules and stable definition identities | Cross-module goldens, visibility and cycle errors |
| R3 | Local resource verifier and representation planning | Independent differential tests, negative proofs, measured benefit |
| M2 | Semantic dependency graph and separate compilation prototype | Edit-to-executable latency, correct invalidation and clean-build equivalence |
| R4 | Reuse and bounded regions | Lifetime and failure-edge verification, allocation reduction |
| F1 | C interop and effects | Existing phase 4 exit checks, explicit trust boundary |
| C1 | Structured resource-aware concurrency | ADR, cancellation and bounds tests, TSan and determinism |
| A1 | HTTP/JSON/SQLite service | Existing phase 6 exit checks; matched Go/Rust/C measurements |
| P1 | Capability-aware packaging | Pinned dependencies, provenance, reproducibility and explicit OS enforcement limits |
| B1 | Evaluate direct development backend | Only if incremental C builds miss measured latency targets |

V0 is blocked by remote runner failure; previous local oracle evidence is not evidence for subsequent commits. V1 has experimental manifest, driver and publication primitives, not a production replacement. R0 oracle exists and previously passed; revalidate current head. R2 and module design may proceed in parallel with validation recovery, but do not graduate untested changes. Do not hold M1 for complete cache or resource-planner research. No implicit parallelism, new resource syntax or ABI change without an ADR.

Compare equivalent workloads against Go and Rust: clean and incremental build time, peak compiler RSS, runtime latency/throughput, CPU, allocation count, peak live bytes and executable size. Record toolchains, safety settings and workload. Targets are hypotheses, not claims of novelty or superiority.
