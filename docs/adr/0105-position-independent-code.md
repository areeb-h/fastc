# ADR 0105: Position-independent generated C, the meta-optimizer's first stage

- **Status:** Proposed 2026-12-15 (research). Stage S2's names are
  implemented (2026-12-24): `fcmod_<hex>_` and `FCModuleType<hex>_`
  carry the module's path from the project folder; `#line` and position
  records still name the absolute file, and S1 and S3 are not started.
- **Date:** 2026-12-15
- **Builds on:** [ADR 0095](0095-measured-meta-optimization.md) (measured
  meta-optimization, its staged plan P0–P7 in
  [research/meta-optimization.md](../research/meta-optimization.md)),
  the M10.13–M10.22 native build measurements (roadmap.md), and an
  outside assessment of Fastc's self-optimization (2026-12-15) that
  proposed a meta-optimizer: adaptive pass ordering, caching by semantic
  fingerprints, PGO of the compiler, verified superoptimization and
  hardware cost models

## Context

ADR 0095 found that a cold build's cost is GCC's: Fastc's own phases are
1.2% of a build of its largest program, and GCC spends 84% of its time
generating code function by function. A meta-optimizer therefore pays
off first by giving GCC less to recompile, not by reordering Fastc's
passes. The assessment's "semantic fingerprint caching" idea is the one
that targets that cost, so it is measured here first.

Today the native caches are keyed on the exact generated C. That rule is
deliberate: M10.21 and M10.22 keep exact generated C as the authority
for native object reuse until semantic interface keys represent every
dependency. The question is how often the C changes when the program
doesn't.

### Measurements (2026-12-15, one 4-core container, GCC; informal)

**1. One comment line costs a full rebuild.** `fastc run
compiler/parse_dump.fc` (a 31,118-line translation unit), from a copy of
`compiler/`, after each edit to `syntax/parser.fc`:

| Edit | Time |
|---|---:|
| None (source cache hit) | 38 ms |
| A comment at the end of the file; a comment ending a line; a space before a parenthesis | 150–160 ms (check and emit, then the same C) |
| One comment line at the top of the file | 8.3 s (GCC recompiles everything) |

The last edit changes 7,536 lines of C: 4,767 `#line` directives and
1,854 checks carrying `__FILE__, <line>`, plus trace calls. With
positions replaced by a placeholder, the C before and after is
identical, line for line.

**2. How often edits move code without changing it.** Every non-merge
commit in this repository that touched `.fc` files (152 commits, 261
file edits): 42 edits (16%) changed no code, only comments and
whitespace; 39 kept every code line where it was, so they already hit
the exact C cache; 3 moved code to other lines and rebuilt for nothing.
For whole-program builds, position independence would save a rebuild in
about 1% of edits.

**3. Where it matters: reuse below the whole program.** In the 173
file edits that changed code, the edited files held 6,509 functions
afterwards: 862 changed or new, 5,647 unchanged, and 3,568 of the
unchanged (63%) now sat on other lines. Any reuse finer than the whole
program (per module, as M10.13–M10.18 measure, or per group of
functions) is defeated by those shifts: with today's C, such an edit
recompiles 4,430 functions; with position-independent C, 862, about
five times fewer.

**4. Directories.** (Measured before S2's names; names no longer
depend on the directory, `#line` still does.) Generated names embedded the module's absolute path
(`fcmod_<hex>_`, `FCModuleType<hex>_`) and `#line` names the absolute
file, so the same program in two checkouts, or under two file names,
is different C (ADR 0095, Consequences). That blocks sharing caches
across checkouts and the stage 2 / stage 3 bootstrap comparison
(P2).

### Where positions come from

In release builds (`-O3`, no `-g`), source positions reach the program
only through panic and failure reports: `FC_LOC` (`__FILE__,
__LINE__`), which `emit_c`'s `line()` rewrites to `__FILE__, <statement
line>` (56 emitter sites), the `#line` directives `src_line()` writes,
and `fc_trace_push` / `fc_trace_start`. 71 runtime functions take
`(const char *file, int line)`. Only `--debug` builds pass `-g`, where a
debugger needs `#line`.

## Decision

Make the generated C independent of where code sits, then reuse
compiled code by a fingerprint of that C. The fingerprint stays the
exact C text, so M10.21/M10.22's rule (exact generated C is the native
cache authority) holds unchanged: nothing is reused on a semantic key.

### Stage S1: positions leave function bodies

- Each function's checks name a position relative to the function: the
  function's position record (its file and first line) plus the line's
  offset within the function. A function's C then changes only when its
  own lines change.
- The position records are emitted into a separate small translation
  unit, compiled on its own; an edit that only moves code recompiles
  that unit and relinks.
- Release and `--fast` builds write no `#line`; `--debug` builds keep
  `#line` with absolute lines, since `-g` needs them; debug builds are
  for finding bugs, not for edit speed.
- Two forms of passing a position are measured before one is chosen:
  (a) the runtime keeps `(file, line)` and the call site reads the
  record (`p.file`, `p.line + d`), which GCC can usually sink into the
  failing branch after inlining; (b) the runtime takes `(const FcPos
  *p, int d)`, a link-time address and a constant, so nothing is read
  unless the check fails. (b) changes the 71 runtime signatures; (a)
  changes none. The kernel benchmarks (`bench/run.sh`), the resource
  counts and the binary sizes decide, against today's.
- Every message keeps its file and line: the golden tests, which print
  panic and trace positions, must pass unchanged.

**Exit evidence:** the comment-at-top edit above costs check, emit, one
small compile and a link (expected well under a second, against 8.3 s);
the generated C of every repository program is identical before and
after moving code (a test that inserts lines and compares); no
benchmark slower beyond noise.

### Stage S2: names independent of directories (ADR 0095's P2)

Module names in C (`fcmod_<hex>_`) come from the module's path relative
to the project root (or the entry file's directory for a single file),
and position records name files the same way, so a report still names
the file as the user knows it. Exit evidence: the same program in two
directories and under two file names gives identical C; then P2's
stage 1 / 2 / 3 rebuild comparison on the self-hosted parts.

### Stage S3: reuse below the program, by fingerprint

With S1 and S2, a function's C depends only on its code and on the
declarations it uses. Group functions into translation units whose
contents change together (M10.18's grouping, extended from modules to
single-file programs), key each unit's object by the hash of its exact
C, and relink. Exit evidence: on the 173 historical edits, replayed,
the functions recompiled per edit against today's whole-program
rebuild, and the edit-to-binary time, cold and warm; correctness by
comparing each reused binary's output with a clean build's. The group
size is chosen from that replay, not assumed.

### The assessment's other proposals

Each is placed in ADR 0095's plan; none runs in an ordinary build.

| Proposal | Place | Why |
|---|---|---|
| Semantic fingerprint caching | This ADR, S1–S3 | The fingerprint is the position-independent C itself, so reuse never trusts a semantic key |
| PGO of the compiler | P3 | Fastc's phases are 1.2% of a cold build; PGO of the Rust binary is measured there, generated programs after |
| Adaptive pass ordering | P6, offline only | Learned orderings need a stable pass list and many programs, and must land as a reviewed, versioned policy (ADR 0095 section 3) |
| Verified superoptimization | P5 / P7 | Waits for a measured expression-level gap; GCC wins the generated code's speed today |
| Hardware cost models | ADR 0096 (native code generation) | A cost model belongs to a backend that chooses instructions; with C, GCC holds it |

## Consequences

- The first three stages need no change to the language, its tooling
  or agent-facing interfaces: reports keep their files and lines.
- Generated C becomes harder to read by hand: a check names a record and
  an offset instead of a line. `fastc explain-c` keeps printing
  `#line` (it is for reading), so only built C differs.
- Debug builds keep today's C; cross-edit reuse is for release and
  `--fast` builds.
- If S1's measurement shows a hot-path cost in both forms, S1 stops and
  the ADR records why; S2 is independent of it.

## Not decided here

- The group size and grouping policy of S3, and whether single-file
  programs default to several translation units.
- Sharing native caches between users or machines; S2 makes it
  possible, its trust model is a separate decision.
- Any reuse keyed on semantic interfaces rather than C text
  (M10.23–M10.26's advisory history stays advisory).
