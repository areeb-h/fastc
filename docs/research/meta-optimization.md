# Meta-optimization: optimizing the optimizer, measured

Research record for the brief "Fastc — self-hosting and meta-optimization
research" (2026-12-15). Decision: [ADR 0095](../adr/0095-measured-meta-optimization.md).
Everything here was measured on one 4-core Linux container with GCC at
commit `3618c21` plus the profiling change; figures are single-machine
development evidence, not release claims. "Best of 5" means the fastest
of five runs.

## 1. Audit: what already exists

| Brief item | Present today | Where |
|---|---|---|
| Per-pass profiling | Coarse spans only before ADR 0095 (`frontend`, `emit`, native phases, partition phases); now check and emit phases too | `crates/cli/src/main.rs` `timing`, `crates/check/src/profile.rs` |
| Analysis reuse | Ownership facts computed once per emission and shared across partitions; recomputed by `borrow` and `region` checks and by `explain resources` | `crates/emit_c/src/lib.rs` `Proofs::of`, `crates/check/src/ownership/mod.rs` |
| Fixed points | Error-set inference reruns all bodies until no set grows; ownership iterates recursive components, capped at 64 passes and by `Budget` | `crates/check/src/lib.rs`, `module_check.rs`, `ownership/mod.rs` |
| Incremental work | Exact generated-C and executable caches; partitioned native builds with per-partition object reuse (research control); semantic snapshots advisory only | `crates/cli/src/executable_cache.rs`, `module_cli.rs`, `crates/check/src/interface_key.rs`, roadmap M10.13–M10.22 |
| Compiler data structures | HIR indexed by `usize` (locals, functions, fields) but expressions are boxed trees with inline `Ty`; no string or type interning; AST and tokens carry `u32` spans | `crates/check/src/hir.rs`, `crates/syntax/src/diag.rs` |
| PGO / LTO | None for generated programs or the compiler; generated C at `-O3 -ffunction-sections -fdata-sections`, `--gc-sections`; Cargo release profile sets only `debug = 1` | `main.rs` `cflags`, `Cargo.toml` |
| Tuning knobs | 16 `FASTC_*` research switches, off the supported surface; `FASTC_OPT_PROFILE=canonical` turns optional optimizations off as a reference | `docs/optimization-inventory.md`, `research/optimization-profile.md` |
| Verified rewrites | No rule language, peephole pass, SMT or e-graphs; hand-written matchers that plan guarded regions without rewriting HIR, checked by exhaustive small-domain, randomized and independent oracles | `crates/check/src/semantic.rs`, `symbolic.rs`, `crates/emit_c/src/interval.rs`, `crates/cli/tests/oracle/`, ADR 0032 |
| Bootstrap | SH0–SH10 planned; SH1–SH3c, SH4a, SH4b, SH4c's first five steps and SH4d's first at parity; stage 1–3 rebuilds (SH8–SH9) not started; diverse double compilation not mentioned | ADR 0071, `research/selfhosting-closure.md` |
| Benchmarks | Kernels against C, Go and Rust (`bench/run.sh`), resource counts (`bench/resources.py`, in the gate), module and partition build timings | `bench/` |

## 2. Measurements

### Where a build's time goes

Cold builds (fresh cache), `FASTC_TIMING_FILE` with the phase profile:

| Program | C compile+link | runtime objects | load | check | emit |
|---|---:|---:|---:|---:|---:|
| `compiler/parse_dump.fc` | 7,819 ms | 865 | 15.2 | 38.4 | 44.3 |
| `compiler/symbols_dump.fc` | 7,672 | 661 | 17.5 | 30.4 | 43.8 |
| `examples/recipes/library_api.fc` | 5,597 | 873 | 10.9 | 27.9 | 27.5 |
| `tests/golden/catch_blocks.fc` | 1,167 | 780 | 3.5 | 4.9 | 7.0 |

Inside check and emit for the parser driver: `check.bodies` 23.0,
`ownership.analyze` 22.3 (all of `emit.proofs`), `emit.functions` 21.7,
`check.generic` 3.8, `check.defunc` 2.7, `check.specialize` 2.5,
`check.collect` 2.2, `check.refusals` 1.2 ms.

Over the corpus (300 programs that check and emit, `explain-c`, so no
native step): `emit.functions` 572 ms, `module_load` 388, `check.bodies`
376, `ownership.analyze` 270, `check.collect` 104, `check.generic` 101,
`check.defunc` 63, `check.refusals` 31, `check.specialize` 16 ms.
Error-set rounds: 1 in 296 programs, 2 in 4. Ownership analysis runs:
1 in 287, 2 in 12, 3 in 1; the repeated runs cost 9 ms in all.

`fastc check` on the largest programs: 58–62 ms (parser and symbols
drivers), 14 ms for the formatter driver.

### The C compiler

The parser driver's C, one translation unit, compiled alone with the
build's flags (best of 1, the times are long):

| Level | Compile | Object | Run, best of 5 (1.8 MB of input) |
|---|---:|---:|---:|
| `-O0` | 1,466 ms | 913 KB | 299 ms |
| `-O1` | 4,824 | 790 KB | 192 |
| `-O2` | 7,208 | 716 KB | 168 |
| `-O3` | 8,122 | 763 KB | 163 |

Output identical at every level. `-ftime-report` at `-O3`: 84% of wall
time in "callgraph functions expansion" (per-function RTL generation and
optimization), 10% in IPA passes, 5% parsing. The largest generated
functions are the dump's 1,080-line `main` and the parser's 300–580-line
functions; 258 functions hold 22,297 of the 25,006 lines.

Every generated name carried the module's absolute path in hex
(`fcmod_2f686f6d65…`): the same program in another directory was
different C. (Historical: since ADR 0105 stage S2's names, a project
module's names carry its path from the project folder; `#line` still
names the absolute file.)

## 3. What the measurements mean

1. **Today the compiler's cost is GCC's cost.** Fastc's own phases are
   about 1% of a cold build of its largest program. Making them twice as
   fast saves 50 ms of 8.8 s. The levers are the amount of C, how much
   of it is recompiled, and in how many parallel units.
2. **The brief's priorities 2 and 3 have no target yet.** The
   error-set fixpoint already converges in one round almost always; the
   repeated ownership analysis is 9 ms per 300 programs. They become
   relevant when the self-hosted checker runs at scale; the phase
   profile will show it then.
3. **`-O3` buys little over `-O2` here** (3% of run time for 11% of
   compile time) but the brief's rule applies: no policy change without
   the kernel, HTTP, JSON and numeric benchmarks measured the same way.
4. **Bootstrap needs path-independent output** before stage 2 and
   stage 3 can be compared byte for byte from different directories.

## 4. Literature and how it maps

These are references for ideas, not dependencies or architectures to
copy.

| Area | Reference | What applies to Fastc |
|---|---|---|
| Verified peepholes | Alive / Alive2 (Lopes, Lee, Hur, Liu, Regehr; PLDI 2015, 2021) | Express a rule with preconditions and check refinement, including undefined and poison values; for Fastc, checked overflow and panics are the semantics a rule must preserve. A development-time checker, never a production dependency |
| Rule discovery | Souper (Sasnauskas et al., 2017) | Offline synthesis of cheaper expressions from real code, verified, then hand-reviewed into the optimizer |
| Equality saturation | egg (Willsey et al., POPL 2021) | E-graphs with rebuilding make bounded local saturation affordable; only worth it once a measured expression-level gap exists |
| Phase ordering | Milepost GCC (Fursin et al., 2011) | Learned pass ordering needs many programs and a stable pass list; offline at most, as a versioned policy |
| Incremental computation | Salsa (rust-analyzer), Adapton (Hammer et al., PLDI 2014) | Demand-driven, memoized queries with dependency tracking; the shape for the editor path and for a self-hosted checker, matching `interface_key.rs`'s advisory snapshots |
| Compiler PGO / LTO | GCC `-fprofile-use`, LLVM PGO, BOLT | Cheapest test of what the compiler binary gains; measure against build complexity |
| Verified compilation | CompCert (Leroy, CACM 2009) | Proof is out of reach; differential oracles (the Rust compiler, the independent integer oracle) are Fastc's practical counterpart |
| Bootstrap trust | Diverse double-compiling (Wheeler, ACSAC 2005; thesis 2009) | Compile the Fastc compiler with stage 0 and with an independent path, then compare stage 2 outputs; needs path-independent output first |
| Fixed-point analysis | Abstract interpretation (Cousot and Cousot, POPL 1977) | Widening and bounded iteration give the convergence guarantee the ownership analysis already approximates with its 64-pass cap |

## 5. Staged plan

Each stage needs the one before; each lands only with a before/after
measurement on the corpus above and its correctness evidence.

| Stage | Work | Depends on | Status |
|---|---|---|---|
| P0 | Phase profile of check and emit | — | Done (ADR 0095) |
| P1 | Native build: measure C size per construct; compare `-O2`/`-O3` on all benchmarks; carry M10.18's partition grouping to single-file builds where it wins | P0 | Proposed |
| P2 | Path-independent generated names (root-relative module paths), then a stage 1 / 2 / 3 rebuild check on the parts already self-hosted | — | Proposed; [ADR 0105](../adr/0105-position-independent-code.md) S2 |
| P2a | Position-independent C: source positions out of function bodies, then reuse below the whole program keyed by the exact C (ADR 0105 S1, S3) | — | Proposed ([ADR 0105](../adr/0105-position-independent-code.md)) |
| P3 | PGO and LTO experiments: the Rust compiler binary first, then generated programs; record build cost against gain | P1 | Proposed |
| P4 | Self-hosted checker (SH4) profiled with the same phase names; worklist or shared facts only where its profile shows them | SH4, P0 | Waiting |
| P5 | Rule format with exhaustive small-domain checks and randomized differential tests, starting with integer and boolean identities; SMT as an optional development tool | measured need | Waiting |
| P6 | Offline tuning (coordinate search, successive halving) of thresholds that exist by then, producing versioned policies | P1, P3 | Waiting |
| P7 | Bounded local equality saturation | P5, measured need | Waiting |

### Positions in the generated C (2026-12-15)

Measured for [ADR 0105](../adr/0105-position-independent-code.md):
one comment line at the top of `syntax/parser.fc` makes `fastc run
compiler/parse_dump.fc` take 8.3 s instead of 150 ms, because 7,536 lines
of its 31,118-line C carry line numbers; with them replaced, the C is
identical. In the repository's history (261 `.fc` file edits), 3 edits
moved code without changing it; but in the 173 edits that changed code,
63% of the unchanged functions in the edited files moved to other lines,
so reuse finer than the whole program would recompile 4,430 functions
where 862 changed.

## 6. Rejected or deferred, with reasons

- **A worklist for error-set inference:** converges in one round in 99%
  of programs.
- **Sharing ownership facts from check to emit:** 9 ms over 300
  programs, against coupling check's and emit's HIR addresses.
- **Changing `-O3` now:** one program measured; the policy decides the
  speed of every user program.
- **A compiler that rewrites its own source:** non-deterministic and
  unverifiable; out of scope by the brief's constraints.
- **Superoptimization before P1:** the bottleneck is code volume and
  native compile time, not missed algebraic identities.
