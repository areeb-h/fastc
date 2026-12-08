# ADR 0017: Backend-independent semantic plans

Status: Proposed; incremental extraction of existing validated rules.

Keep typed HIR as the source of truth. Introduce a function-local plan layer,
not a second executable IR or a second language semantics. First extract
periodic region scheduling and pair-distance eligibility into shared analysis.
Plans explicitly carry region extent, operands, and guarded action. Preserve
original HIR for fallback. Runtime guards remain mandatory.

Periodic regions are scheduled in source order with no overlap. Pair-distance
recognition remains statement-local because the emitter currently tracks
flow-sensitive array domains; pass the domain as an input to shared analysis
rather than replacing it with a weaker whole-function approximation.
No new transformation or default flag change in this extraction.

Next stages: explicit effect summaries, dataflow facts, stable node identities,
proof obligations and cost models, followed by a richer semantic IR only
where needed. Avoid duplicating evaluation engines or changing semantics
during the extraction. Validate the existing on/off differential corpus and
add scheduling tests. Resource exhaustion policy remains unresolved.

## Implementation checkpoint

7bc8177 establishes this ADR; 26f4569 adds semantic.rs with Region and Action, ordered partitioning and shared histogram eligibility; 3a45880 exports the module; d30619c consumes the plans in the C emitter. The new test asserts complete ordered coverage of a periodic producer-consumer region and adjacent original statements. Existing generated-C and on/off tests remain in place. No new algorithm, runtime guard, or default setting change. Gate pending. This is an initial plan layer, not yet general MIR, effect summaries, or proof objects.

## Effect summary stage

Use a conservative syntactic may-effect summary over the existing HIR visitor.
Track local reads, writes, definitions, possible allocation, possible checked
failure, external output, unknown calls, and nonlocal control flow. The visitor
unions effects from all branches, including deferred lambda bodies. It is not
path-sensitive, does not establish termination, and cannot by itself authorize
reordering. Place roots count as reads and writes even though the visitor only
walks their indexes. Unknown operations/calls must not be treated as pure.
Use deterministic sets and exhaustive variant matches so future HIR additions
require a classification. First stage is observational only; no optimizer
eligibility changes. Reuse local-reference facts in a subsequent gated change.
