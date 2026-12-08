# Fastc — foundational principles

Established 2026-12-09. Fastc is the primary language project; Helix is an
engineering reference, not a second development priority.

## Mission

Make safe, expressive programming compatible with exceptional native
performance by transferring unnecessary complexity from developer to compiler.
Build a practical general-purpose native language, not a collection of
benchmarks or a clone of C, Rust, Go, Python or Helix.

This charter governs design decisions, not claims about implemented features.
Existing accepted ADRs define concrete semantics. Resolve conflicts by an
explicit ADR, never by silently changing behavior. Changes to this charter
require an explicit rationale and review by the project owner.

## I. Language

1. **Correctness first.** Safe code must have defined behavior. Prevent silent
   overflow, unintended precision loss, invalid memory access and races.
   Explicit wrapping and approximation may have their own documented semantics.
   Safety is a target and obligation, not a claim that current code is bug-free.
2. **One language, one meaning.** Optimization level, storage layout and target
   must preserve defined observable semantics, including evaluation order,
   failures and effects. Platform-dependent capabilities are explicit.
   Resource-exhaustion equivalence needs its own ADR before affected passes
   graduate; do not assume allocation failure is unobservable.
3. **Simplicity without limitations.** Prefer orthogonal, composable mechanisms
   with one consistent vocabulary. Features earn their syntax through use cases.
4. **Explicit intent, implicit machinery.** Mutation, failure, approximation,
   authority and observable effects are explicit; representation, ownership
   bookkeeping and proven instruction selection are normally automatic.
5. **Make invalid states difficult to represent.** Static typing, exhaustive
   matches, typed errors, optionals and domain types. No unchecked dynamic escape
   hatch for the convenience of compiler implementation.

## II. Compiler

6. **Optimize meaning before instructions.** Prefer elimination of unnecessary
   computation, equivalent algorithm substitution, specialization, fusion,
   vectorization and native lowering, as applicable. Profitability is measured,
   not assumed; these are priorities, not a rigid pass order.
7. **Performance by default.** Idiomatic code receives justified optimizations
   automatically. Research flags are temporary controls with graduation or
   rejection criteria. Retain reference/disable profiles for verification.
8. **Proof before assumption.** Establish preconditions by sound analysis or
   guards; otherwise fail closed to correct execution. Preserve check/failure
   order, ownership, effects and exact arithmetic contracts.
9. **Logical types are independent of physical representations.** Storage,
   intermediate arithmetic and accumulation widths can differ only under
   independent proofs. No hidden ABI changes or unsafe reinterpretation.
10. **One authoritative production semantic model.** AOT is the foundation;
    additional IRs/backends require demonstrated need. Independent test oracles
    are desirable, duplicated production semantics are not. C remains the
    current backend, not an irrevocable requirement.

## III. Runtime and systems

11. **Pay for what is used.** Favor lean binaries, bounded startup costs,
    predictable allocation and zero avoidable indirection. Abstractions should
    justify their overhead. Measure real workloads rather than promise that
    every abstraction is free.
12. **Automatic memory management, explicit resource lifetimes.** Preserve
    value semantics and compiler-directed RC/COW where appropriate; optimize
    lifetime and allocation only when proven safe. Files, sockets and foreign
    handles need documented cleanup and ownership, not reliance on chance.
13. **Safe, structured concurrency.** Prefer scoped ownership, cancellation,
    bounded resources, clear synchronization and deterministic results where
    the contract promises them. Current explicit concurrency policy remains
    unchanged; automatic parallelism is future research requiring an ADR.
14. **Security by construction.** Deny hidden authority, validate untrusted
    input, bound resource consumption, and isolate foreign/unsafe boundaries.
    Security guarantees must state their scope and threat model.
15. **Portable semantics, specialized execution.** Provide correct portable
    fallbacks; dispatch only to supported ISA features. Do not trade
    portability for an unmeasured micro-optimization.

## IV. Engineering

16. **Evidence over aspiration.** Rebuild, pin revisions, use independent
    expected outputs, compare equivalent workloads, record distributions,
    thread counts, compiler flags, allocator/ISA settings and memory. Report
    regressions and null results. Never equate a microbenchmark with a universal
    language ranking.
17. **Independent verification.** Reference evaluation, generated differential
    tests, malformed-input fuzzing, sanitizer runs, negative/rejection tests,
    boundary and cross-module tests. A gate must be demonstrated to fail when
    its guarantee is deliberately violated. Passing tests is evidence, not proof.
18. **Design before irreversible implementation.** ADRs settle semantics,
    alternatives, failure modes and acceptance criteria. Document the
    implemented/measured/validated/graduated states separately. Maintain the
    ledger and roadmap alongside changes.
19. **Maintainability is a performance feature.** Small cohesive modules,
    explicit invariants, minimal duplication, strict diagnostics and justified
    dependencies. Preserve existing hygiene limits; no unnecessary frameworks.
20. **Learn from Helix without inheriting its constraints.** Before significant
    feature work inspect relevant Helix ADRs, implementations, audits and
    benchmark failures. Reuse evidence, concepts, tests and suitable algorithms;
    redesign around Fastc semantics. Do not port the hybrid runtime wholesale.
    Preserve source provenance and license obligations when reusing code.

## V. Product and ecosystem

21. **Real programs drive priorities.** The existing typed HTTP/JSON/SQLite
    service remains the next practical exit milestone. Do not indefinitely
    postpone modules, interop or tooling to pursue narrower benchmark gains.
22. **Developer experience is a core feature.** Clear diagnostics, consistent
    syntax, formatting, documentation, tooling and inspectable optimization
    decisions are part of the language, not afterthoughts.
23. **A coherent standard library.** One canonical API per concept, clear
    complexity and failure contracts, stable module boundaries, secure
    reproducible packaging. Add scientific, data and UI capabilities in
    coherent layers rather than inflate the core.
24. **Stability is earned.** Version semantic contracts and compatibility
    policy. Do not claim production readiness until acceptance criteria hold.
    Breaking changes require rationale, migration and tests; research may fail.
25. **Ambition without false promises.** Compete with native languages on
    evidence; target broad utility without claiming universal superiority.
    Fastc is the focus. Helix is preserved as reference material.

## Decision order

When goals conflict: defined correctness and safety; security and semantic
compatibility; simplicity and maintainability; measured performance and resource
efficiency; convenience and feature breadth. Never silently weaken a higher
priority to satisfy a lower one. Explicitly specified alternatives may offer
different semantics.

## Feature acceptance checklist

- Concrete user problem and existing mechanism considered.
- Semantics, effects, ownership, failure and compatibility documented in ADR.
- Helix lessons reviewed where applicable; alternatives and dependencies justified.
- Independent success/failure expectations, boundaries and negative tests.
- Applicable full gate, sanitizer and cross-platform evidence; sabotage check
  for new safety gates.
- Performance and memory claims supported by reproducible matched measurements.
- Docs, examples, roadmap and ledger updated; unresolved work identified.
- Experimental changes have a default-graduation or rejection path.

## Immediate application

Complete independent correctness oracle, failure-order and resource-failure
audit, and staged optimization graduation. Continue modules and native interop
toward the existing service milestone. Do not interpret this charter as
authorization to silently revise language syntax, concurrency policy, public
ABI or existing accepted ADRs.

See [design](design.md), [language roadmap](roadmap.md),
[optimization roadmap](optimization-roadmap.md), [research ledger](semantic-optimization-ledger.md)
and [Helix lessons](helix-lessons.md).
