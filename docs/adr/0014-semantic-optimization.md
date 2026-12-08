# ADR 0014: Semantic optimization and adaptive collections

- **Status:** Proposed (experimental; promotion requires evidence)
- **Date:** 2026-12-08
- **Builds on:** ADRs 0003, 0012, 0013.

## Decision
Preserve observable fastc semantics while selecting physical representations and eliminating provably redundant work. The existing runtime remains the reference and fallback. No new public syntax or API is required.

Model a map as (I,S,O): key-to-entry index, entry storage, insertion order. For every live key exactly one index entry resolves to a live storage entry; iteration enumerates live entries in insertion order exactly once. Replacement preserves position; removal followed by insertion appends. Equality ignores order. Snapshots retain the old logical value. Hash equality must agree with key equality; absent keys always require verification.

## Candidate algorithms
1. Tiny linear index with bounded capacity, then one-way promotion to the existing keyed hash index.
2. Fused lookup/update for pure equivalent keys, preserving evaluation order, checked arithmetic, panic locations and ownership.
3. Integer domain indexing: widened offset k-min, occupancy bitmap and entry IDs; sparse pages use rank via popcount. Reject excessive spans before allocation.
4. Persistent storage: radix directory over fixed-size entry pages; clone only shared nodes on a modified path, retain managed payloads, keep index and order consistent. Unique maps retain the flat fast path.
5. Frozen indexes for statically known key sets; verify membership even with perfect hashing.
6. Semantic MIR with ownership, effects, explicit control flow and checks. Abstract interpretation proves check elimination; escape and liveness analysis guide borrowing and reuse. Region allocation and data-layout selection are later experiments.

## Mathematical model
For representation r, estimate C(r)=sum_i p_i T_i(r)+lambda M(r). Switch only if expected remaining savings exceed migration cost plus a margin. Initially use bounded static thresholds, not online prediction. Use hysteresis and charge migrations to intervening operations. No amortized bound is claimed until proved.
For page capacity P and radix B, shared existing-value updates target O(P+B log_B(n/P)) copy work, excluding index changes. String hashing includes key length. General hash lookup is expected, not worst-case, constant time.

## Safety obligations
Own borrowed keys and values across invalidating mutations; audit all exit paths. Preserve deterministic order, missing-key behavior, error propagation, overflow and snapshot isolation. No unsafe arithmetic or C undefined behavior. Keep keyed hashing for adversarial dynamic keys. Bound allocations and construction retries. Concurrency is out of scope until its ADR.

## Alternatives
Reject replacing every map with a persistent trie (unique-map locality), unkeyed hashing (adversarial inputs), speculative unchecked arithmetic, and runtime profiling on every operation.

## Promotion
Each candidate must pass the existing gate, differential randomized tests, ASan/UBSan and growth tests; report median, dispersion, peak RSS, allocation counts and compiler flags against the same baseline. Regressions require explicit review. See ../semantic-optimization-plan.md. Research precedents include FKS hashing, CHAMP, Perceus and abstract interpretation; no novelty claim is made. The [research ledger](../semantic-optimization-ledger.md) tracks implementation evidence and deviations from this proposal without silently accepting them.
