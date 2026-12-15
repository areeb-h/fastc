# Coordinated self-hosting closure programme (proposed)

This is a dependency and acceptance register, not a claim that gaps are closed.
Keep accepted ADRs authoritative. No new syntax is accepted here.

P0: ABI: specify versioned scalar/buffer/opaque-handle boundary, explicit
lengths and capacities, caller-owned outputs, status codes, no internal
RC layouts, no callbacks initially, no unwinding across boundary.
Validate null/length/aliasing contracts; arbitrary foreign pointers remain
trusted. Define initialization, shutdown, destructor and thread rules.
Build an export adapter for one pure function before system calls.
System APIs: bounded file reads, atomic artifact publication, directory
enumeration, explicit environment access and argv-based process launch
without shell interpretation. Reuse existing native driver until parity.

P0: modules: finish qualified types/constructors, separate display names
from native identities, preserve source provenance, test cross-module
visibility and split goldens. No generic module syntax until specified.
P0: borrowing: extend existing proven read-only contracts to arrays only
after auditing alias, mutation, escape, failure and cleanup edges. Unknown
calls retain canonical ownership. Verify independently and count RC events.
P0: indexed storage: nominal IDs, append-only arrays, bounded validation,
arena-local provenance; no unchecked public index conversion. Prototype
backward-edge expression storage in research/selfhost-core/arena.fc.
P1: generics: separate ADR for type parameters, inference, constraints,
recursive instantiation budgets and specialization identity. No implicit
boxing or arbitrary compile-time execution. Measure code growth.
P1: stored functions: follow proposed ADR 0008; finite target sets, direct
known calls, captured values, cleanup, bounded dispatch. Revisit ABI and
separate compilation before acceptance.
P1: collections: interning, bitsets, builders, wide literal arithmetic,
region planning; implement as libraries where possible. Preserve UTF-8,
checked arithmetic and deterministic iteration. Measure matched Rust
representations rather than attributing algorithm wins to language.
P1: full lexer/parser: exact token spans, interpolation, numeric overflow,
diagnostic order and recovery. Bound recursion, token and diagnostic work.
Lexer: exact parity checked by the gate (ADR 0071 SH1, 2026-12-14). Parser:
types, patterns and expressions at exact parity on harvested fragments, also
gated (ADR 0072 SH2a, 2026-12-14), then statements and blocks (SH2b) and
declarations and views as whole files (SH2c); view expansion not ported.
Diagnostics rendering (SH3a), the formatter (SH3b) and module paths, the
import graph, symbol resolution and the module loader (SH3c) at exact
parity, gated; the checker's declarations (SH4a, ADR 0097) and the core of
its function bodies (SH4b's first two steps) too (ADR 0091, 2026-12-15).
P1: semantic analysis/emitter: exact types, errors, source locations,
ownership and generated behavior; independent oracle.
P2: concurrency/incremental: explicit bounded tasks, cancellation,
deterministic publication, exact dependency identities; not required for
initial sequential bootstrap.
P2: bootstrap: pinned stage0 Rust compiler and native toolchain, stage1
Fastc compiler, stage2/3 rebuild, normalized artifact comparison plus
independent semantic tests. Retain Rust if faster on required workloads.
Agent interface: revision-bound compact deterministic inspection of
definitions, dependencies, diagnostics and proof decisions; no model,
telemetry, autonomous promotion or hidden execution.

New graph candidate mirrors Rust module_graph iterative DFS, source order,
cycle witness, longest dependency depth and budget precedence. Uses a
preallocated logical stack and signed indices; negative inputs are rejected.
Compare valid nonnegative inputs with Rust, exact errors and ordering,
including disconnected graphs, diamonds, duplicate edges and cycles.
Measure conversion, allocation, RC, CPU, RSS and wall time. Arena candidate
only validates a small expression graph; it is not a parser or evaluator.
All candidates remain uncompiled and untested by owner instruction.
No production Rust removed. No ABI, generics, borrowing or bootstrap
implementation is claimed by this register.

## Native filesystem checkpoint

- df86f83 / ce123c5: bounded POSIX regular-file read ABI, validated by the owner with GCC and Clang optimized builds and ASan/UBSan.
- 1c59349: bounded atomic sibling-file replacement and round-trip tests; validation pending.
- Both use explicit lengths and status codes, with an 8 MiB ceiling. Parent directories are trusted; this is not a sandbox. Atomic replacement is not crash durability and does not preserve permissions.
- Next acceptance milestone: executable Fastc source reads a file, processes its contents, and writes a result with typed failures. Met 2026-12-14 by `std.fs` and `std.process` ([ADR 0074](../adr/0074-std-fs-process.md), experimental: whole files, typed `FsError`, `args()`), tested in `crates/cli/tests/std_files.rs`. std.fs's `write` is not this checkpoint's atomic replacement, and has no size ceiling; directory enumeration, environment access and process launch remain open.
- Optimization defaults: owner validated e80c713 targeted tests; full cross-compiler workspace gate remains outstanding. No new performance claim.
