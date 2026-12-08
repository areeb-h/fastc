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
