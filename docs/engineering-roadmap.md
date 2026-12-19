# Fastc engineering roadmap

## Standard library expansion (SL0–SL12)

The [standard library and agent-native roadmap](standard-library-roadmap.md)
tracks mathematics, text/Unicode, collections, JSON, encodings, system I/O,
time, networking, security, developer tooling and official integrations with
explicit acceptance gates. It runs alongside existing compiler and concurrency
milestones; accepted ADRs remain authoritative.


Status: proposed execution roadmap; accepted ADRs remain authoritative.
Goal: explicit intent, implicit mechanics; predictable native performance,
secure resource handling and compact agent-readable contracts.

| Milestone | Status | Acceptance |
|---|---|---|
| M1 Compiler | Operational subset | Native execution, typed errors, deterministic cleanup |
| M2 Semantic optimization | Targeted defaults validated | Full cross-compiler gate and matched workload measurements |
| M3 Native I/O | Whole-file read and write shipped in std.fs ([ADR 0074](adr/0074-std-fs-process.md), Preview since ADR 0070 batch 3), with typed `FsError`; replacing a file atomically is still pending | Fastc executable reads, processes and atomically writes a file with typed failures |
| M4 Modules and packages | Local modules implemented (qualified types and constructors, ADR 0041, 2026-12-11) and Preview since the module contract (ADR 0113, ADR 0070 batch 4, 2026-12-18); packages implemented, experimental (ADR 0051), pending a decision on ADR 0053 | Provenance, locked offline dependencies |
| M5 Structured data | Typed JSON encoding and decoding shipped (ADRs 0056 and 0060, experimental), with a parser fuzz run in the goldens (`std_json_fuzz`); an independent malformed-input oracle is pending | Bounded JSON parser, typed decoding, independent malformed-input oracle |
| M6 Applications | HTTP prototypes; at v0.2.6 SQL checked against the schema on SQLite and PostgreSQL, with transactions, table records and UUIDs (ADRs 0083, 0084 and 0100, experimental); at v0.2.7 std.time (ADR 0106, experimental) and route tables checked through `same_origin`, `cors`, `mount` and `through`; next PG2/PG3 and DB7 | Real HTTP and database application, explicit resource lifetimes |
| M7 Concurrency | Managed continuation research validated; production integration pending; design accepted 2026-12-15 in [ADR 0107](adr/0107-structured-concurrency.md) after two owner reviews (structured scopes, inferred suspension, budgets with chain reserves and a worker budget, `CommitUnknown` never masked, slices in the order C1, C2, C4, C3, C5, C6, C7); C1, resumable lowering with no new syntax, implemented 2026-12-15 (stackless frames for every function that can reach std.time's `sleep`, one root task, forced lowering of the golden suite and cancellation at every resume point checked by `crates/cli/tests/resumable.rs`); C2's request tasks in std.http implemented 2026-12-17 (a handler that sleeps is parked, cancelled on disconnect or deadline, configurable task and frame limits with 503 on refusal, 504 on handler timeout; ADR 0107's *C2 implementation record*); the rest of C2 and promotion are pending | Bounded tasks, cancellation, cleanup and race tests |
| M8 Agent-native semantic engine | Buffer validation passed; SE0–SE8 pending | [Semantic engine acceptance plan](agent-native-semantic-engine.md): LSP, revision-bound queries, verified edits, measured resource/task cost |
| M9 Self-hosting | Research, becoming the plan to eliminate Rust in [ADR 0112](adr/0112-replacing-rust.md) (proposed: milestones R1 checker, R2 C generation, R3 driver, R4 bootstrap fixed point, R5 releases from Fastc, R6 authority flip, R7 `crates/` deleted); [ADR 0071](adr/0071-self-hosting.md) slices SH0–SH10 proposed, SH1 lexer at exact parity (362 files, gate stage), lexing faster than the Rust lexer since its rewrite on ADR 0073 `mut` parameters (informal), replaces nothing; SH2 parser designed in [ADR 0072](adr/0072-self-hosted-parser.md) (proposed), SH2a expressions, types and patterns, SH2b statements and blocks and SH2c declarations and views at parity (20,835 fragments, 508 whole files, gate stage), parsing faster than Rust (informal); SH3 designed in [ADR 0091](adr/0091-self-hosted-syntax-services.md), SH3a diagnostics rendering (slower than Rust) and SH3b formatter (faster, informal) at parity, SH3c module paths, graph, symbols and the module loader (on ADR 0094) at parity, gate stages; SH4 designed in [ADR 0097](adr/0097-self-hosted-checker.md), SH4a declarations and SH4b's six steps, the core of function bodies, then arrays, tuples, indexing, fields, places, `for` over arrays and `if let`, then building records and variants and `with`, then `match` and patterns with exhaustiveness and unreachable arms, then unpacking and tuple assignment, then map literals and slices (SH4b's constructs; `panic` messages with holes wait for SH4f's `Log` checks), SH4c's seven steps, calls of the program's own functions, method calls, lambdas, function types, generic types and generic function bodies, calls of generic functions and calls of functions sharing a name (R1's first two steps), and SH4d's three, declared failure, inferred error sets and open error sets, at parity (its timing is not yet comparable with Rust's: the Rust dump also checks the functions the port skips); native code generation without GCC measured and staged in [ADR 0096](adr/0096-native-code-generation.md) (accepted as research; NB0 prototype 1, slice 2 (`[int]` reads, a bounds proof) and slice 3 (owned `[int]` values, verified releases), slice 4 (`float`, `[float]`, `[bool]`), slice 5 (`str`, `[str]`), slice 6 (records, arrays of records), slice 7 (functions that can fail, `?`, `catch`) slice 8 (`map`, `filter`, `reduce`, `any`, `all`, `print` of several values) and the builtins slice (`sum`, `min`, `max`, `abs`, rounding, `contains`, `repeat`, `take`, slices) and resource parity (the C backend's allocation, byte, peak, retain and release counts, never more, checked by a test) maps (`int` or `str` keys, scalar or string values), tuples (locals, results, destructuring) and arrays of tuples (`m.pairs()`, `sort_by`) string piece loops and printing arrays in `crates/nir`; NB-A shipped as the experimental `--fast` build, [ADR 0103](adr/0103-fast-builds.md); NB-B as parallel link-time optimization for large release builds, [ADR 0104](adr/0104-parallel-release-builds.md); NB-C measured; NB-D drops the bounds check on stores in hoisted range loops) | Independent parity, reproducible bootstrap; retain Rust where superior |
```mermaid
flowchart TD
 A[Typed source] --> B[Semantic analysis]
 B --> C[Verified optimization]
 C --> D[Native lowering]
 D --> E[Executable]
 F[Native ABI] --> E
 G[Locked packages] --> B
 B --> H[Agent inspection]
 C --> H
```

## Current owner priority — native numerical computation (2026-12-11)

Execute [NC0–NC13](numerical-computation-roadmap.md), beginning with numeric contracts and reproducible baselines. Preserve existing syntax, compiler and runtime. Semantic tooling is paused at validated baseline 3b61881; its acceptance requirements remain open.

## Previous owner priority — production semantic tooling (2026-12-11)

The [agent-native semantic engine](agent-native-semantic-engine.md) was the previous
production tooling priority on main. On resumption, execute SE0–SE8 in order; start with source
providers and immutable snapshots. Preserve the compiler, syntax and runtime.
Earlier native-I/O and concurrency sequences below remain open historical work,
not the immediate execution order. No research feature is promoted by this change.

## Earlier native-I/O execution batch

1. Validate native atomic replacement and descriptor handling.
2. Specify and implement a narrow native import boundary with explicit
   ownership and typed failures; avoid premature general FFI.
3. Integrate bounded file reads and writes with runtime ownership.
4. Exercise a standalone file-processing program under canonical and auto
   profiles, including missing files, limits and invalid UTF-8.
5. Record actual latency, peak RSS, allocation and binary-size measurements.
6. Finish package identity before expanding libraries (qualified module types landed in ADR 0041).

Current native ABI lives under research/selfhost-abi; it is not yet callable
from Fastc. Parent directories are trusted; atomic replacement is not
durability. No new syntax or performance claims are accepted by this roadmap.

Work in coherent implementation batches, with targeted validation and
milestone acceptance evidence. Do not promote experiments on speculation.

## Execution discipline

Owner direction: continuation means implementation, not a plan-only turn. Batch related changes, commit production tooling on main; keep experimental work isolated, document actual validation and blockers, and avoid requesting repeated approval. Milestones require executable acceptance evidence; documentation alone does not close them.


## Historical owner priority — concurrency (2026-12-10)

At this checkpoint the concurrency sequence took priority over the earlier native-I/O batch.
M10.41 validates contextual managed frames and terminal typed failures under the
research scheduler: 138 development tests, 48 generated native executions,
32 module integrations and four scheduler lifecycle executions passed locally.
This is not production suspension or release certification. Next generalize
verified frame/control-flow contracts and establish an actual typed suspension
primitive with explicit rejection of unsupported production lowering. Preserve
direct native calls for non-suspending functions. See ADR 0035 and the main roadmap
for ownership invariants and remaining concurrency milestones.

M10.42 now connects an opt-in source `sleep` binding, transitive sync checks and
bounded acyclic unit-call fusion to the owned continuation emitter and scheduler.
Validation: 143 development tests, 84 native executions, 32 module integrations
and four scheduler lifecycle checks. The stable CLI and production ABI remain
unchanged. See ADR 0036; general CFG/calls/error propagation remain next.

M10.43 extends that research pipeline to owned returned values and terminal return
forwarding, with cancellation coverage at every wait in the result fixture.
General expression evaluation, CFG, recursive child calls and typed failure
propagation remain the next continuation dependencies; see ADR 0037.

M10.44 removes an integration restriction on the direct path: unused suspending
functions no longer force rejection or scheduler linkage. Checked reachability
preserves specialization, recursion and source locations. See ADR 0038.

M10.45 introduces acyclic branch continuations with checked joins, initialized
frame slots and cancellation cleanup. This is the first control-flow integration
beyond straight-line call fusion. Next dependencies include loop/mutation
semantics, early returns, graph liveness and recursive child-frame calls.

## Mandatory language change completion rule

Every language or public API change must update affected tooling, examples and agent-facing interfaces in the same change batch. Follow the [language change completion contract](language-change-contract.md). Record validation and justify unaffected surfaces before marking a milestone complete.

### Documentation integrity gate

Every change requires a repository-wide search for affected documentation claims,
including README, references, ADRs, research, benchmarks, examples, editor and
agent documentation. Correct stale claims in the same batch, label historical
evidence and distinguish planned from validated features. Follow the mandatory
repository-wide documentation integrity section of the language change contract.
