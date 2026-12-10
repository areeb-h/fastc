# ADR 0040 — SC1 explicit failure and named constructor shorthand

Status: implemented and development/native regression validated on
`language/sc1-consolidation`; full SC1 migration and release certification remain
open. Baseline: `c1db51a` (tree `b574cdd3beb3e1859fb1ec123eea1729b96b1a1a`).
Date: 2026-12-10.

## Grammar and semantics

Use `fn parse(text: str) -> int fails ParseError`, `fn work() fails Error`, or bare
`fails` for inference. `fail value` is a statement and a catch jump handler; it
requires an error record, sum or caught error union. Missing values and use as an
expression/identifier are rejected. A `fail` terminates its path for return
analysis. It cannot escape an anonymous lambda. Ordinary successful returns keep
their existing rules. The existing restriction that an ok type cannot also be a
declared error type is unchanged.

Check a failed payload independently from the function's success result. Validate
every member of a caught error union against the declared/inferred set. Lower to
the existing `HStmtKind::Raise`, owned error conversion and cleanup ledger. A
caught union can be explicitly failed into a compatible wider union. `fail`
starts an error trace at that statement, as existing explicit error returns did;
`?` keeps its existing propagation behavior. No exceptions, boxed result objects,
new heap representation, atomic reference counting or scheduler behavior is added.

In labeled constructor arguments, `name:` means `name: name`. The parser creates
the same labeled `Name` expression with the label's source span. It does not
change field lookup, type checking, argument order, duplicate checks, ownership
or generated code. It does not add general named function/method calls, map
shorthand, implicit coercions or stored projection functions.

## Compatibility and migration

SC1's final grammar has one canonical spelling. This intermediate batch retains
legacy `!` contracts and implicit error returns while maintained producers are
migrated; this is not a permanent compatibility mode and not SC1 completion.
`fails` is still a contextual signature word; `fail` is reserved. An ownership
fixture's boolean parameter `fail` was therefore renamed to `should_fail`.

The `sc1_fail_migrate` compiler example is a development tool for checked
standalone sources:

```sh
cargo run -p fastc --example sc1_fail_migrate -- --write source.fc ...
```

It uses token spans and checked AST contracts, not regex replacement. Each
candidate error return must preserve the entire typed HIR before it is accepted.
It preserves comments/string text and supports compact/unit signatures. It does
not migrate unchecked negative fixtures, module sources, generated templates or
implicit tail error expressions. The current pass migrated 13 standalone source
files; a second pass reports zero changes and 13 unchecked/module inputs skipped.
Strict legacy removal must wait for the remaining source-producer migration.

## Validation evidence

| Check | Completed result |
|---|---|
| Baseline workspace library/binary unit tests | 185 passed, two existing ignored |
| Development gate after implementation | 185 passed; Clippy and API/cache/runtime-capability checks passed |
| New syntax/checker/emitter integration tests | 12 passed |
| GCC native golden suite | 31 passed; one generated integer success oracle filtered |
| Clang native golden suite | 31 passed; same filter |
| Existing module suite | 16 passed per compiler |
| New cross-module syntax/ownership test | Passed under each compiler, debug and optimized |
| Embedded example execution | Passed |
| Checked/runnable example suite | Passed |
| Migration tool tests | Two passed; semantic equivalence and idempotence |
| Migrated source native equivalence | 12 original/migrated pairs matched status, stdout and stderr under debug ASan/UBSan |
| Editor tests | Eight passed |
| Workspace all-target Clippy | Passed with warnings denied |

The renamed keyword-conflict ownership fixture is covered by both golden suites;
it cannot be compiled with the new keyword under its old parameter spelling.
Its expected output and cleanup assertions were preserved. Error unions are
native-tested with strings/arrays, conversion to a wider set, inferred forwarding,
propagation, success and failure paths. New return/shorthand equivalence tests
require byte-identical generated C; this supports no added code on unchanged
paths, not a measured speedup.

LeakSanitizer cannot operate under this host's tracing; native reruns use
`ASAN_OPTIONS=detect_leaks=0` with ASan/UBSan and Fastc allocation tracking active.
An initial native run hit that restriction. Parallel golden runs also collided in
existing PID-derived generated filenames; final GCC and Clang runs were serial.
No assertions or thresholds were removed. The full generated integer success
oracle and full release gate were not run successfully for this batch. No
benchmark or performance ranking is claimed.

## Language-change and documentation audit

- Lexer/parser/AST: explicit statement, catch handlers and bounded structural
  traversal updated; labeled shorthand reuses the existing AST argument shape.
- Checker/HIR/emitter: termination, contracts, error union checks and canonical
  error lowering updated; existing ownership ABI retained.
- Formatter: token-preserving behavior retained, with parsing/idempotence tests
  for the new spellings. It is not a semantic migration tool.
- Module system: no grammar change in this batch; a real imported function using
  `fails`, `fail` and shorthand is built/run in debug/optimized modes under both
  native compilers. Module grammar consolidation remains a separate SC1 item.
- Editor: keyword highlighting, failure snippets and metadata drift tests updated.
  Existing compiler-backed formatting/diagnostics and method completion remain;
  no new navigation model or language-server support is advertised.
- Agent/API interfaces: quick reference, capabilities and displayed builtin error
  signatures updated. JSON schemas/status codes remain unchanged; API compatibility
  passed against the intentionally updated `fails` display baseline. Symbol
  inspection uses unchanged typed HIR and needs no schema change.
- Maintained examples/benchmarks/research/goldens: 13 semantically checked sources
  migrated. Generated Rust/shell producers and skipped module/negative sources
  remain transitional; the repository is not claimed fully canonical.
- Repository-wide claim search covered README, language reference/constitution,
  ADRs, design, roadmap, research, benchmark and example docs, editor and agent
  docs. Active conflicting `!`/error-return guidance was corrected; draft design
  and historical text/string ADRs are explicitly labeled with supersession notes.
  Historical benchmark measurements were not changed or presented as new evidence.

Deferred `using` and automatic concurrency inference are untouched. Remaining
SC1 items and strict grammar enforcement are not implied by this checkpoint.
