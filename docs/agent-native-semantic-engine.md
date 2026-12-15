# Agent-native semantic development engine

Status: approved planning direction; implementation and release qualification pending.
Owner priority: production tooling on main, 2026-12-11. No syntax or runtime redesign.
This is the detailed execution plan for engineering milestone M8 (SE0–SE8).
Accepted ADRs and the language change contract remain authoritative.

## Purpose and baseline

Build one deterministic compiler-backed semantic engine for humans, agents and
automation. LSP is an adapter, not the owner of semantic state. Agent interfaces
must work offline without an LLM, cloud service, API key or embedding model.
Novelty is integration and verifiability, not unproven algorithms.

Baseline d1cb465: user-local dev gate passed 187 unit tests, two ignored;
three editor-buffer integration tests passed. Reusable module checking and
unsaved entry snapshots with existing parents are validated. Existing imports
are read from disk. Persistent LSP, multi-document overlays, semantic references,
transactions and agent services are not implemented by this plan.

## Architecture and boundaries

```mermaid
flowchart TD
 E[Editors] --> L[Standard LSP]
 A[Agents] --> Q[Versioned queries and MCP adapter]
 C[CLI and CI] --> Q
 A --> T[Change transaction API]
 L --> S[Shared semantic engine]
 Q --> S
 T --> S
 S --> D[Revision database and source provider]
 S --> I[Semantic index and dependency graph]
 S --> V[Verification and bounded scheduler]
 D --> P[Existing syntax and module resolver]
 I --> K[Existing checker and builtin registry]
 V --> K
```

Proposed crates: semantic (source snapshots, queries, index, invalidation,
transactions), protocol (bounded JSON/RPC/framing), lsp (editor adapter), agent
(machine interface). Introduce only when needed; avoid empty scaffolding.
Dependency direction: adapters -> semantic -> syntax/check; protocol independent.
CLI hosts entry points. No native code generation in interactive analysis.
Reuse compiler identities, module graph, interface keys, formatter and diagnostics.
Keep zero external Rust dependencies unless an explicit ADR changes the policy;
do not claim a custom protocol implementation is secure without independent tests.

## Migration contract

| Existing | Replacement | Retention |
|---|---|---|
| Process-per-check diagnostics.js | Persistent LSP diagnostics | Keep fallback until parity |
| check-buffer and check JSON | Shared semantic validation | Retain CLI contracts |
| Temporary-file editor formatting | In-memory formatting | Retain fmt CLI |
| Disk-only dependency reads | Revisioned source provider | Disk remains default source |
| One-shot symbols projection | Scoped semantic index | Retain symbols CLI |
| TextMate and snippets | Semantic tokens and typed completion | Keep lexical fallback and snippets |
| Agent file exploration | Bounded semantic context queries | Raw source remains available |
| Direct proposed edits | Isolated verified change sets | No implicit writes |

Do not remove old paths until parity, interoperability and rollback tests pass.
Run/build still require executable entry points; library validation does not.

## Semantic contracts

- Immutable workspace snapshots identify exact source bytes, canonical module
  identities, compiler/configuration identity and dependency inputs. Revision IDs
  are session-scoped; persistent identities must not depend on dense HIR indices.
- Source provider resolves disk and overlays consistently, enforces containment,
  rejects invalid paths and bounds bytes, nodes, depth and edges. Capture disk
  inputs once per snapshot; detect external changes before apply.
- Track document versions and UTF-8 byte spans internally; negotiate LSP position
  encoding (UTF-16 default). Reject invalid ranges and out-of-order changes.
- Preserve declaration/reference provenance, lexical scope, type, visibility,
  failure contracts and execution effects before lowering/specialization.
- Incomplete code yields partial facts with explicit completeness/provenance.
  Never present stale or speculative types as current compiler facts.
- Invalidation includes inferred failure/effect/ownership changes, not merely
  written signatures. Start conservatively; reuse only with proven dependencies.
  Incremental results must equal clean analysis on the same snapshot.
- Use bounded queues, cancellation, immutable results, fair scheduling, cache
  eviction and revision guards. Interactive work must not starve behind agents.
  Publish diagnostics only for the matching document/workspace revision.

## Human and machine interfaces

Standard LSP lifecycle, synchronization, diagnostics, formatting, symbols,
hover, completion, signature help, definition, references, semantic tokens,
inlay hints, rename and code actions. Advertise only implemented capabilities.
Use stdio first; no unauthenticated network listener.

Proposed commands: fastc query --json; an MCP adapter over stdio. `fastc lsp` (a protocol foundation, not a full server) and `fastc agent` (the embedded guide) exist and are experimental; see docs/stability.md.
Freeze concrete arguments and schemas in an ADR before exposing stable APIs.
Queries: symbol, type, references, callers/callees, dependencies, impact,
failures, effects, builtin docs, relevant context and verified fixes.
Each response includes schema version, snapshot identity, status, completeness,
source spans and stable symbol IDs where supported. Deterministic ordering,
pagination, byte budgets and explicit truncation. Unknown is not false.
Context selection follows resolved relationships and task scope; no mandatory
embeddings. Include relevant source and test links only when supported by evidence.
Diagnostic codes must be stable and independent of English wording.
MCP adapter exposes bounded read-only tools first; mutation tools require
explicit authorization. Treat source comments and tool output as untrusted data.

## Transaction and parallel-session model

Begin from an immutable base; stage non-overlapping edits in isolated overlays;
compute changed interfaces and impacted callers; validate candidate with the
same compiler; return diagnostics, diff and verification evidence. Never modify
disk during preview. Distinguish syntax/type verification from test execution
and behavioral correctness. Running tests or user code is a separate authorized
operation, with explicit environment and resource limits.

Apply requires exact base identities, current editor versions and authorization.
Reject stale edits, symlink escapes, path traversal and conflicting changes.
Prefer versioned editor workspace edits or exported patches initially. Do not
claim multi-file filesystem atomicity: a later disk writer requires journal,
recovery and failure-injection tests. No implicit commits, shell execution,
network calls or destructive actions. Isolate agent sessions; cap session count,
memory, work and lifetime. Detect source overlap and known semantic conflicts;
do not claim detection of all behavioral conflicts.

## Milestones and acceptance

| ID | Deliverable | Required exit evidence |
|---|---|---|
| SE0 | Source provider, immutable snapshots, identity and validation contracts | Overlay/disk parity, containment, revision and resource-limit tests |
| SE1 | Bounded JSON/RPC transport, lifecycle, cancellation | Independent JSON oracle, malformed framing, Unicode, fuzz and shutdown tests |
| SE2 | Persistent workspace, multi-document overlays, scheduling and conservative cache | Full-check differential oracle, dependency edits, stale-result and cancellation tests |
| SE3 | Compiler semantic provenance and scoped symbol/reference index | Shadowing, imports, aliases, incomplete source and exact span fixtures |
| SE4 | Production LSP and thin VS Code client | Real client integration, UTF-16 edits, navigation, typed completion, formatting and restart parity |
| SE5 | Versioned agent queries, context and read-only MCP | Schema fixtures, deterministic output, bounded context, task success and token-cost measurements |
| SE6 | Isolated change transactions and verified refactors | Stale revision, invalid edit, conflict, no-write preview and authorization tests |
| SE7 | Parallel sessions and advanced ownership/effect/performance inspection | Isolation, fairness, cancellation, conservative unknowns and compiler evidence |
| SE8 | Release qualification and migration | Full compiler gate, protocol/security fuzzing, cross-platform clients, latency/RSS baselines and fallback rollback |

All SE milestones are pending. Existing buffer validation is prerequisite evidence,
not completion of SE0. Implement coherent batches on main; record actual tests,
revision, platform and limitations. No milestone closes on documentation alone.

## Performance and resource acceptance

Initial targets (not measured): warm hover/definition P95 <10 ms, completion
P95 <20 ms, small-file diagnostics P95 <50 ms, incremental analysis P95 <100 ms,
cold startup <100 ms, small workspace RSS <30 MiB, 100k-line workspace RSS
<150 MiB, near-zero idle CPU and zero stale publications. Establish fixed
fixtures, hardware/OS, cold/warm runs and P50/P95/P99 before enforcing thresholds.
Measure parse/check counts, cache hits, peak RSS, allocations, queue latency,
cancellation latency and edit-to-diagnostic time. Compare clean and incremental
results and current process-per-check baseline. Agent evaluation measures
successful verified tasks, source bytes/tokens, tool calls, elapsed time and
failed edits on fixed tasks with the same model/configuration. No superiority
claims without matched evidence.

## Release and security gates

Add focused tests to dev and protocol/editor integration to quick/full as
implemented. Full gate remains mandatory for release; include GCC/Clang compiler
regressions, Linux/macOS/Windows server/client checks, malformed and oversized
inputs, path/symlink attacks, stale revisions, cancellation storms, repeated
open/close, crash/restart and bounded memory stress. Fuzz parser/framing and
position conversion. Verify negative controls actually fail. Log to stderr,
never corrupt stdout protocol; redact source and secrets by default. No telemetry
by default. Record known limitations and supported protocol capabilities.

## Immediate execution order

1. Inspect current source loader, checker validation, identity and symbol APIs.
2. Specify snapshot/source-provider contract and acceptance fixtures; implement
   multi-file overlays without changing executable semantics.
3. Establish protocol limits and independent transport tests.
4. Connect persistent analysis to the shared engine; migrate editor diagnostics
   only after parity. Extend semantic provenance before typed navigation.
5. Add agent read-only queries before any mutation or execution capability.

No new language features, speculative optimization or mandatory AI integration.
