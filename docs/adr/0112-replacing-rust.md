# ADR 0112: Replacing the Rust compiler with Fastc

- **Status:** Proposed 2026-12-18, for the owner's approval
- **Date:** 2026-12-18
- **Builds on:** ADR 0071 (self-hosting, SH0–SH10), ADR 0072 (the
  parser port), ADR 0091 (syntax services), ADR 0097 (the checker port)
- **Supersedes:** ADR 0071 section 5's "whether a self-hosted component
  ever replaces its Rust counterpart" and SH10's "only if": the owner's
  direction is now to eliminate Rust

## Context

The owner's direction, 2026-12-18: "lets aim and eliminate rust
entirely". Self-hosting stops being research. The goal is a compiler
written in Fastc that replaces `crates/`, ships in releases and builds
itself.

ADR 0071 already scoped what is replaced: Rust only. The C runtime
(`runtime/`), the C shims of std (`std/*.c`), the C backend's output and
GCC or Clang all stay. Replacing C is a different problem and is not
proposed.

The Rust crates have no external dependencies: every `[dependencies]`
entry is another crate of this workspace. Nothing has to be found to
replace a crates.io library; everything to port is this repository's
own code.

## Decision

### 1. Inventory (main at 9873b08, measured 2026-12-18)

Lines are `wc -l` of the sources. "Parity" is the self-host script that
compares the two sides on every repository source plus a corpus; each
is a gate stage and each was last run identical on this branch.

**Ported, at parity:**

| Component | Rust | Lines | Fastc port | Lines | Parity (last run) | Speed (informal) |
|---|---|---|---|---|---|---|
| Lexer | `syntax/src/lexer.rs` | 995 | `compiler/syntax/lexer.fc` | 1,100 | `self-host-lexer.sh`: 644 files | faster |
| Parser and tree, views parsed | `syntax/src/parser.rs`, `parser/`, `ast.rs`, `module_path.rs`, `module_decl.rs`, `defaults.rs` | 4,267 | `compiler/syntax/parser.fc` | 4,289 | `self-host-parser.sh`: 37,192 fragments, 720 files | faster |
| Diagnostics rendering | `syntax/src/diag.rs` | 228 | `compiler/syntax/diag.fc` | 201 | `self-host-diag.sh`: 644 files | slower |
| Formatter | `syntax/src/fmt.rs` | 323 | `compiler/syntax/fmt.fc` | 399 | `self-host-fmt.sh`: 644 files | faster |
| Module paths, graph, std and package names | `module_graph.rs`, `std_library.rs`, `packages.rs` | 419 | `compiler/syntax/modules.fc` | 248 | `self-host-modules.sh`: 644 files | — |
| Symbol resolution | `module_symbols.rs` | 304 | `compiler/syntax/symbols.fc` | 348 | `self-host-symbols.sh`: 644 files | — |
| Module loader | `module_loader.rs` | 855 | `compiler/syntax/loader.fc` | 681 | `self-host-loader.sh`: 700 cases | faster |
| Checker: collection (SH4a) | `check/src/lib.rs` (part), `types.rs`, … | — | `compiler/check/decls.fc`, `types.fc` | 2,070 | `self-host-decls.sh`: 781 files (246 skipped) | faster |
| Checker: collection over module graphs (SH4e's first step) | `module_check.rs` (part), `module_indices.rs`, `qualified.rs` (part) | — | `compiler/check/graph.fc` | 364 | `self-host-decls.sh`: 133 graphs | faster |
| Checker: bodies (SH4b, SH4c, SH4d) | `expr.rs`, `stmt.rs`, `call.rs`, `args.rs`, `builtins.rs`, `text.rs`, `map.rs`, `record.rs`, `matching.rs`, `unpack.rs`, `tuple_assign.rs`, `lambda.rs`, `generic.rs`, `overload.rs`, `fail.rs`, … | — | `compiler/check/bodies.fc`, `slice.fc` | 7,688 | `self-host-bodies.sh`: 3,576 functions checked, 104 skipped | not yet comparable |
| Checker: bodies over module graphs and qualified names (SH4e's second and third steps) | `module_check.rs` (part), `qualified.rs`, `call.rs` (part) | — | `compiler/check/bodies.fc` (part), `graph.fc` (part) | — | `self-host-bodies.sh`: 133 graphs | not yet comparable |
| Checker: `extern` blocks (SH4f's first step) | `extern_fn.rs` | 311 | `compiler/check/decls.fc` (part), `bodies.fc` (part) | — | both scripts: no file skipped for `extern` | not yet comparable |
| Checker: `builtin` marks (SH4f's second step) | `builtins.rs` | 473 | `compiler/check/known.fc`, `decls.fc` (part), `graph.fc` (part), `bodies.fc` (part) | 240 | both scripts, with a fixture std: no file skipped for `builtin` | not yet comparable |
| Checker: type clauses (SH4f's third step) | `sealed.rs`, `json_options.rs`, `uuid_literal.rs`, `viewer.rs` | 749 | `compiler/check/decls.fc` (part), `bodies.fc` (part) | — | both scripts: 816 files (122 skipped), 28,195 functions checked; no file skipped for `sealed`, `opaque`, `literal`, `without` or `json` | not yet comparable |
| Checker: interfaces and operator constraints (SH4f's fourth step), with std.par's calls | `interface.rs`, `operator.rs`, `par.rs` | 699 | `compiler/check/decls.fc` (part), `bodies.fc` (part), `types.fc` (part) | — | both scripts: 1,178 files (160 skipped), 40,264 functions checked; no file skipped for `interface` or `operator` | not yet comparable |
| Checker: logs and panic holes (SH4f's fifth step) | `log.rs`, `parser/test_decl.rs` (the `assert` rewriting) | 439 | `compiler/check/bodies.fc` (part), `slice.fc` (part) | — | both scripts: 1,182 files (160 skipped), 41,427 functions checked; no function skipped for `panic-holes` or a log call | not yet comparable |
| Checker: layouts and bytes (SH4f's sixth step, first part) | `layout.rs`, `byte_order.rs`, `text.rs` (`to_str`), `region.rs` (`.copy()`) | 250 | `compiler/check/decls.fc` (part), `bodies.fc` (part) | — | both scripts: 1,186 files (159 skipped), 43,255 functions checked; no file skipped for `layout`, no function for `to_str`, `copy` or a byte-order method | not yet comparable |
| Checker: std.memory's blocks (SH4f's sixth step, second part) | `block.rs`, with the block cases of `call.rs`, `lambda.rs`, `expr.rs`, `unpack.rs` and `lib.rs` | 170 | `compiler/check/decls.fc` (part), `bodies.fc` (part), `graph.fc` (part) | — | both scripts: 1,274 files (135 skipped), 46,798 functions checked; no graph skipped for holding std.memory | not yet comparable |
| Checker: regions (SH4f's sixth step, last part) | `stmt.rs` (`Region`) | 4 | `compiler/check/bodies.fc` (part), `slice.fc` (part) | — | both scripts: 1,278 files (136 skipped), 46,870 functions checked; no function skipped for `region` | not yet comparable |
| Checker: explicit type arguments (SH4f's seventh step, first part) | `call.rs` and `args.rs` (their `targs`) | ~100 | `compiler/check/bodies.fc` (part), `slice.fc` (part) | — | both scripts: 1,283 files (136 skipped), 47,170 functions checked; no function skipped for `targs` | not yet comparable |

The ported front end is 27,799 lines of Fastc, plus 3,162 lines of
dump and benchmark programs.

**Not ported:**

| Component | Rust | Lines |
|---|---|---|
| View expansion | `syntax/src/ui/` | 2,444 |
| Test declarations, misc. | `syntax/src/testing.rs`, `lib.rs`, `ui_surface.rs` | 273 |
| Semantic interface keys (experimental) | `interface_key.rs` | 368 |
| Checker: domain features (SH4f, after its first six steps) | `route*.rs`, `sql_block.rs`, `table.rs`, `transaction.rs`, `predicate.rs`, `rows.rs`, `api.rs`, `openapi.rs`, `derive.rs`, `derive/`, `constant.rs`, … | ~6,600 |
| Ownership, region, borrow, block and bounds facts (SH5) | `ownership/`, `linear.rs`, `region.rs` (its refusals), `unread.rs`, `effects.rs` | ~4,460 |
| Suspension and frames (ADR 0107 C1) | `suspension.rs`, `continuation_plan.rs` | 337 |
| Lowering (SH4g): generic copies, specialization, defunctionalization | `generic.rs` (part), `specialize.rs`, `defunc.rs` | ~900 |
| Semantic optimization planning (SH6) | `semantic.rs`, `semantic_workspace.rs`, `symbolic.rs`, `periodic_pipeline.rs`, `polynomial.rs`, `analysis.rs` | 1,612 |
| HIR, visitors, profiles | `hir.rs`, `hir/`, `visit.rs`, `profile.rs`, … | ~1,400 |
| C generation (SH7) | `crates/emit_c` | 9,256 |
| SQL schemas and databases | `crates/data` | 2,991 |
| Driver and CLI (SH8): build, run, test, check `--json-v1`, fmt, docs, symbols, explain *, agent, db, package, lsp, the executable cache, the runtime build | `crates/cli` | 9,574 |
| Native-backend research (ADR 0096 NB0), not shipped | `crates/nir` | 2,868 |

Rust is 60,130 lines, 57,262 of them shipped. About a quarter of the
shipped compiler (the front end and about 7,000 of the checker's 24,000
lines) has a port at parity.

`crates/nir` is research that nothing in the compiler uses. It is not
ported. Its ideas move to Fastc only if ADR 0096's work resumes, and it
is deleted with the rest of `crates/` (git keeps it).

### 2. Milestones

Each milestone is accepted on ADR 0071 section 2's evidence (exact
parity on every repository source plus a corpus written against the
Rust branches, mutations that make the comparison fail, a gate stage,
timing recorded), plus the gate named for it here. Until R6, a change
to a ported Rust component's output changes its port in the same batch,
as now.

**R1. The checker, complete.** SH4c's last steps (overloaded and generic
calls, interfaces), SH4d (inferred error sets), SH4e (modules), SH4f
(domain features, one at a time), SH5 (ownership and effect facts),
suspension, and SH4g (lowering). *Gate:* the dumps cover the lowered
HIR and every fact, with **no function skipped** on any repository
source; `fastc check --json-v1` output identical for every golden,
`err_*` golden, example, recipe and std module.

**R2. C generation.** SH6 (semantic planning) and SH7 (`emit_c`).
*Gate:* **byte-identical C**, Fastc pipeline against the Rust compiler,
for every golden, example, recipe, std module and the repository's own
`compiler/` sources; in debug and release modes, with the research
controls that change the C (`FASTC_FORCE_RESUMABLE`, the optimization
profiles); and every golden run from the Fastc-made C.

**R3. The driver and CLI.** SH8: every command, the executable cache,
the runtime build, the LSP. *Gate:* the CLI integration tests
(`crates/cli/tests`) run against both binaries, with byte-identical
stdout, stderr, exit status and JSON; identical cache keys for the same
inputs; an LSP session transcript replayed with identical answers.

**R4. Bootstrap fixed point.** SH9. Stage 0 is the last release, built
from Rust. Stage 0 builds `compiler/` into stage 1; stage 1 builds stage
2; stage 2 builds stage 3. *Gate:* stage 2's and stage 3's C are
byte-identical, and so are their binaries under a pinned toolchain
(fixed flags, `-ffile-prefix-map`, `SOURCE_DATE_EPOCH`); stage 2
passes R2's and R3's gates against the Rust compiler. A diverse double
compilation (the compiler built once by the Rust compiler and once by
stage 2, then each building the compiler again) gives the same C, so
the chain can be trusted without trusting stage 0's binary alone.

**R5. Releasing from Fastc.** The release workflow builds the compiler
through R4's stages. The Rust compiler is still built in CI as a cross
check that must agree on R2's and R3's corpora, for at least one
release. Each release also ships the compiler's own generated C, so
building from source needs only a C compiler, not a previous binary
and not Rust. *Gate:* R4's gate in the release workflow, and a
security review of the workflow and packaging (section 5).

**R6. Authority flips** (section 6).

**R7. Deleting `crates/`.** After one release with the Fastc compiler
authoritative and no divergence in the cross check. The Cargo
workspace, its CI jobs and the Rust dumps go. The self-host scripts'
comparisons become regression tests against stored dumps.

### 3. What the language and std lack for this

| Gap | Needed by | Status |
|---|---|---|
| **Child processes**: run a program with an argument list (no shell), a controlled environment and folder; capture stdout, stderr and exit status; a timeout | the C compiler and archiver, `git` for packages, `pg_config`, `run` and `test` running the built program | **Open.** ADR 0074 gave `args()` and `env()` only. Design accepted in [ADR 0148](0148-programs-exit-status-files.md); needs a security review |
| **Filesystem**: list a folder, create folders, rename atomically, remove, temporary files, size, modification time and mode, set permissions, read a link, advisory locks | the executable cache, build locks, `test` and `fmt` over a folder, packages | **Partly open.** ADR 0074 and ADR 0094 gave reading, writing, `entry`, `link_entry`, `exists` and `canonical`. Design accepted in [ADR 0148](0148-programs-exit-status-files.md); needs a security review |
| **The process's exit status**: `exit(code)` | every command (`check` exits 1, usage errors 2) | **Open.** No way to set it today (`exit` is unknown). Design accepted in [ADR 0148](0148-programs-exit-status-files.md) |
| **Embedding files at compile time** | 103 `include_str!`/`include_bytes!` in Rust: std sources, runtime C and headers, the agent guide, recipes, `capabilities-v1.json` | **Open.** Design proposed in [ADR 0157](0157-embedding-files.md) |
| **Streaming standard input and output**: read a given number of bytes or up to a delimiter without waiting for the end of input; write and flush | the LSP and its framing | **Open.** std.io has `read_stdin(max)` only. Design proposed in [ADR 0149](0149-standard-input-and-output.md) |
| **Parallelism** | `test`, the runtime build, parallel link-time optimization | ADR 0107's C2 (`parallel`), landing on main. Until then the port runs these one at a time, correct but slower |
| **Mutable parameters** (ADR 0071's gap 3) | every pass threading state | **Closed** by ADR 0073 |
| **Files and arguments** (ADR 0071's gaps 1, 2) | every tool | **Closed** by ADR 0074 and ADR 0094 |
| **Self-containing types** (gap 4) | the trees | **Closed by design**: flat arenas, ADR 0072 |
| **Tuple assignment** | passes updating several values | **Closed** by ADR 0102 |
| **SHA-256** | the cache, `db` migrations | **Closed**: `std.crypto.sha256` (C, `std/crypto.c`); `crates/data`'s own copy retires |
| **Module-level constants** (gap 3) | keyword and std tables | Open; `match` serves meanwhile. Optional |
| **Performance of large programs** | the whole compiler | Measured at each milestone (section 4). A gap is fixed in the language or optimizer, as earlier gaps were, not worked around |

The four open ADRs (processes and exit status, filesystem, embedding,
streams) come before R3. None blocks R1 or R2, which read and write
files only.

### 4. Performance budget

**Today** (this container, 4 cores, release build, `fastc` at 9873b08
plus this branch; informal):

- Hello World: 854 ms cold (the cache empty, mostly the C compiler),
  5–6 ms warm (cached).
- `fastc check compiler/check/bodies.fc`: 27 ms, 15.8 MB peak memory.
- The compiler binary: 9.41 MB stripped (57.7 MB with the debug
  information the release profile keeps).
- The front-end port as a program: `compiler/drivers/bodies_dump.fc` is checked
  in 175 ms, generates 69,116 lines of C and builds cold in 9.7 s.

The coordinator quoted 0.79 s cold, 43 ms warm and 9.27 MB, measured
elsewhere; the budget is set against figures measured on the same
machine, side by side, whichever they are.

**Acceptable at each milestone**, Fastc against Rust on the same
machine and inputs:

- R1, R2: research measurements, recorded, not gates. A slice slower
  than Rust is accepted, as ADR 0071 allows.
- R3: `check`, warm `build` and `run`, `fmt` and the LSP's answers
  within 1.5× of Rust; peak memory within 2×.
- R5 (the first release from Fastc): within **1.1×** for those
  commands, cold builds within 1.1× (the C compiler dominates), peak
  memory within 1.5×, the stripped binary within 1.5×. A release that
  misses this does not ship from Fastc: the gap is fixed first.
- Building the compiler itself (the C of about 60,000 lines of Fastc,
  roughly four times the front end's 69,000 lines) is a developer cost,
  not a user one; partitioned and parallel builds (ADR 0104) bound it.

### 5. Security

`docs/security-guidelines.md` section 8 lists, among others, the
driver's C compiler invocation, its cache and module and package
loading, the checker's ownership, region, borrow, block and bounds
facts, `emit_c` code that omits or weakens a check, `std.fs`,
`std.process`, release packaging and new concurrency. The port keeps
their guarantees this way:

- **Byte-identical output is the first guarantee.** R1's fact dumps and
  R2's C comparison mean a fact the Rust checker proves, or a check the
  Rust backend keeps, cannot be dropped by the port unnoticed. Mutation
  testing (each change to the port must fail the comparison) extends to
  the fact and check-omission code, and a mutant the comparison misses
  in that code is reported privately, not committed (SECURITY.md).
- **The same tests on both binaries.** The existing adversarial and
  regression tests (path traversal, symlink escapes, lockfile pinning,
  cache poisoning, malformed input) run against both compilers from R3
  on. The loader port already passes the symlink-escape and
  outside-root fixtures.
- **Each section 8 path keeps its review.** Porting the C invocation,
  the cache, package loading and release packaging is reviewed as the
  original was, before it merges to main; so is each new std API the
  port needs (processes, filesystem), which is std.process and std.fs
  code.
- **The invocation stays shell-free.** The std.process ADR provides an
  argument list, never a command string, and an environment the caller
  lists, so the C compiler is invoked as the Rust driver does it today.
- **The cache keeps its keys and atomicity.** Content addresses over
  the same inputs (sources, flags, toolchain identity), written to a
  temporary file and renamed, under the same per-artifact locks; R3's
  gate compares the keys.

### 6. Which compiler is authoritative

- **Now until R5:** AGENTS.md's rule stands: "The Rust compiler in
  `crates/` is authoritative; a change to a ported Rust component's
  output must change its Fastc port in the same batch."
- **R5 (shadow release):** both must agree. A change lands in both, and
  CI fails on any divergence. A divergence is a bug in one of them; it
  is fixed where it is, never by copying the other's output.
- **R6, the flip:** after one release shipped from Fastc with no
  divergence. AGENTS.md then says the Fastc compiler in `compiler/` is
  authoritative and `crates/` is frozen, kept only as the cross check,
  taking fixes but no features.
- **R7:** `crates/` is deleted, and the rule names only the Fastc
  compiler.

### 7. Order of work

Porting continues in milestone order, R1 first. Its first four steps,
calls of generic functions, of functions sharing a name, inferred
`fails` and open error sets (ADR 0097 §15–§18), are at parity, which
completes SH4d. SH4e's three steps, declarations and bodies over module graphs and
qualified names (§20–§22), are at parity, so no function is skipped
for modules. SH4f, the domain features, goes in the order of ADR 0097
§23, one skip reason at a time; its first step, `extern` blocks, is at
parity, and `builtin` marks are next. The four std ADRs of
section 3 are written alongside R1 and R2, so that they are reviewed
and implemented before R3 needs them.

## Consequences

- The direction is fixed: each Rust component is ported, gated, then
  deleted. New compiler features land in both until R6, which doubles
  their cost for the length of the transition. Shortening the
  transition is the main lever: R1 and R2 are about 60% of what is
  left.
- Four std ADRs (processes and exit status, filesystem, embedding,
  streams) are needed. Each widens what Fastc programs can do, not only
  the compiler, and each is a section 8 change.
- Releases gain a source bootstrap (the compiler's own C), so Fastc can
  be built from source with only a C compiler.
- Nothing changes for users until R5, and R5 ships only within the
  performance budget.

## Not decided here

- The four std ADRs' designs. (Since written: ADR 0148, accepted, for
  processes, the exit status and the filesystem; ADR 0149 for streams and
  ADR 0157 for embedding, both proposed.)
- Whether module-level constants are worth a language change.
- Whether ADR 0096's native backend resumes, in Fastc.
