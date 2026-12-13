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


## Experimental fresh-array return transfer (2026-12-09, historical)

Retired by ADR 0067 O3 (2026-12-13): `FASTC_OWNERSHIP_TRANSFER`,
`emit_with_storage` and `storage_verify.rs` are removed, and moves at the
last use (`FASTC_OWNERSHIP_MOVE`) cover this case. Kept as the record of
what was measured.

`FASTC_OWNERSHIP_TRANSFER=1` enables a restricted lowering; unset, empty and `0`
keep the canonical path. Other values are errors. The emitter's existing public
entry points retain their prior behaviour; `emit_with_storage` selects the new
mode explicitly. The generated-C cache identity already includes emitted source.

Eligibility requires exactly two top-level statements in a non-failing function:
initialize an immutable non-parameter `[int]` local from integer literals, then
return that same local with the exact declared result type. Empty arrays qualify.
Calls, aliases, mutation, branches, other element types and additional statements
fall back. The existing runtime representation and allocation remain unchanged.

At return, the existing cleanup ledger must contain exactly one obligation with
the matching generated name and type. Only a successful ledger transfer bypasses
`take`'s retain; all remaining frame/scope cleanup uses the existing machinery.
This destructive ledger update is restricted to the proven straight-line body;
it must not be generalized to branch returns without path-sensitive state.
The abstract event verifier remains a test-only research prototype; production
eligibility uses the typed structural proof, not a synthetic event sequence.

Validation on Linux x86-64, Rust 1.100.1, GCC 14.2.0:

- Generated-C tests verify exactly the retain/release pair disappears; allocation
  and all other emitted operations stay identical. Rejections preserve canonical
  C, with pipeline layout both enabled and disabled.
- Caller integration compares hand-written output with transfer off/on in strict
  debug and release builds: alias/COW, borrowed parameter returns, branch returns,
  empty arrays, maximum integer literal, and 1000 repeated calls. Invalid flag
  values are rejected.
- Workspace library and CLI unit tests pass. Runtime: 546 checks, zero failures,
  ASan/UBSan plus Fastc's allocation tracker. LeakSanitizer requires disabling
  (`ASAN_OPTIONS=detect_leaks=0`) under this environment's process tracing.
- The 76-program golden suite passes in debug/release with the flag off and on.
- Clang is unavailable here; no full gate, performance benchmark, allocation
  fault injection, or stable/default promotion is claimed. The gate includes the
  new integration test in its optional Clang stage for future validation.

Next: validate the same subset with Clang, then implement bounded inline scalar
collections and internal borrowed views with independent escape/lifetime proofs.
Keep general last-use and branch-sensitive ownership transfers out of this subset.

## Experimental substring classifiers (2026-12-09)

`FASTC_STRING_MATCH=1` adds bounded literal-string dispatch and internal,
non-escaping substring views for proven read-only integer classifiers. Ordinary
`keyword(source[start..end])` syntax can avoid allocating the slice when the
source, bounds and complete callee meet the restricted structural proof.
General string slices copied when this was written; since ADR 0050 those of 64
bytes or more are heap views with their own header. This is still not a public
borrowed-string ABI.

The runtime view validates both endpoints and UTF-8 boundaries in canonical
order. Effects, mutation, escaping results and unsupported control flow fall
back. Allocation exhaustion differs when an allocation is omitted, so the pass
remains opt-in pending the resource policy and graduation evidence.

Same-process scanner measurements show roughly 3.35–4.35× faster scanning than
canonical Fastc on the tested synthetic corpora, with 13–14 allocations/resizes
rather than thousands. Automatic keyword lookup improves about 7× over canonical
Fastc but is slightly slower than the current Rust baseline. The manual span
implementation remains a control; ordinary scanner source is unchanged.
[Full subset, evidence and limitations](../../research/selfhost-scanner/AUTOMATIC.md).
