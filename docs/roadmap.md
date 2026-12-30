# Roadmap: from kernels to a web service, then mobile

Development is governed by the [foundational principles](principles.md).
The current work queue, from the 2026-12-14 agent trials, is
[next-batches.md](next-batches.md).

The target is a real program, not a feature list: **a JSON API over HTTP/1.1
backed by SQLite, written in fastc, deployed as one static binary.** Every
phase below exists because that program needs it, and the program is the
final exit check.

The five features it needs are strings, maps, C interop, modules and
concurrency. Each phase settles its semantics in an ADR before code, names
the Helix lesson it answers, and ends with checks that can fail.

## Stabilization, and the work it holds (owner decision, 2026-12-25)

New language and library features are on hold: what exists is stabilized
first. Work that continues is fixing defects, reviews, tests,
documentation, and the "Blocks the next level" column of
[stability.md](stability.md). Nothing in the tables below exists unless
its row says so.

To finish on what was built last (exact decimals, ADR 0086 DE1 and DE2's
JSON; property tests, ADR 0101 P1):

| Work | Done when |
| --- | --- |
| Security review by someone who didn't write it: `runtime/src/dec.c`, `std/json.fc`, `std/http.fc`, `std/property.c` | Recorded as [security-guidelines.md](security-guidelines.md) section 8 asks, before the merge to `main` |
| AArch64 | The `aarch64` workflow passes with decimals and property tests |
| Decimals in the self-hosted checker, which skips files that use them | `scripts/self-host-bodies.sh` skips none for decimals |

Held until the owner takes the hold off, in this order:

| Work | Where it is decided | State |
| --- | --- | --- |
| Decimals as JSON strings, where a type asks for it | ADR 0086 Revision 2 | Proposed; the owner decides |
| The field's name in a JSON type error, for every type | ADR 0086's table asks for it; std.json gives the byte position | Not built |
| PostgreSQL `numeric` and SQLite's mapping, both exact | ADR 0086 DE3, DE2 | Accepted; refused when compiling today |
| Decimals past 38 digits; in path parameters and arrays of query parameters | ADR 0086 DE2; the rest undecided | Not built |
| Exact `split` and `allocate`, minor units | ADR 0086 Revision 2 | Proposed |
| Shrinking a failed property test's input | ADR 0101 P2 | Not built |
| A `transaction` in a function called from inside another block (a savepoint of its own), its errors caught by the caller; refused today (`transaction.caught_statement`) | ADR 0084; needs a revision: the checker must see that the callee's block undoes what failed | Not built; write the nested block where it is called |
| std's own C functions (`std.crypto`'s `same`, `sha256`) called inside a `region`; refused today, as C may keep what it is given | ADR 0067 O5; needs a declaration that a C function keeps nothing, and a security review | Not built; call them outside the region |
| Secrets wiped from memory when freed (`Secret[T]`, std.auth's derived keys, their base64 text). Today only std.crypto's own buffers are wiped, as [ADR 0061](adr/0061-authorization.md) says | A later ADR (`SecureBytes`): every copy, growth and early exit must be covered | Not built |
| TLS and mutual TLS in std.http; until then a proxy ends TLS | None yet | Not built |
| Authenticated encryption, SHA-3 and constant-time selection in std.crypto | None yet; needs an independent review | Not built |
| `i128`, `u128`, `f32`, arrays of a fixed size, generic operators | [numerical-computation-roadmap.md](numerical-computation-roadmap.md) for the numeric types; the rest undecided | Not built |
| Files read and written in parts | [standard-library-roadmap.md](standard-library-roadmap.md) | Not built |
| Units and dimensions: money by currency, quantities by unit | None yet; money is row 9.3 of [next-batches.md](next-batches.md) | Idea; needs an ADR |
| A double-entry ledger package, replay and audit | Rows 9.6 to 9.8 | Not built |
| Function contracts | ADR 0128 | Proposed |
| Consistency fixes: the order of `in` and `+=`, `== none`, functions of a module as values | [ADR 0133](adr/0133-consistency-fixes.md) | Rules settled; not started |
| Everyday code: ranges with `in`, the missing array methods, map defaults, patterns with `else`, spread in arrays and maps; `todo` after a trial | [ADR 0131](adr/0131-everyday-code.md) | Proposed; each form passes a reading test before it is built |
| `mut` written at the call, for an argument the call may change | [ADR 0132](adr/0132-mut-at-the-call.md) | Proposed; breaks programs, so before 1.0 or not at all |
| Uncertainty and tolerances, and floating-point results that repeat across machines, for science, medicine and aerospace | None yet | Idea; no certification of any kind is claimed |
| Post-quantum cryptography | None yet | Idea; needs an ADR and an independent review |

The rest of the queue in [next-batches.md](next-batches.md) (B8 to B12)
is held with it, except its defect and assurance rows.

## Standard library expansion (SL0–SL12)

The [standard library and agent-native roadmap](standard-library-roadmap.md)
tracks mathematics, text/Unicode, collections, JSON, encodings, system I/O,
time, networking, security, developer tooling and official integrations with
explicit acceptance gates. It runs alongside existing compiler and concurrency
milestones; accepted ADRs remain authoritative.

## Distributed infrastructure and native package roadmap (DI0–DI12)

Owner-directed ecosystem expansion, 2026-12-13. **Proposed roadmap, not
accepted language semantics or shipped packages.** Names below describe
roles, not reserved module names. Existing ADRs and O1–O6 remain
authoritative; RI1 follows O3. Each new public contract requires its own
ADR and evidence. This roadmap doesn't widen the current implementation
scope: O2–O6 and RI1 come first and aren't interrupted by it.

### Architectural boundaries

- **Libraries and packages, not language features.** Messaging, streams,
  workflows, consensus, caches and storage engines are packages written in
  Fastc. The compiler or language gains a feature only when it is general
  purpose, useful well beyond one package (ownership facts, scoped values,
  resumable functions), accepted in its own ADR, and shown by measurement
  to be needed. The aim is a language in which a better workflow engine,
  broker or event log can be written, not one with any of them built in.
- **Independent deployment.** Each package can be used on its own. It
  depends only on the shared primitives it uses (DI2's I/O, DI3's
  storage), never on a broker, scheduler, cluster or collector it doesn't
  use: a program using the cache package doesn't link the messaging one.
- **Interoperability.** Where justified, packages speak established
  protocols (RESP, NATS's or Kafka's client protocols, PostgreSQL's wire
  protocol, OpenTelemetry), so applications written in other languages can
  adopt one Fastc component at a time. Compatibility is claimed only for
  the protocol versions a conformance suite tests.
- **Dependencies.** Prefer Fastc implementations where practical, but
  never give up security or correctness to remove a dependency: TLS and
  codecs may use audited native libraries, under the native dependency ADR
  below.

### Prerequisites

These are decisions, not work items. Each is required before the stages
that name it.

- **Scoped resources (ADR 0062 §6, ADR 0067 O5).** No database
  transactions, tenant-scoped connections or secret memory until ADR 0062
  §6's scoped-values ADR is accepted and ADR 0067's O5 enforces escape as a
  checker rule. This gates DI9's transactional storage, DI10's scoped
  transactions and pools, and DI12's tenant isolation. A connection pool
  must enforce resource lifetimes: no connection, transaction or cursor
  outlives its scope, and no connection returns to the pool holding another
  tenant's open transaction, session settings, prepared statements or
  credentials. Pooled state is reset or the connection discarded between
  tenants, with tests for cross-tenant leakage.
- **Native dependencies.** A separate accepted ADR governing native package
  dependencies: C shims in packages (ADR 0051 leaves them undecided; ADR
  0042 allows them only in std, in v1), ABI compatibility, reproducible
  builds, provenance, licensing and security auditing. Until it exists,
  packages reach C only through system libraries with `extern` and `link`
  (ADR 0042). Required for DI0, and before any package bundles C code.
- **Package management (ADR 0053, proposed).** ADR 0053 accepted,
  implemented and validated before production-grade infrastructure
  packages are distributed. Until then, experimental packages are used from
  git commits, as ADR 0051 allows.
- **One milestone per shared capability.** Sockets, DNS, TLS, the HTTP
  client, files, clocks and entropy belong to SL6–SL8 of the
  [standard library roadmap](standard-library-roadmap.md); the PostgreSQL
  client and official integrations to SL11; read-only mapping to ADR
  0066's S4. DI stages build on those milestones and are accepted against
  their exits rather than repeating the work.

| Stage | Deliverable | Required exit evidence |
|---|---|---|
| DI0 | Package and platform contracts | ADR 0053 accepted, implemented and validated; the native dependency ADR accepted; pinned content and native dependency provenance, reproducible builds, capability declarations with explicit OS enforcement limits, versioned wire/storage schemas, compatibility fixtures, Linux x86_64 and aarch64 qualification |
| DI1 | Ownership and execution | ADR 0067 facts, RI1, ADR 0066 borrowing/regions/pools as needed; ADR 0062 §6 scoped values through O5 before any scoped resource; production continuations with general CFG, typed failures, cancellation and cleanup; direct calls pay no scheduler cost; bounded admission, timers, backpressure and safe multicore transfer; sanitizer and race tests |
| DI2 | Systems I/O and security | Sockets (TCP/UDP/Unix, nonblocking), DNS, TLS with certificate validation, clocks and entropy accepted against SL6–SL8's exits, which own them; beyond those: scatter/gather I/O, bounded buffers, file sync and directory sync, atomic replacement, read-only mapping (ADR 0066 S4); platform-specific guarantees documented; fuzz parsers and test partial I/O |
| DI3 | Shared storage package | Checksummed framed append log, segmented files, sparse indexes, bounded recovery, explicit durability levels, snapshots and compaction; crash injection at every persistence boundary, torn writes, disk-full and corruption tests |
| DI4 | Pulse-like messaging package | Typed pub/sub, wildcard subjects, request/reply, queue groups, bounded fan-out, slow-consumer policies, authentication and subject ACLs; client protocol compatibility (e.g. NATS) only where justified, with conformance tests; distinguish ephemeral delivery from durable acknowledgements; load and overload tests |
| DI5 | Cluster package | Proven consensus protocol (evaluate Raft), durable term/vote/log, quorum commit, fencing, membership changes and snapshot installation; model-check safety and simulate partitions, clock skew, restarts and stale leaders; no acknowledged committed data loss within declared fault model |
| DI6 | Stream-like event log package | Partitioned replicated log, per-partition ordering, offsets, consumer groups, rebalancing, retention, compaction, batching, idempotent producers; wire compatibility (e.g. Kafka) only where justified, with conformance tests; fencing and offset recovery tests; no global order claim |
| DI7 | Flow-like durable workflow package | Versioned explicit state machines first, durable timers/signals, activity leases, retries, cancellation, compensation, idempotency keys and transactional outbox; crash/replay tests at every transition, deterministic time/random inputs, history and checkpoint migration |
| DI8 | Compiler-aware durable execution | Only if DI7's library-level state machines show the need, and then as a general resumable-function capability, not a workflow feature: separate ADR for deterministic effects and resumable lowering; persist only proven live serializable values with stable schema and resume identities, never raw pointers/handles; replay oracle, deployment version routing and migration tests; ordinary functions remain unaffected |
| DI9 | Cache and embedded data packages | Bounded TTL cache, eviction, packed indexes, collision-safe key comparison, typed values, optional persistence and RESP interoperability; embedded ordered KV, and transactional storage only after crash-safe foundations and the scoped-resources prerequisite; memory pressure and recovery tests |
| DI10 | Integration packages | On SL8 and SL11, which own the HTTP client, TLS and the PostgreSQL client: connection pools that enforce resource lifetimes and leak no state across tenants, scoped transactions after ADR 0062 §6 and O5, outbox/inbox, job queues, rate limiting, metrics/tracing and durable audit distinct from operational logs; protocol conformance and security tests |
| DI11 | Compute and application packages | ADR 0064 tensors/frames/parallel kernels; image and signal processing, vector search, numerical solvers, ML inference and later AD/training, application framework, CLI and mobile bindings; each requires independent numerical/protocol oracles and resource budgets; GPU/quantization separate decisions |
| DI12 | Qualification and operations | Mixed-workload soak, rolling upgrades, backup/restore, observability, quotas, tenant isolation (after the scoped-resources prerequisite), certificate/key rotation, dependency audit, disaster recovery, operator docs and reproducible matched competitor benchmarks |

### Shared contracts and execution quality

- Delivery semantics are explicit: ephemeral best effort, durable at-least-once,
  or deduplicated processing within a named transactional boundary. Arbitrary
  external effects are never promised exactly once. Acknowledgements distinguish
  accepted, locally persisted and quorum committed. Workflow activities require
  idempotency or reconciliation; compensation can itself fail.
- Bounded queues, payloads, subscriptions, retries, decompression, connections,
  disk use and per-tenant resources; cancellation and deadlines propagate.
  Overload has a documented rejection/backpressure policy, never silent
  unbounded growth. No mandatory GC, scheduler or broker in unrelated binaries.
- Security by default: authenticated encrypted remote transport, least privilege,
  tenant isolation, secret-safe logs, bounded parsing, signed/provenanced
  releases where supported. Use reviewed cryptographic implementations, not
  novel cryptography. Document trust and threat models.
- Use ADR 0067 ownership facts and ADR 0066 resource contracts for hot paths;
  prove lifetimes of borrowed network/storage buffers, preserve destruction
  order, and measure copies, allocations, RSS, CPU, instructions and tail
  latency via RI0 extensions. Unknown safety facts fail closed.
- Separate portable APIs from OS-specific backends; evaluate readiness and
  completion mechanisms on evidence. No blanket zero-copy or real-time claims.
- Package tooling: typed API discovery, examples, LSP/agent metadata, protocol
  schemas, migration notes and negative fixtures in the same batch under the
  language change contract. Experimental/Preview/Stable per ADR 0065.
- Promotion: [ADR 0070](adr/0070-preview-and-the-road-to-stable.md)
  (accepted 2026-12-15; batch 1's 15 items Preview, clean-checkout gate at `e36d129` below) audited the 59 items experimental
  at `6bf8bbb`. 23 go to Preview after shared fixes, and the rest wait
  on named blockers. Stable needs a second target, aarch64, item by
  item.
- Compare messaging against NATS Core and JetStream separately, streaming
  against Kafka, workflows against Temporal, cache against Redis/Valkey and
  storage against appropriate embedded engines. Match payload, fan-out,
  replication, fsync, acknowledgement, batching, security, hardware and load;
  record p50/p95/p99/p99.9, throughput, CPU, peak RSS, disk amplification,
  recovery time and correctness. Use repeated interleaved runs and report
  inconclusive results; no superiority claims without evidence.
- Fault harness: deterministic simulation, independent reference models,
  property tests, fuzzing, ASan/UBSan and TSan where applicable, process kills,
  network partitions, duplication/reordering, disk failures, clock changes,
  upgrade compatibility and sustained overload. No production promotion with
  unresolved safety or durability defects.

### First vertical slice

After the relevant DI1/DI2 prerequisites, deliver a single-node durable job
queue backed by DI3: submit typed job, persist, lease, execute, acknowledge,
retry and recover after kill. Demonstrate a payment-like workflow with a mock
idempotent ledger and outbox, including crash between external effect and
acknowledgement. Then add ephemeral messaging, replication, partitions and
durable workflow orchestration in separate qualified slices. Independent
packages may proceed in parallel once their own prerequisites are satisfied.
Do not interrupt the current ownership implementation or claim completion of
any dependency from this roadmap alone.


## Semantic intelligence and agent tooling (AE0–AE10)

Proposed implementation sequence; not a shipped agent runtime. Extend the existing
semantic workspace and native LSP rather than building another checker.
Keep the compiler authoritative, offline by default, and dependency-light.

| Stage | Exit evidence |
|---|---|
| AE0 | Versioned agent discovery projected from capabilities; deterministic schema fixtures, help and status consistency |
| AE1 | Shared bounded semantic query API over admitted document snapshots; explicit incomplete results, generation and compiler identity |
| AE2 | Checked completion, hover, signatures, definitions and references; UTF-16, shadowing, imports, generics and invalid-source fixtures |
| AE3 | Project graph, public API and dependency queries; no implicit package fetch, stable source identities, invalidation on dependency changes |
| AE4 | Structured diagnostics and compiler-backed fixes; recheck candidate edits, reject stale or ambiguous edits |
| AE5 | Symbol-scoped context, signatures and relevant diagnostics with byte/item budgets, pagination and explicit truncation; measure token savings against full-source baseline |
| AE6 | Ownership and resource queries using ADR 0067 facts, security constraints and RI0 evidence; distinguish observations from proven optimizations |
| AE7 | Versioned edit proposals, preview, explicit apply authorization, conflict checks, atomic per-file replacement and rollback/recovery contract; no implicit build/run |
| AE8 | Incremental session caching keyed by source, dependencies, compiler and configuration; bounded memory, cancellation and stale-result tests |
| AE9 | Native VS Code integration and optional MCP adapter sharing query contracts; workspace trust, no implicit execution or network access |
| AE10 | Large-project and adversarial fixtures, deterministic replay, p50/p95 latency, peak RSS, context bytes, correctness and task completion comparisons; no promotion without validation |

Read-only discovery must never execute user programs, fetch packages or modify
source. Treat source comments and tool output as untrusted data, not agent
instructions. Never expose environment secrets or read outside admitted roots.
Do not silently reuse stale semantic results. Keep lexical fallback explicitly
labelled. Resource reports must use the same checker-owned facts as the compiler.
No LLM, embedding model or vector database is required for core tooling.
External agents own reasoning and execution authorization. New protocol and
editing contracts require review before promotion under ADR 0065.

### Offline cold-start agent qualification (mandatory AE exit criterion)

An agent with no prior Fastc knowledge must be able to develop applications
using only a local checkout, installed compiler, local toolchain and checked
examples. No internet, external documentation, model fine-tuning or retrieval
service may be required. External package sources must already be cached or
vendored; unavailable dependencies must be reported rather than fetched.

Provide a discoverable local catalog of checked examples, API signatures,
language semantics, failure modes, security constraints, project layouts and
composition recipes. Derive signatures and capability status from compiler
authorities rather than duplicating them. Include advanced end-to-end examples
for typed HTTP, SQLite, authorization, secret-safe logging, financial
reconciliation, parsers and numerical algorithms. Clearly identify missing
capabilities and avoid examples relying on proposed syntax.

Qualification: give a fresh agent only the checkout path and a task specification,
disable network access, and measure build/test success, hidden behavioral and
security tests, unsupported API inventions, context bytes, tool calls and
resource regressions. Include multi-file applications, failure recovery and
maintenance of existing code. Use deterministic scripted discovery tests in CI
and separate model-based evaluations; do not claim universal agent success.
Require the offline evaluation before promoting agent tooling beyond Preview.

### Recipe coverage contract

Every new language or standard-library capability must include a discoverable
offline recipe or a documented reason it needs no standalone recipe. Systems
slices S2–S9 and ownership slices O2–O6 require positive and rejection examples
with resource evidence where applicable. Never embed proposed syntax as
runnable source. Track coverage against the compiler capability registry;
qualify recipes with check, behavioral tests and relevant debug/resource gates.

## Production tooling priority (2026-12-11)

The [agent-native semantic engine](agent-native-semantic-engine.md) is the current
owner-directed implementation sequence (engineering M8, SE0–SE8). It shares
compiler semantics across LSP, agent queries and verified change transactions.
Start with immutable snapshots and source providers; retain existing CLI and
editor fallback until parity. The application and concurrency roadmap remains
open; historical priorities below are not the immediate execution order.

## Concurrency status (2026-12-17)

[ADR 0107](adr/0107-structured-concurrency.md) assigns the scheduler to C2,
PostgreSQL suspension to C4 and language syntax such as `parallel` to C3.
Since 2026-12-17 std.http runs a handler that can suspend as a request
task in its own loop (ADR 0107's *C2 implementation record*); a handler
that can't is called as before. The engineering branch adds per-worker
admission limits, frame reservations and deadline responses. The [internal Linux adapter](parallel-selfhost-execution.md)
is research and std.http doesn't use it. The ordering here supersedes older release plans below.

Data parallelism: [ADR 0117](adr/0117-std-par.md) (accepted for P0–P2
on 2026-12-19) designs `std.par`, the
`std.par` of ADR 0064 section 7: parallel maps, reductions over a fixed
tree, buckets, state-vector butterflies and rows, with results and
failures identical at any thread count, a pool of OS threads separate
from the C2 scheduler, no atomic reference counts, and slices P0–P5
benchmarked against rayon and OpenMP. Slices P0 and P1 are implemented
(experimental): `par.map`, `map_indexed`, `tabulate`, `sum`, `reduce`
and `map_reduce` over plain values, the pool, `FASTC_THREADS` and the
small-input cutoff. Only programs that import `std.par` start threads;
P2–P5 are pending.

## Progress at v0.2.9 (2026-12-16)

Released in v0.2.9 (all experimental):

- **Arrays** ([ADR 0110](adr/0110-arrays-and-bytes-for-numeric-code.md)):
  A1, in-place `xs.sort()` and `xs.sort(a..b)` by `<`, a typed introsort
  per element type with no copy; recipe `bucket_counts`. The rest of
  ADR 0110 is still to come.
- **Imports** ([ADR 0111](adr/0111-grouped-imports.md)):
  `import std.{http, json}` and project folders, one level, written out
  by the loader; the Fastc loader port matches.
- **Options** ([ADR 0099](adr/0099-process-options.md), amended):
  `--help` and `usage[T](program)`.
- **Security**: std.sqlite connections reach only their own database;
  Actions pinned by commit, a fixed release toolchain and build
  attestations; a security workflow on every pull request.
- **Fixed**: a `std.memory` block a loop reads is freed when its task is
  cancelled at `sleep` (ADR 0107 C1).

Next:

- the rest of ADR 0110 (bytes and numeric arrays);
- C2 scheduler and HTTP integration, followed by C4 and C3 under ADR 0107;
- HTTP hardening tests and per-worker output budgets;
- PG2, DB7, T4 (pending ADR 0101's acceptance), NB0 builtins;
- SH4f's remaining steps (since this release, SH4c, SH4d and SH4e,
  modules, reached parity, and SH4f's first six steps, `extern`
  blocks, `builtin` marks, type clauses, interfaces with operator
  constraints, logs with panic holes, and layouts, bytes,
  std.memory's blocks and regions, and its seventh step's first part,
  explicit type arguments).

## Progress at v0.2.8 (2026-12-16)

Released in v0.2.8 (all experimental):

- **PostgreSQL** ([ADR 0084](adr/0084-postgresql.md)): PG3a to PG3c,
  `transaction` blocks with Revision 2's isolation forms, savepoints,
  checked row locks and per-block `lock_timeout` and `statement_timeout`;
  `SqlError.CommitUnknown` when a COMMIT's outcome can't be known.
- **Concurrency** ([ADR 0107](adr/0107-structured-concurrency.md),
  accepted): C1, functions that can reach `sleep` compile to stackless
  resumable frames, with cancellation at every resume point, sync
  contracts and `explain resources`. This release runs one root task.
- **Arrays** ([ADR 0108](adr/0108-array-ends-and-flatten.md)): `first`,
  `last` and `flatten`.
- **Security**: std.http answers climbing route values, NUL paths and
  unsendable headers instead of ending the worker, and bounds each
  connection; std.fs refuses NUL paths; package revs must name commits
  and every locked package's dependencies are checked. A security policy,
  guidelines and roadmap. Regression and adversarial tests for the HTTP
  limits, and the kqueue path, are still to come.
- **Self-hosting** ([ADR 0097](adr/0097-self-hosted-checker.md)): SH4c's
  first five steps (calls, method calls, lambdas, function types,
  generics) and SH4d's first step (declared failure).
- **Native code generation** ([ADR 0096](adr/0096-native-code-generation.md)):
  NB0 slices 5 to 8 (research, unused by the shipped compiler).
- `[package] entry`, `std.process.env` and `env_secret`.

Next:

- C2 scheduler, then C4, C3 (`parallel` blocks) and the rest
  of ADR 0107's slices, each promoted only when its acceptance gate passes;
- HTTP hardening tests (rejections, limits, slow and stalled peers,
  saturation) and per-worker output budgets;
- PG2 and the rest of PostgreSQL (pools, single-row mode, cancellation);
- DB7, prepared statement slots;
- T4, property tests ([ADR 0101](adr/0101-property-tests.md)), pending
  acceptance;
- SH4c's last steps and SH4d's inferred error sets;
- NB0's common builtins, then maps;
- time zones for std.time.

## Progress at v0.2.7 (2026-12-15)

Released in v0.2.7 (all experimental):

- **Time** ([ADR 0106](adr/0106-std-time.md)): `std.time`, the wall clock,
  a monotonic clock, durations, RFC 3339 and UTC calendar fields; time
  zones other than UTC are not included yet.
- **Native code generation** ([ADR 0096](adr/0096-native-code-generation.md)):
  NB-B, large release builds optimized at link time over every core
  ([ADR 0104](adr/0104-parallel-release-builds.md)); NB-C measured; NB-D,
  stores in range loops without bounds checks; NB0 slices 3 and 4 in
  `crates/nir` (research, unused by the shipped compiler).
- **Self-hosting** ([ADR 0097](adr/0097-self-hosted-checker.md)): SH4b's
  fourth to sixth steps, `match` and patterns, unpacking and tuple
  assignment, map literals and slices; [ADR 0105](adr/0105-position-independent-code.md)
  (proposed) for position-independent generated C.
- **Fixes** from application use: subfolder files checked alone resolve
  imports from the project root; `fastc check` of a library without
  `main`; route tables and OpenAPI through `same_origin`, `cors`, `mount`,
  `through` and wrapping functions; empty `[]` in test cases; the renamed
  `SqlError` variant.

Next:

- PG2 and the rest of PG3 (pools, single-row mode, cancellation), PostgreSQL's remaining slices;
- DB7, prepared statement slots, which must beat the text cache;
- T4, property tests ([ADR 0101](adr/0101-property-tests.md)): P1 is built
  (unreleased, experimental); P2, shrinking, is next;
- SH4c's last steps, calls of overloaded and generic functions, and
  SH4d's inferred error sets;
- time zones for std.time;
- the remaining map slices.

## Progress at v0.2.6 (2026-12-15)

Released in v0.2.6 (all experimental):

- **Native data** ([ADR 0083](adr/0083-native-data.md)): DB0–DB6 and the
  engine seam DB-E. `std.sql` holds the engine-neutral names (`SqlError`,
  `Sql`, `Value`, `Text`, …), and queries are checked against the schema,
  with transactions and table records.
- **PostgreSQL** ([ADR 0084](adr/0084-postgresql.md)): PG1, `std.postgres`
  behind the same checked queries.
- **UUIDs** ([ADR 0100](adr/0100-std-uuid.md)): U1–U5, `std.uuid`, every
  RFC 9562 version natively.
- **Tests** ([ADR 0093](adr/0093-test-failures-cases-output.md)): T1–T3,
  failure messages, test cases and test output.
- **Self-hosting** ([ADR 0097](adr/0097-self-hosted-checker.md)): SH4a and
  SH4b's first three steps (see below).
- **Native code generation** ([ADR 0096](adr/0096-native-code-generation.md)):
  NB0's first two slices, and NB-A as `--fast`
  ([ADR 0103](adr/0103-fast-builds.md)).
- **Maps** ([ADR 0098](adr/0098-map-header.md)): the first slices of the new
  map header.

## Self-hosting (SH0–SH10, research)

[ADR 0071](adr/0071-self-hosting.md) (proposed 2026-12-14) ports the compiler to
Fastc one component at a time under `compiler/`, each slice accepted on exact
parity with the Rust component, a gate stage and recorded timings; Rust stays
wherever it is faster. SH1, the lexer, is at parity on 362 files and, rewritten on
[ADR 0073](adr/0073-mut-parameters.md)'s `mut` parameters (now Preview),
lexes faster than the Rust lexer (88 against 128 ms for 20 passes,
informal); it replaces nothing. Its drivers read files named on the command line
through `std.fs` and `std.process` ([ADR 0074](adr/0074-std-fs-process.md);
std.fs now Preview, std.process experimental), which closed the argument and file gaps it found. SH2, the parser, is designed in
[ADR 0072](adr/0072-self-hosted-parser.md) (proposed): a flat node arena,
the parser state one `mut` parameter. SH2a, its types, patterns and
expressions, gives the Rust parser's trees and diagnostics on 11,635
fragments (gate stage) and parses them faster (about 215 against 300 ms or more for 20
passes, informal). SH2b adds statements and blocks at the same parity (13,108
fragments); it led to values from `match` block arms and `truncate`
([ADR 0075](adr/0075-match-block-values.md), now Preview). SH2c adds
declarations, views and the structural budget: every Fastc source parses as a
whole file with the Rust parser's tree and diagnostics (20,835 fragments, 502
files), before views are expanded; it led to array membership,
`x in xs` ([ADR 0090](adr/0090-array-membership.md), now Preview). SH3, the
formatter, diagnostics and module loading, is designed in
[ADR 0091](adr/0091-self-hosted-syntax-services.md) (proposed); SH3a renders
diagnostics, their JSON and suggestions as Rust does on every source (gate
stage, slower than Rust), and SH3b formats every source and four unformatted
variants of it as Rust does (gate stage, faster, informal), and SH3c's pure part
parses module paths, orders import graphs and resolves module-level names as
Rust does, and its loader reads a project's module graph as Rust does (gate
stages); SH4, the type checker, is designed in
[ADR 0097](adr/0097-self-hosted-checker.md), SH4a collects declarations
as Rust does, and SH4b checks the core of function bodies
(statements, operators, literals, `print` and `panic`; then arrays,
tuples, indexing, fields, places, `for` over arrays and `if let`; then
building records and variants and `with`; then `match` and patterns,
with exhaustiveness and unreachable arms; then unpacking and tuple
assignment; then map literals and slices) as Rust does, and SH4c's
first step checks calls of the program's own functions, with named
arguments, defaults and `mut` arguments, its second method calls,
its third lambdas and the array methods taking them, its fourth
function types, specialized parameters and function values, and its
fifth the bodies of generic functions and generic types; SH4d's
first step checks functions declaring their errors, with `fail`, `?` and
`catch`, as Rust does (gate stages). Later steps reached parity too:
SH4c's calls of generic functions and of functions sharing a name,
SH4d's inferred and open error sets, SH4e's module graphs and qualified
names, and SH4f's first five steps (`extern` blocks, `builtin` marks,
type clauses, interfaces and operator constraints, logs and panic
holes) and its sixth (layouts and bytes, std.memory's blocks, regions), and the first part of its seventh (explicit type arguments). SH4 work led to `a.min(b)` and `a.max(b)`
([ADR 0092](adr/0092-min-max.md), now Preview) and to assigning
tuples to existing variables and places, `(a, b) = (b, a + b)`
([ADR 0102](adr/0102-tuple-assignment.md), now Preview).

A proposal to replace GCC with a native backend (NB0–NB9) was measured
first: on the self-hosted parser, 8.3 s of a 9.3 s cold build is GCC's
optimizer at `-O3`, and reading the generated C is 0.18 s of it.
[ADR 0096](adr/0096-native-code-generation.md) (accepted as research; at first nothing
implemented) orders a fast unsanitized development build and parallel C
units ahead of a typed low-level IR (NB0) and native code; the C backend
and GCC stay. A review asked whether Fastc's facts could replace GCC's
work: alias and range analysis is about 15% of GCC's `-O3` time on that
program, so NB-D first emits those facts into the C and measures them. ADR 0096 was accepted as a research
direction the same day. NB0's first prototype (`crates/nir`, research) lowers
int-and-bool functions to a fact-carrying IR, verifies its one proof rule and
runs them spliced into the C backend's output on 17 programs under GCC and
Clang. It found that the C backend reported the wrong one of two overflowing
operands under GCC (C's unspecified argument order, against the spec's
left-to-right rule) and let a call run before a panic to its left; both are
fixed (golden tests `panic_operand_*`). NB-A shipped as
`fastc run --fast` and `fastc build --fast`
([ADR 0103](adr/0103-fast-builds.md), experimental): `-O0`, no sanitizers,
the release runtime, the same behaviour; the parser's build drops from about
8.6 s to 1.8 s with the runtime cached. NB0's second slice adds read-only
`[int]` parameters and a bounds proof (`InBounds`, re-proved by the verifier,
whose loop reads then skip `fc_idx`); it reaches 12 of the repository's 134
single-file functions, up from 9, because most array code builds arrays.
The third slice (ADR 0096 section 10) adds the arrays a function owns:
literals, `push`, stores, copies and array results, with explicit releases
the verifier checks; 22 of the 134, and every program frees each array once
in a debug build with its NIR functions. The fourth (section 11) adds `float`
and arrays of floats and bools, matching the C backend's rounding and its NaN
checks; only 24 of the 134, because those functions' next refusals are strings
and records. The fifth (section 12) adds `str`: literals, interpolation with
format specs, comparisons, the plain string methods and `[str]`, owned and
released like arrays; 31 of the 134. The sixth (section 13) adds records
of those types and arrays of records, built, read and changed field by
field (`xs[i].f = v` included), released through the C backend's own
release functions; 40 of the 134. The seventh (section 14) adds functions
that fail with one record error type, `fail`, `?` and `catch`, with the
error-return trace written as the C backend writes it; 47 of 128 (one
program left the count when it began importing a module). The eighth
(section 15) adds `map`, `filter`, `reduce`, `any` and `all` as checked
loops and `print` of several values; 61 of 128. Without the C backend's
fusion and reuse in place, NIR's loops ran up to about 1.5× slower where
those apply (informal).
NB-B ([ADR 0104](adr/0104-parallel-release-builds.md)) measured splitting a
program's C into parallel units (3.2 s at four units, but its programs ran
5–8% slower) against GCC's own parallel link-time optimization (2.65 s, no
run-time cost), and kept the second for release builds with at least 1 MiB of
function C: the self-hosted parser builds in 3.5 s instead of 8.2 s.
NB-C (ADR 0096 section 8) found nothing that dominates the release build: the
largest function is 5% of the machine code and reading the C is 0.18 s, so
emitting less C would not make it much faster.
NB-D (ADR 0096 section 9) found `restrict` changes nothing, but that stores in
range loops kept a bounds check their reads had lost; the C backend now drops
it the same way, and a vector kernel runs 1.9× faster.
ADR 0118 (2026-12-19, after a report that numeric loops were slower than Rust)
extends that copy to indices affine in the loop variable (`g[y * w + x - 1]`,
`z[k * n + i]`) and their arithmetic, and checks `s += xs[i]` sums once per
block: a grid stencil now runs as fast as C and Rust, an int sum 1.6–1.9×
faster, and a dense eigensolver retires 2.2× fewer instructions, level with
Rust in time; loops writing arrays get `restrict` pointers behind one overlap
test, so GCC vectorizes loops touching many arrays (`bench/loops/`).
ADR 0120 (2026-12-19, after a request for complex numbers, vectors and
matrices modulo p in numeric code) gives records and sums `+ - * / %` and
unary `-` through functions named `add`, `sub` and so on in the type's
module, and the constraints `Add` to `Neg` for generic code (experimental);
a complex kernel written with operators compiles to the same inlined
arithmetic as one written on the fields.

ADR 0124 (2026-12-19) checks two-level loop nests once, trusts indices masked
into bounds (`counts[code & mask]`), checks histogram increments with one pass
over the elements, and outlines loop copies into helpers with `restrict`
parameters: the k-mer counter retires fewer instructions than C (GCC) or level
with it (Clang), and the eigensolver loops come within 1.5% of C.

## Where we were (2026-12-09)

| Phase | State |
|---|---|
| 0: tuples, sized integers, lambdas, `for (k, v)` | **Done** (ADRs 0005–0007) |
| 1: strings and bytes | **Done** (ADRs 0002, 0009–0012) |
| 2: maps | **Done** (ADRs 0003, 0013) |
| 2A: semantic optimization and adaptive collections | Proposed / experimental Accepted 2026-12-12: [ADR 0059](adr/0059-resource-efficiency.md) makes resource efficiency a compiler objective; first steps RI0 (measure CPU time, peak memory and allocations), RI1 (fusion over record arrays) and RI2 (`fastc explain resources`). RI0 implemented 2026-12-13: `bench/resources.py` records time, CPU, peak RSS, page faults, size, perf counters and, from a `FC_RESOURCE_METRICS` build, allocations, bytes, peak live bytes, retains, releases and copy-on-write clones, plain and optimized; counts run in the gate; first record in [the resource baseline](performance/2026-12-13-resources-baseline.md). RI2's first form implemented 2026-12-13 as ADR 0067's O1: `fastc explain resources` (experimental). RI1 implemented 2026-12-14 as ADR 0067's slice RI1 (experimental, over any element type): pipelines ending in a reduction run as one loop, and the report lists them, fused or kept with the reason. |
| 3: modules | Exit met 2026-12-11 ([ADR 0041](adr/0041-finishing-modules.md)): qualified names, located import errors, module round trip of every golden, error goldens. `std` followed in phase 4; packages in [ADR 0051](adr/0051-packages.md) (experimental, 2026-12-12); `fastc test` with `test` blocks and `assert` in [ADR 0052](adr/0052-tests.md) (experimental, 2026-12-12); names and versions proposed in [ADR 0053](adr/0053-package-versions.md) |
| 4: C interop | [ADR 0042](adr/0042-c-interop.md) and [ADR 0043](adr/0043-std-modules.md) (`std` names) accepted; module ADRs [0044 `std.net`](adr/0044-std-net.md) and [0045 `std.sqlite`](adr/0045-std-sqlite.md) accepted. `std` loading implemented. `extern` blocks implemented: scalars, `cstr`, byte buffers, handles, `out`, `const`, links and header checks. `std.sqlite` and `std.net` implemented (experimental; `std.net` tested on Linux only), with goldens under the sanitizers and the deliberate-mistake test, which is this phase's exit check. Left: the cache key additions (ADR 0042 section 7) |
| 5: concurrency | [ADR 0107](adr/0107-structured-concurrency.md) structured concurrency accepted 2026-12-15 (slices C1, C2, C4, C3, C5, C6, C7 in that order). Slice C1 implemented 2026-12-15, with no syntax and nothing promoted: every function that can reach std.time's `sleep` is compiled to a stackless frame that suspends there, with one root task; the golden suite prints the same with every function lowered so, under GCC and Clang, and cancelling at every resume point cleans up once. C2 has [request tasks, limits and internal scheduler tests](parallel-selfhost-execution.md) on the engineering branch. Data parallelism (`std.par`): [ADR 0117](adr/0117-std-par.md) accepted for P0–P2 on 2026-12-19; P0 and P1 (maps and reductions on a pool of OS threads, the same results at every thread count) implemented, experimental; one pool, which C6 reuses |
| 6: the web service | ADR 0004 accepted. [ADR 0008](adr/0008-function-values.md) function values, slice 1 implemented (experimental): locals, fields, arrays, maps, optionals, returns; its exit benchmark met under GCC and Clang 2026-12-18 (`bench/function_values`), slices 2 and 3 deferred; Preview since ADR 0119 (2026-12-19). [ADR 0046](adr/0046-std-http.md) `std.http` implemented (experimental): an HTTP/1.1 server on one readiness loop, strict parsing, fuzzed, with timeouts. [ADR 0048](adr/0048-http-workers.md) `serve_workers` implemented: one process per core. [ADR 0049](adr/0049-array-slices.md) array slices and `append` implemented (experimental). [ADR 0050](adr/0050-string-views.md) string views implemented (experimental). `examples/applications/todo_server.fc` serves CRUD over SQLite, its errors handled at one boundary. To cut the ceremony of applications (2026-12-12): [ADR 0055](adr/0055-less-ceremony.md) positional patterns, defaults, named arguments, methods from a type's module and `with`, [ADR 0054](adr/0054-failing-function-values.md) failing function types, and [ADR 0058](adr/0058-generics-and-interfaces.md) generic functions, generic types, interfaces, shared function names and error-set parameters (slices 1 to 4 of generics and interfaces), implemented (experimental; shared function names Preview since ADR 0070, the rest and failing function types since ADR 0119). [ADR 0056](adr/0056-typed-conversions.md) typed conversions: JSON (`std.json`, `json(status, value)`, `r.json()`) implemented (experimental); rows and text accepted, not yet implemented. [ADR 0060](adr/0060-views.md) views (records as the shape of what an API sends and takes) accepted; spreading across types, `json(…)` options and typed JSON bodies with data-returning handlers, `only:` sparse fieldsets and OpenAPI 3.1 from the served routes (`fastc docs --openapi`) implemented (experimental). [ADR 0061](adr/0061-authorization.md) identity and authorization (std.auth primitives, guards reading credentials, policies, field rules needing a viewer, refusing input rules, `Secret[T]`) accepted; slice 1, std.crypto (SHA-256, HMAC-SHA256, BLAKE2b, Argon2id), std.auth's primitives and `Secret[T]`, slice 2, guards checked like handlers with `Bearer`, `AuthError` answered 401 or 403, `allow` and OpenAPI security, slice 3, `visible:` field rules sent with `viewer:`, and slice 4, `writable:` refused with 403, `no-store` answers and `serve`'s cookie check, implemented (experimental), with the hardening (bounded password verification, signatures naming a purpose, key rotation, hashlib differential tests). [ADR 0062](adr/0062-foundations.md) accepted, slices 1 (`sealed` and `opaque`, `json(check:)`) 2 (`without(…)`, `Encode` and `Decode`, `Secret` declared in std with no compiler rule) 3 (`literal` types, std.sqlite's `Sql` and `trusted`) 4 (std's `builtin` declarations and the compiler's typed registry) and 5 (the API model, `openapi` and `fastc docs --openapi` written when compiled, versioned writers, `formats` in capabilities) implemented (experimental): general mechanisms (`sealed` and `opaque` types, `without(…)` constraints, `literal` types such as std.sqlite's `Sql`, std built-ins declared with `= builtin`, an API model for `fastc docs --openapi` with a writer per OpenAPI version, versioned external formats; scoped values in a later ADR) before further libraries. [ADR 0064](adr/0064-numeric-foundations.md) numeric foundations, direction accepted, contraction fixed (every build passes `-ffp-contract=off`), the rest not implemented: `-ffp-contract=off` and the numeric harness, `f32`, `std.tensor`, ownership and reference-count elimination before kernels, strict tiled kernels, typed columnar frames, `std.par` with results identical at any thread count (designed in [ADR 0117](adr/0117-std-par.md), accepted for P0–P2; P0 and P1 implemented, experimental), and a measured REPL experiment. [ADR 0063](adr/0063-logging.md) `std.log` accepted in principle, slices 1 to 5 implemented (experimental: levels, checked templates, `event:` schemas, the `Log` constraint, JSON and text output, `FASTC_LOG`; `Bearer` and `Cookie` values as `Secret` in `std.secret`; request and trace IDs, the access log and panic events under `serve`; slice 5: no allocation per enabled event, bounded per-worker buffers, dropped lines counted; the access log's cost measured at 4.5–6.2% medians, inconclusive, then 5.6% with a 4.6% spread, over the 5% target (WSL2; open until measured on a controlled machine); slice 4: `fastc build --log`, `fastc.toml`'s `[log]` table, `fastc docs --logs` and `--check-index`, whole lines across workers and the queue written at SIGTERM); audit records left to their own ADR. The rest of ADR 0058, explicit type arguments, was implemented 2026-12-14 (ADR 0083 DB2). [ADR 0057](adr/0057-router.md) routes as immutable values in static tables, all checked when compiled, with typed query, header, cookie and body parameters, `QUERY`, problem responses and browser protections (accepted as revised and amended); its first slice, routes checked against handlers with path, query, header and cookie parameters, `mount`, `through`, `handle` and `serve`, duplicate routes refused when compiled, and responses (`created`, `file`, `files`, `.cookie`, `.etag`, 304 and 206) with `same_origin` and `cors`, implemented (experimental). `bench/http/` measured `serve_workers` ahead of Fiber v3 and axum on one thread and one core (2026-12-11 at `b08db63`, informal, WSL2), before route tables; ADR 0057's own comparison with route tables is not done. [ADR 0065](adr/0065-stability-contract.md) the stability contract (2026-12-13): Experimental, Preview and Stable, `capabilities-v1.json` as the one source with [stability.md](stability.md), checked by `scripts/check-status.py`; `positional_records`, `local_modules` and `array_slices` back to experimental. [ADR 0066](adr/0066-systems-and-memory.md) systems and memory foundations, direction accepted; S1 (RI0), S2's `borrow`, S5's regions and S7's owned blocks implemented (as ADR 0067's O2b, O5 and O6, experimental), S3's layouts and byte order implemented (experimental) in [ADR 0069](adr/0069-record-layouts.md) (2026-12-14): `layout(c)`, `layout(packed)`, the byte-order methods, `memory.size` and `fastc explain layout`, with the read benchmark at 4.0× C's cycles against a 2× bound (the overflow-checked sum, not the read); the ownership analysis, borrowing, regions and linear owned blocks are implemented as ADR 0067's slices (experimental); read-only mapping, pools, resource contracts and an `unsafe` boundary are not, each to be accepted with measurements before code. [ADR 0067](adr/0067-ownership-foundation.md) the ownership and lifetime foundation accepted (slices O1–O6, with RI1 after O3): one analysis in the checker (parameter modes, last use, uniqueness, escape, live at exit) shared by ADRs 0062, 0064 and 0066. O1 implemented 2026-12-13 (experimental, no change to generated C): liveness, aliasing, escape, mutation and parameter summaries over the checked HIR, and `fastc explain resources [--json | --facts]` listing each retain, release and copy in the generated C with its reason and the candidates O2 and O3 must prove. O2 implemented 2026-12-13 (an optimization behind `FASTC_OWNERSHIP_BORROW`, on by default, off in the canonical profile): a loop over a binding or a field of one reads it without a snapshot when the facts prove nothing in the loop can free or change it, verified in debug builds. O3 implemented 2026-12-13 (an optimization behind `FASTC_OWNERSHIP_MOVE`, on by default, off in the canonical profile; `FASTC_OWNERSHIP_TRANSFER` retired): an owned string, array or map is handed over at its last use instead of retained, and a map takes an owned key, where the facts prove it, every read of a moved binding checked in debug builds; no source syntax or semantics change. RI1 implemented 2026-12-14 (an optimization behind `FASTC_PIPELINE_FUSION`, on by default, off in the canonical profile): a chain of `filter` and `map` ending in a reduction runs as one loop with no temporary arrays where the facts prove its stages pure and only its end able to fail, checked against an independent oracle; `record_pipeline` makes 2 allocations instead of 82. O4 implemented 2026-12-14 (an optimization behind `FASTC_OWNERSHIP_REUSE`, on by default, off in the canonical profile): `xs = xs.map(f)`, `xs = xs.filter(p)` and a `map` or `filter` at the source's proven last use, over ints, floats or bools, write into the source's storage when it is unshared and not a view; `remap` (a million floats remapped 1,000 times) makes 3 allocations instead of 2,003. O2b implemented 2026-12-14 (experimental, `borrow_parameters`): `name: borrow T` asks the checker to prove the function only reads the parameter, on O2's facts, and changes no generated C; it is refused, naming the line, where the parameter may be returned, raised, kept, changed or invalidated. O5 implemented 2026-12-14 (experimental, `regions`): `region name { … }` frees every value made inside it, in it or in what it calls, when it ends by any path, with counts kept; values escaping it are refused when compiling, naming the line, and `.copy()` takes one out; `requests` (1,000 requests) makes 1 allocation and 1 free instead of 36,000 each. O6 implemented 2026-12-14 (experimental, `owned_blocks`): `std.memory`'s `Block[T]`, the first linear type, allocated and freed by the program, with a path that leaks a block, uses it after it is freed or handed on, or frees it twice refused when compiling, naming the lines; `blocks` (`buffers` with blocks) makes 40 allocations instead of 200, 41,943,040 bytes instead of 83,892,840, a peak of one 1 MiB block instead of three, and no clones, retains or releases. Exit met 2026-12-14 ([ADR 0068](adr/0068-phase-6-exit.md), informal, WSL2): `bench/http/exit.sh` writes `bench/http/exit-results.md`, and every bounded check passed in two runs: a static stripped binary of 134,880 bytes and a `FROM scratch` image of 138,374 that serves (after the fix for workers under PID 1), 1.3 MB idle RSS with one worker per core, 200,000 fuzzed requests without a problem, and every normal request answered within 0.4 ms beside 4,000 slowloris connections; throughput is reported against nginx and Go `net/http` with each server's CPU, with no target. Trickling connections are still held while they trickle |
| 7: mobile (after the service) | not started |

The gate fails when a test step runs nothing and builds every benchmark
([helix-lessons.md](helix-lessons.md), sections 3 and 5).

**Next at that checkpoint:** semantic dependency identities and conservative incremental compilation. Keep resource verification and native build measurements as parallel priorities.

The [optimization roadmap](optimization-roadmap.md) tracks SIMD, outstanding performance research, validation requirements and promotion to default execution. The [semantic optimization ledger](semantic-optimization-ledger.md) retains chronological evidence.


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

V0 full baseline passed locally at `0a65824`; subsequent module changes require their own validation. Full gate from a clean checkout of `9597bc6` (2026-12-13; a fresh clone, no local changes): 14/14 stages passed in 344s. Toolchain: GCC 13.3.0, Clang 18.1.3, rustc 1.100.0; x86_64, AMD Ryzen 7 7700X, Linux 6.18.58.1 under WSL2. Later, the full gate at `ba1d3e3` (2026-12-13, ADR 0063 slice 4; the working checkout, its only untracked files outside the build) passed 15/15 stages in 431s; its access-log cost stage was inconclusive (median 6.2%, spread 7.4%) and is not evidence of the cost. That run is not a clean-checkout certification. The gate on the ADR 0065 and 0066 batch (documentation, help labels and the status check; no runtime or std change) passed 14/15 stages in 413s and failed the access-log cost stage: median 5.6% against the 5% target, spread within a setting 4.6%, so a measured verdict of over the target, not an inconclusive one. Earlier runs gave medians of 4.5–6.2% with wider spreads. The batch was committed with that failure recorded, at the maintainer's direction; no threshold was changed, and the access log's cost is an open item for a controlled machine. The gate on the RI0 batch (the working tree before its commit, base `2edca67`) passed 16/16 stages in 456s, including the new resource-count stage; its access-log cost stage was inconclusive (median 3.9%, spread 6.5%), which is neither a pass of the target nor evidence about it. An earlier run of that gate failed one test with "unsafe cache path": parallel tests filling a new runtime cache directory raced more times than the cache path check allowed (3 walks for a path of 4 components); the bound is now one walk per component plus one. The run before the `9597bc6` one on the same checkout passed 13/14: the collection latency stage failed on arr_field (10.7x; its 4n samples 7.9–81.6 ms, bimodal, with kernel memory compaction stalls and earlier CPU pressure), and no threshold was changed. The gate's statistical stage needs to report such runs as inconclusive rather than failed; that change is pending. At `aa3b847`, the quick gate passed 11/12 stages; the collection latency stage failed on arr_local (8.1x), then all ten cases passed in an isolated production rerun (arr_local 2.0x). This is not a clean full-gate certification. V1 has experimental manifest, driver and publication primitives, not a production replacement. R0 oracle exists and previously passed; revalidate current head. R2 and module design may proceed in parallel with validation recovery, but do not graduate untested changes. Do not hold M1 for complete cache or resource-planner research. No implicit parallelism, new resource syntax or ABI change without an ADR. Full gate from a clean checkout of `e36d129` (2026-12-15, ADR 0070 batch 1, the views enhancer fix and ADR 0093; a fresh worktree of the commit, no local changes): 20/20 stages passed in 901s, run alone (load average 2). Same toolchain and machine. Three earlier runs of the same changes, while another session's gate ran (load average 9 to 14), failed a timing stage each: twice the oracle's 60-second limit per program and once the collection latency check. Those failures also occurred on a base without these changes. Full gate on `801a5be` (2026-12-18, ADR 0070 batches 3 and 4, positional patterns, the std.crypto limits and the AArch64 runtime default; a worktree of the commit with no uncommitted changes, not a fresh clone): 24/25 stages passed in 2524s; the access-log cost stage measured a median of 7.9% (spread 4.5%), over the 5% target. In alternating runs on the same quiet machine the base `a1673f8` measured 5.6% and 10.1%, `801a5be` 2.7% and 7.5% (spreads 3.0–23.2%), so the stage is not evidence of a change in the log's cost, and main was fast-forwarded with that failure recorded; no threshold was changed. Every extra suite (golden, testing, module contract, crypto limits, std files, embedded examples, databases, postgres, packages, the HTTP, net and log suites, resumable), the workspace, clippy, runtime debug and scheduler checks and all self-host comparisons passed. Full gate on `48a0110` (2026-12-19, ADR 0070 batch 2's integration: the self-hosted checker's SH4d, std.math and wrapping arithmetic (ADR 0115), stored-entry function value dispatch, the uncaught error report and the gate's environment variable check; a worktree of the commit with no uncommitted changes): 25/25 stages passed in 1927s, no stage skipped, with the same extra suites, function_entries and function_dispatch passing. Toolchain for both: GCC 13.3.0, Clang 18.1.3, rustc 1.97.0; x86_64, 4 vCPUs of an Intel Xeon (2.10GHz for `801a5be`, 2.30GHz for `48a0110`), Linux 6.18.44 under a hypervisor. Full gate on `fb1f774` (2026-12-19, batch 3 and the 0.2.10 release commit: module constants, import aliases and typed lambda parameters (ADR 0116) with their security review fixes, bounded route clash checking, VS Code 0.13.0; a worktree of the commit with no uncommitted changes, same toolchain and machine, 2.30GHz): 25/25 stages passed in 2037s, no stage skipped, with the same extra suites plus located_names, golden_modules, fmt_constructs, constant_limits and route_limits; v0.2.10 was published from it (run 50445700306). Full gate at `3d625e9` (2026-12-19, the v0.2.11 release commit's tree plus the ADR 0042 count, same toolchain and machine): 25/25 stages passed in 1777s, with the extra suites plus loop_facts, table_records, borrow_parameters, release ASan goldens and the VS Code extension tests passing on `e378dd28`, whose code it shares; v0.2.11 was published from it (run 50533565265). Full gate on `acd215c5` (2026-12-20, same toolchain and machine): 25/25 stages passed in 2692s, with every extra suite (including par, stack_overflow and editor_buffer), the runtime par and TSan checks, release ASan goldens and the VS Code extension tests passing; v0.2.12 was published from it (run 50567619713). Full gate on `07228411` (2026-12-22, the v0.2.13 release commit, same toolchain and machine): 25/25 stages passed in 4852s, with 61 extra suites, the ten self-host comparisons, clippy, the runtime debug, scheduler, par and TSan checks, release ASan goldens and the VS Code extension tests passing; v0.2.13 was published from it (run 50964605269). Full gate on `f91e41d5` (2026-12-23, the v0.2.14 release commit, same toolchain): 25/25 stages passed in 2555s, with 61 test suites, the ten self-host comparisons, clippy, the runtime debug, scheduler, par and TSan checks, release ASan goldens and the VS Code extension tests passing; v0.2.14 was published from it (run 51419905410).

Compare equivalent workloads against Go and Rust: clean and incremental build time, peak compiler RSS, runtime latency/throughput, CPU, allocation count, peak live bytes and executable size. Record toolchains, safety settings and workload. Targets are hypotheses, not claims of novelty or superiority.

## Semantic storage and execution milestone

The [semantic storage plan](research/semantic-storage.md) defines independent
materialization, placement, ownership and encoding dimensions, with canonical
fallback and an independent verifier. Stabilize virtual collections and fusion
first; then local inline collections, borrowed views, unique ownership, narrow
layouts, representation transitions and bounded regions. Each promotion has
its own correctness and performance exit evidence. No experimental default
changes until validation is restored. Modules remain an independent priority.

## What Helix taught, applied to all phases

The full register, with Helix's evidence for each of its 35 recorded
mistakes, is [helix-lessons.md](helix-lessons.md). A phase isn't done until
its **planned** rows there are enforced. The rules that shape every phase:

| Helix | Rule for this roadmap |
|---|---|
| Changed `/`, `std` and name resolution after release. | Each phase starts with its ADRs in `docs/adr/`. Code follows the ADR, not the other way round. |
| Module bugs hid for months because every test was one file (`CHANGELOG.md:2431`). | From phase 3 on, the golden harness also runs each golden split across modules. |
| Fixes worth 43×, 10× and 36× moved no benchmark (`RESULTS.md:82`). | Every performance claim has a benchmark that exercises it, and n vs 4n tests pin the complexity class. |
| A stale binary published k7 as 7.0× when it was 3.0×. | `bench/run.sh` rebuilds the compiler and runtime first. |
| "Single unsafe block" was false and nobody noticed. | Claims about the code are counted by `gate.sh`, not written in prose. |
| One manifest meant two things (ADR 0040). | One concept, one mechanism. |
| 4,400-line files. | Split before adding: `parser.rs` (877 lines) splits before phase 0 adds syntax. |

## Phase 0: prerequisites (done)

The five features lean on things fastc didn't have yet.

- **Tuples** `(A, B)`: map entries, `split_once`, functions with two results.
- **Lambdas** `x => …`, specialized at each call (design §7, point 6). They can't escape yet: no storing them in values. That covers `sort_by`, `map`, `filter` and route handlers passed by name.
- **`byte` and sized integers** (`i32`, `u32`, …), with checked conversions `x.to(i32)`. C interop needs them.
- **`for (k, v) in …`** destructuring.

Exit: goldens for each, and wordfreq's shape compiles with an array of pairs.
Met: `tuples`, `sized_ints`, `lambdas` and `wordfreq_pairs`, with error and
panic goldens for each.

## Phase 1: strings and bytes

Decided before code:
- [ADR 0002](adr/0002-text-and-bytes.md): `str` is always valid UTF-8,
  positions are byte offsets, slices copy (from 64 bytes they share their
  source since [ADR 0050](adr/0050-string-views.md)). This answers Helix's O(i)
  `char_at`, its retrofitted `Bytes` (Helix ADR 0042) and its
  precomposed-vs-combining bug.
- [ADR 0009](adr/0009-division.md): division, which Helix changed weeks
  after release (Helix ADRs 0036 and 0048).
- [ADR 0010](adr/0010-string-api.md): the method list, each with its cost
  and how it fails; raw data is `[byte]`; strings grow with `push`.

Build order:
1. Bitwise operators, as [ADR 0011](adr/0011-bitwise-operators.md)
   settles them. UTF-8 validation, hashing (phase 2) and k5 need them.
   Done; k5 is ported.
2. Slicing (`s[a..b]`, `s[a..]`, `s[..b]`), `byte_at`, `byte_count`,
   `push`, `bytes()` and `[byte].to_str()`. Done; `scripts/growth.sh`
   runs the n vs 4n tests in the gate.
3. The rest of ADR 0010's list, then the loops that walk a string without
   building an array. Done.

Exit:
- goldens for every method, including multi-byte text and cuts inside a character (panic goldens);
- n vs 4n: string built in a local, in a record field, and in an array element;
- fuzz: `split` then `join` round-trips on random UTF-8.

All three hold: the goldens are `strings`, `text` and their `panic_*` and
`err_*` files; the n vs 4n tests run in the gate; the fuzz is a runtime
unit test (`test_split_join`).

## Phase 2: maps

**ADR: insertion order.** Helix's ADR 0020 used a sorted `BTreeMap`:
deterministic, but O(log n). Ours is a compact hash table, a dense array of
entries in insertion order plus an open-addressing index, as in CPython 3.6+.
It's deterministic, O(1), and a sorted listing is one `sort` away. This
corrects design §3, which credits insertion order to ADR 0020.

**ADR: hashing.** Keys are hashed with a per-process random seed. Iteration
order doesn't depend on hashes, so the randomness never reaches output, and
a server can't be flooded with colliding keys. Helix kept SipHash for
attacker-controlled data and rejected a faster unkeyed hash. We measure
SipHash-1-3 against a keyed wyhash-style hash on k7 and record both.

**ADR: missing keys.** `m.get(k)` is `V?`. `m[k]` reads or panics, like an
array index, and so does `m[k] += 1`. `m[k] = v` inserts. Wordcount writes
`counts[w] = (counts.get(w) catch 0) + 1`.

- Keys: `int`, `str`, `bool`, `byte`, and tuples and records of those, with
  a hash generated per type like `_eq` is today. Floats are refused (NaN).
- Value semantics through the machinery that already exists: unique maps
  change in place, and shared ones copy on write. Paths reach into maps:
  `st.index[k].count += 1`.
- Removal leaves a hole that compaction fills once half the entries are
  dead. Helix's append-only log took 687 MB on an overwrite-heavy load until
  it compacted (16 MB after).
- No shared mutable buffers (design §7). Helix's shared log is what let
  `d.insert("self", d)` leak 103 → 375 MB.
- Sets come later, as `{T}` over the same table.

Exit:
- n vs 4n on Helix's four quadratic shapes: map in a loop, map in a record
  field (Helix: 71 s at 128k), map in an array, and map of maps;
- **k7 wordcount ported** and within 1.5× C on time, with peak memory within
  2× C (Helix: 3.4× on time, and 467 MB against C's 2.2 MB);
- wordfreq from design §0 runs.

Met: `tests/growth/map_*.fc` are linear (3.3–4.1× per 4×) and go 11× when
copy-on-write is broken; k7 runs at ~1.47× C with C's 2.2 MB peak
(`bench/hashing.md`); `tests/golden/wordfreq.fc` is design §0's
`top_words`, with the text in the program instead of a file.

## Phase 2A: semantic optimization and adaptive collections

[ADR 0014](adr/0014-semantic-optimization.md) and the [implementation plan](semantic-optimization-plan.md) define an experimental track: tiny indexes, fused updates, domain compression, persistent pages, frozen maps and semantic MIR. Existing semantics and the web-service goal remain unchanged. Each experiment must pass correctness and benchmark gates before promotion; this track must not indefinitely block modules. The [research ledger](semantic-optimization-ledger.md) records implemented optimizations, proof obligations, benchmark history and remaining validation work. It is the current experimental status register; passing the gate alone does not promote an experiment.

## Phase 3: modules

Design §10 stands: `import a.b` is `a/b.fc`, private by default, `export`
exposes, modules hold definitions only, and import cycles are refused.

**ADR: names resolve to definitions, never by rewriting text.** Helix renamed
every top-level name (`m0$where`) and broke, one at a time: method-call
syntax, `fn main`, named arguments on qualified calls, and interpolation. Here
the checker resolves each name to a definition id, and the C name is made
from that id in one function.

- No import may shadow a builtin or another import. That is a compile error
  (Helix: modules silently redefined `pi`).
- A dependency can't reach a package's private imports (Helix: silent hijack,
  exit 0).
- `std` is modules shipped inside the compiler. `std.*` names are settled in
  their ADR before the first release, because Helix changed `std` after its
  release.
- Initially retain single-C-file lowering. Measure compile time at 50k lines
  and edit latency; prototype separate compilation after stable module identities.
- Packages (`fastc.toml`, lockfile, sha256) wait until after the web service;
  the service doesn't need them. (Implemented after it, experimental:
  [ADR 0051](adr/0051-packages.md).)

Exit: the golden harness runs every golden twice, once as is and once with its
functions and types moved into an imported module; outputs must match.
Error goldens for cycles, private names and shadowing.

Status 2026-12-11: met. `crates/cli/tests/golden_modules.rs` rebuilds every
running golden that defines more than `main` (29 of them) with those
definitions in an imported module, in release builds; the sanitized debug
build of the same programs stays in `golden.rs`. `err_import_*` and
`err_modules` cover cycles, missing modules, private names, imported
variants, conflicting imports and builtin redefinition.
[ADR 0041](adr/0041-finishing-modules.md) records the rules this added.

## Phase 4: C interop

```
extern "sqlite3.h" link "sqlite3" {
    type Conn = ptr sqlite3 drop sqlite3_close_v2   # handle with a destructor
    fn sqlite3_open(path: cstr, db: out Conn?) -> c_int
    fn sqlite3_errmsg(db: Conn) -> cstr
}
```

**ADR: a narrow boundary** ([ADR 0042](adr/0042-c-interop.md), accepted). Helix's native calls passed only packed number
buffers, never refcounted values, and had no ownership bugs at the boundary.
We take the same shape:

- Only scalars, `cstr` (borrowed for the call), `[byte]` (borrowed buffers)
  and opaque handles cross.
- A handle declares its destructor. fastc reference-counts it like any value
  and calls the destructor once, so a leaked `Db` is caught by the leak
  tracker like any leak.
- C never receives a fastc value, and never calls back into fastc in v1.
- Errors stay C's codes at the boundary. A fastc wrapper module turns them
  into `T fails E`, and that wrapper is the API users see.
- Calling C is the `ffi` effect. `gate.sh` counts `extern` blocks, and docs
  quote the count; nobody writes it by hand.
- Sockets and `epoll` come through the same mechanism. The runtime stays
  libc only.

Exit: `std.sqlite` and `std.net` wrappers with goldens under ASan and the leak
tracker, and a sabotage run that drops a `close` and must fail the gate.

## Phase 5: concurrency (historical design, superseded by M10.27)

Helix had no `spawn`, no channels and no atomic counts. It parallelized
numeric buffers automatically: k1 ran at 417% CPU for 1.2× C, and six
threads added 36% CPU for no speedup. Its server ran separate interpreter
shards that each re-ran the program. We do the opposite (design §9):

- Historical syntax superseded: ordinary `fn` infers suspension; optional `sync fn` and `async fn` express contracts. Structured `parallel` scopes are proposed. See M10.27 and the concurrency contract.
- **Shared marking at the boundary** (Lean 4's design, new to us, not
  Helix's). A value crossing `spawn` or a channel has its graph marked
  shared once. Only marked objects use atomic counts. The cost is one
  branch per decrement; measure it on k1, k7 and errors and accept it only
  if it stays under 3%.
- **Determinism:** results are identical at any thread count. Helix had a
  test for this (`thread_count_changes_cpu_not_results`), and so will we.
- `bench/run.sh` reports %CPU next to wall time for every parallel kernel.

Exit:
- TSan clean on every concurrency golden;
- a parallel k9 beats single-threaded C on wall time, with its %CPU shown;
- the determinism test passes at 1, 2 and N threads.

## Phase 6: the web service

`std.http`, written in fastc on top of `std.net`: an HTTP/1.1 parser, a
router taking handler functions, and one `epoll` loop per core with
`SO_REUSEPORT`, sharing nothing between cores. Plus `std.json`. Then
`examples/todo-api`: CRUD over SQLite, with typed errors mapped to status
codes. As built, the parser and response head moved into `std.http`'s C
shim for speed (ADR 0046's implementation status); the loop and API are
fastc.

Exit checks, all measured by one script, with the single source of numbers
in `bench/` ([ADR 0068](adr/0068-phase-6-exit.md) decides how each is
measured; met 2026-12-14, `bench/http/exit.sh` and
`bench/http/exit-results.md`):
- **Size:** the binary without SQLite is under 300 KB, and the
  `FROM scratch` image is under 2 MB.
- **Memory:** idle RSS under 5 MB, and RSS under load reported.
- **Throughput:** a load generator (`oha`, as measured) on a plaintext
  and a JSON route against Go `net/http` and a C server (nginx), with
  %CPU for each and the same core count.
  No target is set before the first measurement: we report it.
- **Robustness:** the HTTP parser is fuzzed with a never-crash oracle, and a
  slowloris client can't stop other connections.

## Phase 7: mobile (after the web service)

fastc's C runs on Android (NDK clang) and iOS (Xcode clang) unchanged, so a
mobile app ships no runtime: its logic should be 50–300 KB per
architecture, and the app roughly 1–3 MB with a native shell. Estimates,
to be measured.

It needs, beyond phases 4 and 6:
- **ADR: calls from C into fastc.** Taps, lifecycle events and timers are
  callbacks. Phase 4 forbids them in v1; this ADR lifts that, building on
  ADR 0008's function values.
- **ADR: the UI.** The platform's own widgets through C interop (smallest,
  native look, two code paths) or a drawn UI (one code path, plus a
  renderer and fonts: 1–3 MB). Read Helix's UI platform and mobile ADRs
  (Helix ADRs 0060 and 0064) first.
- `fastc build --target android-arm64|ios-arm64`, tested by building an
  app in CI and measuring its download size.

Exit: one app on both platforms, its download size reported next to the
same app in Kotlin/Swift and Flutter, cold start time measured.

## Order, and why it differs from the list

Strings, maps, modules, C interop, concurrency. Modules move ahead of C
interop because every `extern` block needs a home: `std.sqlite` and
`std.net` are modules wrapping C, and writing them before modules exist
would put them in the wrong place twice. Concurrency stays last because it
touches the refcount in every value, and everything before it should be
settled first.

## Decisions settled

- [ADR 0001](adr/0001-decision-records.md): ADRs live in `docs/adr/`,
  numbered from 0001; Helix's are cited as "Helix ADR n".
- [ADR 0002](adr/0002-text-and-bytes.md): text and raw data are separate;
  positions are byte offsets; slices copy (views from 64 bytes since
  [ADR 0050](adr/0050-string-views.md)).
- [ADR 0003](adr/0003-maps.md): insertion order, keyed hashing, and `m[k]`
  (including `m[k] += 1`) panics on a missing key.
- [ADR 0004](adr/0004-http-in-fastc.md): the HTTP parser is written in fastc.
- [ADR 0005](adr/0005-tuples.md): tuples, and destructuring that can't fail.
- [ADR 0006](adr/0006-sized-integers.md): sized integers, `byte` instead of
  `u8`, and no implicit mixing.
- [ADR 0007](adr/0007-lambdas.md): lambdas specialized at each call; its
  "they don't escape" point is superseded by ADR 0008.
- [ADR 0008](adr/0008-function-values.md): functions stored as values,
  compiled as a tag and a `switch` instead of a pointer. Slice 1 is
  implemented; self-containing function types and exports are next.
- [ADR 0009](adr/0009-division.md): `/` always gives a float; `//` and `%`
  are euclidean; integer division by zero panics.
- [ADR 0010](adr/0010-string-api.md): the string methods, their costs and
  failures; raw data is `[byte]`; strings grow with `push`.
- [ADR 0011](adr/0011-bitwise-operators.md): bitwise operators with
  Python's precedence; a shift amount outside the width panics.
- [ADR 0012](adr/0012-proven-checks.md): a float comparison of values that
  can't be NaN has no check, and a loop's counter is checked once before it.


## Incremental compilation and latency validation policy

Development may proceed after correctness and deterministic allocation checks pass
and an isolated latency rerun passes, but a failed gate remains failed.
Release certification requires a clean full gate. Preserve raw samples and
investigate recurring timing failures; do not relax thresholds or discard outliers.

### Semantic dependency identities (M10.12)

Begin with exact source identity and canonical root-relative module paths.
Compute dependency identities in dependency-first graph order. Include every
direct dependency identity, using unambiguous length-delimited encoding.
Initially invalidate conservatively on any transitive source change.
Do not use graph-local numeric IDs as persistent keys.

Interface-only reuse is a later optimization requiring checked exported
signatures, nominal types, inferred errors and optimization dependencies.
Persistent artifact reuse must also bind compiler/runtime versions, target,
configuration and artifact schema. A fingerprint match alone is not a proof
of semantic equivalence. Validate clean-build equivalence before enabling reuse.


### M10.13 — Incremental compilation batch

Development validation at 0e1858f: 95 unit tests, GCC and Clang module integration 3/3 each.
The following batch is implemented but awaits validation:

- Exact generated-C cache for explicit and automatic module runs, after loading/parsing and before checking/emission.
- Cache identity includes ordered absolute source paths, source bytes, dependency indices, graph order, compiler executable metadata and emitter options.
- Runtime object cache shares native driver/environment identity with executable cache (runtime object directory still uses a short lookup hash).
- Integration assertions compare cached C against clean emission and check shared entries across entry modes.
- `python3 bench/module-cache.py` measures cold, warm and edited execution with verified outputs.

Remaining blockers: native header/library closure, robust compiler wrapper discovery, generated artifact integrity, runtime object exact manifest verification, and measured cache overhead. Current cache assumes trusted local filesystem and stable toolchain during a build. No release certification or performance claim.

Selective module compilation requires a separate design boundary: stable cross-module ABI, exported semantic interfaces, per-module HIR and object emission, specialization ownership, and link-time equivalence. Whole-program generated-C reuse is not selective compilation. Do not enable per-module object reuse before those contracts are tested.

### Persistent discovery validation (3d2dfd1)
95 unit tests and 3 module integration tests per GCC/Clang passed. Production module benchmark, 30 warm samples per state: GCC cold 738.179 ms, warm 1.556 ms, edited 87.503 ms, edited warm 1.675 ms; Clang cold 641.182 ms, warm 1.634 ms, edited 87.138 ms, edited warm 1.579 ms. Prior warm medians 4.073 and 91.291 ms respectively. These are tiny-project end-to-end measurements, not isolated frontend speedups. Sub-2 ms median target met; release gate remains outstanding. Persistent discovery is not complete toolchain closure.

### M10.13 partition scaling update

Validated 108 development/integration executions at `468bb39`. Synthetic 201-module cold builds: GCC 7.85s sequential / 1.98s parallel / 0.72s whole; Clang 6.81s / 2.54s / 0.64s. Edit medians parallel 170ms GCC and 160ms Clang, versus whole 90ms and 100ms. GCC 101-module cold regressed 2.78s to 3.95s; single cold samples cannot establish cause. Grouping experiment `0fe0ef5`: sorted paths, eight modules per unit above 16 modules, otherwise individual units. Experimental only; validate correctness and measure before automatic selection. Full release gate remains outstanding.

### M10.14 — Exact graph executable reuse (experimental)
Validated at 8967f9e: development checks 100 passed, one native test ignored; module integration 4/4 each GCC and Clang. Medium synthetic workload, 201 modules / 3201 functions: GCC whole/grouped cold 1129.47/1935.50 ms, warm 472.95/13.48 ms, edit 542.36/428.79 ms; Clang cold 1168.71/1618.75 ms, warm 637.73/17.53 ms, edit 649.02/395.13 ms. Warm target <20 ms achieved. Exact graph cache skips checking, emission and linking but still loads/parses sources. Not a release gate or runtime speed claim. Keep experimental; next isolate edit phases before selective semantic reuse. Native dependency closure remains incomplete.

### M10.15 — Profile-guided partition emission
GCC medium 201-module workload at aadcc19: cold 1902.752 ms, warm 13.743 ms, edit 428.102 ms. Edit phase medians: load 9.927, check 11.287, emit 182.165, objects 143.946, link 73.579 ms. Independent medians are not an exact additive decomposition. Shared view analysis at 9bd65ec passed development and both module integration suites but edit median remained 428.162 ms. e70c510 shares scalar prototype formatting and filters definitions before sorting; pending validation. Next reduce actual declaration volume using verified emitted call dependencies, then profile native object and link costs. Do not prioritize semantic reuse solely on this synthetic workload.

### M10.16 — Sparse native declarations validated
At cdc2369 GCC medium 201-module edit emission fell from 182.165 to 17.261 ms; total edit 262.900 ms. At 0cc30ae development checks (100 passed, one ignored), GCC/Clang module integration (4 each), and independent native linking (one each) passed. GCC medium cold/warm/edit: 1701.463/13.991/245.684 ms; whole-program edit 468.538 ms. Sparse declaration phase breakdown pending. These are synthetic workload medians, not release certification. Next profile cache-hit object handling and native compilation separately before choosing the next optimization.

### M10.17 — Native scheduling and linker investigation
At 0cc30ae medium GCC edit phase medians: graph 9.956, check 11.567, emit 9.182, objects 133.807, link 73.324 ms. CPU 200 ms, peak RSS 34.441 MiB (not aggregate). At dc383ab development 100 passed/1 ignored, both module suites and independent native tests passed. Cold/warm/edit 1744.282/14.098/243.656 ms; scheduler improvement not established beyond noise. Next compare supported native linkers with identical optimization and hardening flags, isolated caches, and output checks; retain default linker until correctness and performance evidence supports a policy. New probe/compile phase medians pending.

### M10.18 — Native build granularity evidence
8101325 validated: 110 test executions passed; GCC medium cold runtime 204.088 ms versus 639.552 ms, cold build 1287.364 ms versus 1744.282 ms. ec4745d validated: 108 test executions passed. Group sizes 2/4/8/16 cold medians 1671.47/1365.97/1231.16/1263.45 ms; edits 168.14/194.15/239.40/345.67 ms; edit CPU 120/150/200/320 ms; peak RSS 28.95/30.84/34.43/42.21 MiB (not aggregate). Retain default pending representative workload evidence. Mold experimental edit 231.453 ms versus BFD 241.501 ms at group 8; no automatic linker change. Next measure group 1 and group 2 with mold, and distribute edits across modules rather than only m0. Release gate remains outstanding.

### M10.19 — Inherent suspension foundation

The [concurrency contract](concurrency-contract.md) establishes a unified source calling convention, inferred suspension, structured task lifetime, ownership-safe scheduling and bounded resources. Effect summaries are a requirement for semantic module interfaces, not a later library addition. Complete current ABI validation, then prototype effect inference before freezing interfaces. Preserve sequential effect and failure order; automatic suspension is not permission to reorder I/O. Runtime implementation and performance validation remain pending.

### M10.20 — Generalized ABI and execution interfaces

Typed-error partition fixture validated at 6d822a0: GCC and Clang module suites 9/9 each and independent native linking one each; preceding development gate 101 passed. Execution-effect inference at 7a61089 (102 unit tests), scalar execution exports at e48cded (103), and generalized function exports at f40fb3f (104) passed development gates. Generalized exports remain graph-local and reject exported type declarations and unspecialized callable parameters. Stable nominal declaration mapping is implemented pending validation; it is not a layout fingerprint or native symbol change. Next encode reachable type layouts and ordered error ABI, then verify generic specialization ownership. Release gate remains outstanding.

### M10.21 — Concrete specialization across partitions

Canonical interface encoding validated at 763bb2b (106 unit tests). At be37796, concrete higher-order specializations with scalar and string captures passed the development gate (106), GCC and Clang module suites (10 each), and independent linking (one each): 128 successful executions. Template ownership is checked; specialization instance numbering remains graph-dependent. Exact generated-source cache keys remain authoritative. Do not substitute semantic interface keys for native cache keys until specialization dependencies, nominal layouts and execution contracts are fully represented. Full release certification remains pending.

### M10.22 — Native type isolation

Validated at `eaa2353` (136 successful development/native test executions, user-confirmed): stable module-derived nominal names, canonical anonymous ABI v2, selective transitive nominal emission, and signature-only external type dependencies. Exact generated C remains the native object cache authority. Private layout mutation regression added; validation pending. Absolute paths, graph-dependent specialization keys, error ordering, and persistent semantic invalidation remain open. Full release gate remains required.

### M10.23 — Advisory semantic invalidation

Entry error isolation and private layout reuse validated at f656168 (108 development, 30 native integration and 2 independent linking executions across the baseline). Added checked-snapshot comparison by canonical module path, exact source and dependency topology, semantic interface equality, and conservative transitive propagation. Unknown interfaces always invalidate. This planner runs after whole-graph checking and is advisory only: it does not skip analysis, specialization or exact native cache verification. Regression validation pending. Next: efficient batched interface extraction and persistent snapshot design.

### M10.24 — Batched interface extraction

Advisory planner validated at 714f0b37: 111 development and 30 native integration executions. Batch extraction resolves symbols, builds indices and infers execution effects once per snapshot, shares nominal identities, and retains exact per-module interface bytes. Equivalence regression added. Validation pending; no measured latency claim. Persistent snapshots and safe analysis reuse remain separate milestones.

### M10.25 — Persistent semantic history

Validated c6764d2: 115 development and 30 native integration executions. Owned snapshots, bounded versioned codec, isolated cache validation and locked cross-build history are implemented. Consolidation removes duplicate immutable per-revision publication; lifecycle regression checks private edits, execution-effect changes, output and one history slot. New regression pending validation. History is advisory, updated on checked misses, and does not authorize skipping checking or native verification. Existing obsolete cache entries are not deleted. Next: measure snapshot overhead and design reusable checked module artifacts with stable reference remapping before enabling semantic reuse.

### M10.26 — Semantic history performance boundary

Validated 0816fdc: 115 development and 32 native integration executions; ten distributed edits each classified exactly one affected module. GCC, 16 functions per dependency: 51 modules cold/warm/edit 618.459/5.096/128.873 ms, snapshot cold/edit 0.952/0.382 ms; 201 modules 1653.180/14.290/173.769 ms, snapshot cold/edit 1.664/1.608 ms. At 201 modules edit link 75.914 ms, objects 53.724 ms, check 11.018 ms, emit 10.574 ms, load 9.671 ms, probe 5.480 ms. Link and object stages dominate (~75% of wall median); independent medians are not additive. Snapshot budget of 2 ms met on this workload, not a controlled A/B comparison. Keep advisory history off normal hot path. Defer persistent checked-HIR reuse until justified by larger workloads; prioritize native build bottlenecks and concurrency implementation. Full release gate remains outstanding.


### M10.27 — Execution contracts and concurrency roadmap

User-confirmed development baseline: d3023e8, 119 unit tests passed, one ignored, 16 module integration tests each under GCC and Clang (151 successful executions). This is not release certification. GitHub Actions runs 213 and 214 failed in the environment job; full-gate jobs were skipped. Logs were unavailable, so the cause remains unconfirmed.

| Milestone | Status | Exit criterion |
|---|---|---|
| C1 Execution-effect inference | Dev validated | Transitive fixed point, recursion and unknown calls |
| C2 Direct/resumable classification | Dev validated | Correct classification with trusted seeds |
| C3 Synchronous contract verification | Dev validated | Reject transitive suspension, distinguish blocking |
| C4 Source sync declarations | Dev validated | Parse and check source contracts |
| C5 Explicit async declarations | Parsing validated | Contextual parsing, exports and formatting; public ABI still pending |
| C6 Continuation generation | Done for one root task (ADR 0107 slice C1, 2026-12-15) | Native suspend/resume with direct-call fast path |
| C7 Ownership across suspension | Done for one root task (ADR 0107 slice C1, 2026-12-15) | Live-value preservation and exactly-once cleanup on success, error and cancellation |
| C8 Scheduler and timers | Pending | Monotonic deadlines, bounded admission, no busy polling |
| C9 Nonblocking I/O | Pending | Readiness backend and bounded blocking bridge |
| C10 Structured concurrency | Pending | Scoped joining, cancellation, defined failure selection and ordered results |
| C11 Multicore execution | Pending | Verified transfer/shared ownership, race and determinism tests |
| C12 Performance certification | Pending | Matched baselines, sanitizers, full gate and measured resource costs |

These milestone labels predate [ADR 0107](adr/0107-structured-concurrency.md), whose slices are numbered separately: its C1 delivers C6 and C7 here, its C2 C8 and C9's readiness backend, its C5 C9's blocking bridge, its C3 C10, its C6 C11 and its C7 C12. Implement C6–C8 as a coherent prototype before expanding the source surface. Ordinary calls remain sequential by meaning; suspension does not imply spawning. Proposed syntax: parallel blocks and iteration, timeout scopes, race, typed durations, sleep, yield, channels, atomic and shared state. These are design candidates, not supported features.

Research targets: zero mandatory coroutine overhead for direct functions, under 256 bytes of trivial task/frame storage, near-zero idle CPU and one million lightweight tasks subject to memory budget. Measure rather than promise these targets. Restore CI environment validation and establish main-branch checks before release; preserve full certification requirements and do not weaken gates to obtain green results.


### M10.28 — Native continuation scheduler prototype

Research-only C implementation in research/continuations, through d97df3f. Caller-provided bounded task array, explicit program counter, monotonic timer deadlines, cooperative dispatch and terminal frame destruction. Regression fixture covers overlapping timer waits, live frame values, cancellation before dispatch and repeated terminal operations. Run bash research/continuations/test.sh for GCC/Clang optimized and ASan/UBSan executions. Validation pending. C6–C8 remain incomplete: frames are manually authored, no Fastc lowering or runtime linkage, no typed failure cleanup, no waiting-task cancellation fixture, linear scans and periodic capped sleeps are prototype choices rather than scalable scheduler policy. No performance claims.

### M10.29 — Continuation boundary planning

User validation at 8d95b89: four native prototype executions passed (GCC/Clang optimized and ASan/UBSan), 119 development tests passed, one ignored. Task descriptor measured 40 bytes, excluding frame and allocator costs. Waiting cancellation regression at 95c2c5e awaits execution. Experimental continuation_plan module accepts straight-line unit-returning functions, identifies trusted standalone suspension calls, records resume statement and conservatively preserves all initialized locals. Two new unit regressions await validation. No native emission, real language suspension primitive or production integration yet. C6–C8 remain in progress. Next: connect a narrow checked suspension primitive to native frame emission and validate end-to-end.

### M10.30 — Generated native continuation execution

User validation at 1ac3a34: 122 development tests, 32 module integration tests, four native scheduler executions and one opt-in generated-C regression (159 successful test executions; the opt-in regression invokes both GCC and Clang). Experimental emitter supports parameterless unit functions with integer bindings, integer print and trusted literal millisecond timer markers. Generated frame and resume switch execute against the standalone scheduler. Waiting cancellation regression also passed. No production integration or source-level suspension yet. Next: checked source fixture through parser/checker into experimental emission, then ownership-aware lowering. C6–C8 remain incomplete; full release certification and CI restoration outstanding.

### M10.31 — Checked source continuation validation

User validation at 28a2d33: 124 development tests, 32 module integration tests, four scheduler executions and one generated-C integration test passed (161 test executions). Generated C tested with GCC and Clang optimized and ASan/UBSan. Source timer marker remains research-only. Next acceptance boundary: managed frame values with initialization tracking and exactly-once cleanup, including cancellation before and after suspension. No production suspension or release certification yet.

### M10.32 — Managed string continuation validation

At c64704e the user passed the generated native continuation regression (GCC/Clang optimized and ASan/UBSan, integer and managed fixtures) and 32 module integration tests. Earlier in this batch 125 development tests and four scheduler executions passed. Managed fixture initializes the runtime tracker and finishes with leak checking; covers aliasing, completion, cancellation before execution and during suspension. Integration fixes: enumerated locals for Clippy, GNU C11 runtime dialect, subprocess diagnostics, runtime allocator initialization. Research-only; collection ownership, precise liveness, automatic destructor registration, production suspension and full release validation remain outstanding.

### M10.33 — Array continuation ownership

User validation at b96e9aa: 126 development tests, 32 module tests and one native integration test (12 GCC/Clang optimized and sanitized executions) passed. Integer array aliases use existing runtime retain/release; generated initialization zeroes frame storage and registers cleanup. Research-only. Nested collections, maps, precise liveness and production lowering remain pending. Early release must preserve observable effects and resource destruction semantics; restrict initial optimization to built-in managed values without user destructors.

### M10.34–35 — Last-read analysis and early managed release

User validation at 127ddd2: 127 development tests, one generated native integration test (12 internal executions), and 32 module integration tests passed. Straight-line research emitter releases dead string and integer-array references before timer suspension, clears slots and avoids repeated early release. Frame layout remains unchanged. Next: compact frame storage with explicit cross-boundary liveness; retain cancellation safety. No production or performance certification.

### M10.36–39 — Ownership transfer and storage-aware emission

User validation at 87eebf8: 130 development tests, 32 module integration tests and one opt-in native integration test (24 internal GCC/Clang optimized and sanitized executions), all passed. Two tests remain ignored in the default development gate. Automatic final-read transfer, retained live aliases, scalar and managed slot compaction, and direct semantic storage selection are validated for the straight-line research subset. No measured CPU or throughput gain is claimed. C6–C8 remain in progress; production suspension, typed failures, general control flow and scalable scheduling are not implemented.

Next acceptance boundary: a checked suspension primitive with explicit effect classification and a fail-closed production lowering boundary; do not silently compile suspension as an ordinary no-op call. Extend managed descriptors and benchmark frame size and scheduler scaling independently of production integration. Full release certification remains outstanding.

### M10.40 — Repeated suspension and dynamic deadlines

User validation at 7e25bbc: 135 development tests and one opt-in native integration test passed (32 internal GCC/Clang optimized and sanitized executions). Frame validation, dynamic integer timer durations and repeated resume states are validated in the restricted research subset. C6–C8 remain incomplete; next acceptance boundary is a real typed suspension operation, not further marker-only coverage. Production linkage and full release certification remain outstanding.

### M10.41 — Contextual managed ownership and typed failure

Implemented a checked-program continuation API sharing the canonical C emitter's
layouts, constructors, retain/release helpers and formatting. Frames now preserve
maps, nested arrays, records, sums, tuples and optionals. Borrowed parameters are
retained on capture; final-read aliases transfer ownership and still-live aliases
retain. Explicit initialized-owner bits protect cancellation at partial prefixes.
Native locals remain outside the persistent frame when no suspension crosses
that value's lifetime. Ordinary local reference counts stay non-atomic.

Typed terminal failure now publishes an owned single/union error to a caller-owned
result before destroying frame owners. Taking the error transfers it once;
repeated result/value cleanup is safe. The research scheduler distinguishes failed
from completed tasks and destroys a failed frame exactly once. Unknown effects,
inner failure propagation, general control flow and unsupported layouts fail closed.
Type/value depth and work budgets are checked before generic HIR traversal.

Local validation: 138 development tests passed (two existing opt-in tests ignored),
48 generated native executions across GCC/Clang optimized and ASan/UBSan, and four
standalone scheduler lifecycle executions. Managed fixtures enable the runtime
tracker; LeakSanitizer is disabled for host process tracing. Module integration
results are recorded in the accompanying validation report. No performance claim,
production scheduler integration or full release certification.

[ADR 0035](adr/0035-managed-continuation-ownership.md) records invariants, result
ownership and limits. Next: explicit continuation control flow/calls and checked
language-level suspension, preserving a direct path for non-suspending programs.
C6–C8 remain in progress; research-only milestones do not imply source sleep works.

### M10.42 — Executable source-to-continuation integration

Connected source parsing/checking, a research-only `sleep(int)` intrinsic binding,
transitive suspension inference, explicit sync contracts, bounded acyclic call
fusion, canonical owned frames and the timer scheduler. Ordinary source may now
run `main -> work -> pause -> sleep` through the opt-in research runner without
hand-authored HIR, a timer marker declaration or a C launcher. Each call gets
fresh locals; managed arguments and caller values survive repeated suspension.

The direct path uses the existing emitter and is tested for identical output,
including specialization, with no task/frame/scheduler dependencies. General CFG,
recursion, non-unit suspending calls, nested error propagation, dormant suspending
functions with direct main and source module integration remain explicitly
unsupported. The stable CLI remains unchanged. This is an integration prototype,
not production concurrency or completion of milestones 2–4.

Validation: 143 development tests; 84 native executions passed
(14 fixtures x GCC/Clang x debug/optimized/ASan+UBSan), four scheduler executions
and 16 module tests per compiler. See ADR 0036 and the
[source runner report](../research/continuations/INTEGRATION.md). No performance certification.

### M10.43 — Owned results from suspending source calls

Extended bounded call fusion to return supported scalar and managed values into
caller bindings, including terminal forwarding calls. Fresh result locals reuse
canonical construction, final-read ownership transfer, frame initialization and
cleanup. Returned parameters remain valid when the caller retains a live alias.
Calls nested within larger expressions remain rejected to preserve evaluation
and failure order. Synthetic results count toward existing expansion budgets.

The results fixture returns heap strings, records with arrays and an integer
used as a timer duration. Its cancellation driver checks before execution and
after every one of seven waits. See ADR 0037 and the source integration report.
This advances continuation-call validation within milestone 2; general CFG,
recursion, failure propagation and production source/module ABI remain open.

M10.43 validation completed: 145 development tests, 96 generated native
executions, four scheduler lifecycle executions and 16 module tests per compiler
passed. The native matrix uses debug, optimized and ASan/UBSan builds. No full
release certification or performance claim.

### M10.44 — Direct execution beside dormant suspending functions

Removed the research pipeline's whole-program rejection of dormant suspension.
When main is direct, emit its reachable checked call graph, remapping function
indices after pruning. Specialized calls and live recursive synchronous groups
retain the ordinary backend. The sleep signature and unreachable suspending
functions cannot enter direct emission. Type and sync-contract checks still
apply to every declaration before pruning; source locations are preserved.

The new fixture combines dead suspension, a dead suspending cycle, live
specialization and recursive factorial. It runs without scheduler linkage.
ADR 0038 records the boundary. General continuation CFG/calls/error propagation
remain open; this does not promote concurrency to the stable CLI or module ABI.

M10.44 validation: 147 development tests, 102 native executions across GCC/Clang
and debug/optimized/ASan+UBSan builds, four scheduler lifecycle executions, and
16 module tests per compiler passed. Unused generic templates are covered by the
unit regression too. LeakSanitizer is disabled on this traced host; ASan/UBSan
remain active. No full release gate or performance certification is claimed.

### M10.45 — Acyclic branch continuations

Added source `if`/`else` and nested joined branches across suspension in the
experimental runner. Call fusion preserves arm selection; graph lowering checks
initialization on every incoming edge and guards initialized frame slots on
resume. Canonical bool operations preserve short-circuit condition evaluation.
The existing straight-line emitter remains in use for branch-free functions.

The graph path conservatively retains owned aliases/locals until task cleanup;
per-edge release and frame minimization remain pending. A shared expansion budget
covers all nested arms. Backedges, mutation, early arm returns, recursion and typed
error propagation still fail closed. See ADR 0039 and the branch fixtures.
This advances milestone 2; it does not complete general CFG or production ABI work.

M10.45 validation completed: 152 development tests, 114 generated native
executions across GCC/Clang debug/optimized/ASan+UBSan configurations, four
scheduler lifecycle executions and 16 module tests per compiler passed. Native
negative resume checks terminate with guarded aborts. Emitter all-target Clippy
passed. LeakSanitizer is disabled on the traced host; ASan/UBSan remain enabled.
No full release certification or performance result is claimed.

## Mandatory language change completion rule

Every language or public API change must update affected tooling, examples and agent-facing interfaces in the same change batch. Follow the [language change completion contract](language-change-contract.md). Record validation and justify unaffected surfaces before marking a milestone complete.

### Documentation integrity gate

Every change requires a repository-wide search for affected documentation claims,
including README, references, ADRs, research, benchmarks, examples, editor and
agent documentation. Correct stale claims in the same batch, label historical
evidence and distinguish planned from validated features. Follow the mandatory
repository-wide documentation integrity section of the language change contract.

## SC1 execution checkpoint (2026-12-10)

On `language/sc1-consolidation`, explicit `fail value` and named constructor
shorthand `name:` are implemented through syntax, checking, native lowering,
module regressions, editor metadata and agent discovery. `fails` type display and
API discovery now agree. Existing error-return ABI and ownership machinery are
reused; checked-HIR/generated-C equivalence tests cover unchanged paths.

The semantic migration tool updated 13 checked standalone sources, including
benchmarks and error/ownership fixtures. Legacy contracts/implicit error returns
remain temporary compatibility while module sources and generated producers are
migrated. Do not mark the sixteen-item SC1 consolidation complete. See ADR 0040
and the current syntax-consolidation validation record. Scoped resources and
automatic concurrency inference remain deferred.
