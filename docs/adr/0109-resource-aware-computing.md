# ADR 0109: Resource-aware computing: one model for streams, budgets and allocation

- **Status:** Proposed 2026-12-19. Design only, and no syntax is
  proposed (section 9). The one piece begun: section 7's counter checks
  run for NIR in `cargo test -p fastc_nir` (ADR 0096 section 17), the
  start of RA8; its other checks are not.
- **Date:** 2026-12-19
- **Numbering:** 0109 was left free on every branch for this ADR (ADR
  0115's numbering note); main's highest ADR is 0115.
- **Builds on:** ADR 0059 (resource efficiency, RI0 counters, RI1
  fusion), ADR 0066 (systems memory: S2 borrowing, S4 mapping, S5
  regions, S6 pools, S7 blocks, S8 resource contracts), ADR 0067
  (ownership O1–O6), ADR 0083 (the `rows` cursor, section 10), ADR 0074
  and ADR 0094 (std.fs), ADR 0096 (native code generation), ADR 0107
  (structured concurrency: budgets, cancellation, deadlines), ADR 0110
  (A3, bounded file reading, decided), ADR 0112 (replacing Rust).

## Context

Two outside documents asked for Fastc to use less memory: zero-copy
data, fusion, streaming, arenas and memory budgets, with a proposed
`memory limit 64.mb { … }` block and an example summing 100 million
numbers in 8 MB. The second asked for one foundation instead of
separate features, with streaming as a general capability, budgets that
nest, optimizations that survive a change of backend, independent tests
and benchmarks, and no syntax until the semantics, guarantees and costs
are known.

### What exists, measured on main at 48a01107

The counts below were measured again for this ADR with the RI0 counters
(`-DFC_RESOURCE_METRICS`), GCC, the canonical profile (optimizations
off) against `auto`. They match ADR 0067's records; bytes moved a little
since.

| Workload | Mechanism | Allocations | Bytes allocated | Peak live bytes |
|---|---|---|---|---|
| `bench/resources/record_pipeline.fc` | RI1 fusion | 82 → 2 | 54,708,392 → 2,097,192 | 4,727,752 → 2,097,192 |
| `bench/resources/remap.fc` | O4 reuse in place | 2,003 → 3 | 8,008,040,096 → 8,000,096 | 16,000,080 → 8,000,096 |
| `bench/resources/requests.fc` | O5 `region` | 36,000 → 1 | 1,314,230 → 4,096 | 744 → 4,096 |

`requests` is not a profile switch: the region is written in the
source. The 36,000 row is the same program with `region request {`
replaced by `if true {`. Each mechanism also has a test whose counts
were written before the run: `crates/cli/tests/resources.rs` (fusion,
reuse) and `crates/cli/tests/regions.rs` (regions); all 13 pass on this
main.

Also in place:

| Component | Where | What it gives this ADR |
|---|---|---|
| Ownership facts: last use, moves, uniqueness | ADR 0067 O1–O4 | When a value can be reused or freed early |
| `borrow` and `mut` parameters | ADR 0066 S2, ADR 0073 | Read-only and in-place access with no count |
| Escape checking | O5 regions | Proof that nothing made in a block outlives it |
| Owned blocks | O6, `std.memory` | Manual memory with every leak refused |
| Slices and views | ADR 0049 | Zero-copy substrings and subarrays |
| Record layouts | ADR 0069 | Fixed bytes, `read_le`/`write_be` |
| One allocator, counted | RI0, `fc_rt_al` | Every string, array and map goes through one place |
| A cursor only a loop takes | ADR 0083 §10, `db.rows[T]` | A bounded, typed stream with cleanup on every exit, already shipped |
| Budgets that draw instead of multiply | ADR 0107 §6 | Hierarchy, chain reserves, back-pressure, `BudgetExceeded` |
| Cancellation that runs drops | ADR 0107 C1 | A stream or block is released when its task is cancelled |
| `fastc explain resources` | ADR 0066 S8 | Per-function allocations, counts, copies |

### What is missing

- **Streaming input.** ADR 0110 decided bounded-memory file reading (its
  A3) and left the form to an amendment of ADR 0074; nothing is built.
  `std.fs` reads whole files (`read`, `read_text`);
  `std.io` has only `read_stdin(max)` and `read_stdin_text(max)`.
  Measured: counting the lines of a 256 MiB file with `read_text` and
  `split` peaks at 516 MiB resident (GCC, default `fastc build`, 0.6 s; Python's
  `getrusage` on the child). So the 8 MB example in the first document
  cannot be written today, whatever the optimizer does.
- **Mapping and pools.** ADR 0066 S4 (`std.memory.map`) and S6
  (`Pool[T]`) are accepted, not built.
- **Memory budgets.** ADR 0107's budgets count tasks, frame bytes, I/O,
  connections, queue entries and depth, not heap bytes.
- **Parity across backends.** NB0's NIR is checked for identical output,
  not identical resource use. Measured in NB0 slice 8: without fusion,
  NIR's remap variant took 2.8–3.2 s where the C backend took 1.9 s.

## Decision

### 1. One model

Every resource is a value with an **owner**, a **lifetime** the checker
knows, and a **budget** it draws from. The components already in place
form four layers, and each new piece below joins one of them instead of
standing alone:

1. **Facts** (checker, backend-independent): ownership, last use,
   uniqueness, borrows, escapes, region and block discipline.
2. **Transformations** (compiler, fact-driven): fusion (RI1), reuse in
   place (O4), moves at last use (O3), snapshot elimination (O2),
   region allocation (O5), and later allocation planning (section 6).
3. **Runtime** (counted): the single allocator `fc_rt_al`, stream
   buffers (section 2), mappings and pools (section 4), budgets
   (section 5).
4. **Evidence**: RI0 counters, `fastc explain resources`, S8 contracts
   when built, and the benchmarks of section 8.

A transformation may use only facts from layer 1, never a guess; every
transformation has a switch that turns it off, and the counters must show
what it saved. These are the rules ADR 0059 and ADR 0067 already follow.

### 2. Streams: the `rows` contract, generalized

A **stream** is a sealed, opaque std type with a builtin `next` that
returns `T?` and may fail. It follows ADR 0083's `rows` exactly:

- **Only a `for` loop takes it** (`for line in fs.lines(path, 4096)? {
  … }`). A stream can't be stored, passed, returned or put in a
  collection. That makes its lifetime the loop's, so no new ownership
  rule is needed, and it is the reason this needs no syntax.
- **Cleanup on every way out**: the loop lowers to a scope holding the
  stream, and its drop closes the file or resets the cursor at the end,
  `break`, `return`, a failed step under `?`, and cancellation at a
  resume point (ADR 0107 C1). A panic ends the program, which closes it.
- **Errors per step**: `next`'s failure is the loop's `?`, at the step it
  happens, after the elements before it were processed. Nothing is read
  ahead past the element being processed, so effects in the body happen
  in input order and a failure is never reported early.
- **Bounded**: each stream's buffer is fixed when it is made, by an
  argument (`fs.chunks(path, 65536)`, `fs.lines(path, max_line)`). A
  line longer than `max_line` fails with a typed error naming the limit.
  It never grows the buffer.
- **Back-pressure is the pull**: the consumer asks for the next element,
  so the producer can't run ahead of it; within one task there is no
  queue to bound. Streams between tasks (a producer task feeding a
  consumer) need channels, which ADR 0107 leaves to a later ADR; they are
  out of scope here.
- **Ownership of elements**: an element is a slice of the stream's
  buffer (ADR 0049), so reading it copies nothing. At the next step the
  stream checks its buffer's count: if the body kept the element (the
  count is above one), the stream allocates a fresh buffer and leaves the
  old one to the element; otherwise it reuses the buffer. So a body that
  keeps nothing allocates nothing per element, a body that keeps
  elements stays correct, and the counters show which happened. This is
  O4's uniqueness test made at run time on one buffer.

The first streams, in std. For files this is the form ADR 0110's A3
leaves to an amendment of ADR 0074; that amendment, with its security
review, is where it is accepted:

| Function | Element | Fails with |
|---|---|---|
| `fs.lines(path: str, max_line: int)` | `str`, without the newline | `FsError`, a new `LineTooLong(limit:)` case, invalid UTF-8 |
| `fs.chunks(path: str, size: int)` | `[byte]`, at most `size` | `FsError` |
| `io.stdin_lines(max_line: int)` | `str` | `InputError` |
| `io.stdin_chunks(size: int)` | `[byte]` | `InputError` |

The same contract covers the other sources the second document lists,
each in its own module and ADR: database cursors (already: `db.rows`),
network bodies (std.http request and response bodies), compressed data
(a stream wrapping a stream once wrapping is allowed, section 3),
generated sequences (ranges already stream in `for`), and image or
tensor tiles (after ADR 0064's numerical work). None of these is
accepted by this ADR; each must show the same five properties above in
its tests.

### 3. Fusion over streams

Because a stream is only a `for` iterable, the first slices need no
fusion: the loop is already one pass. A later slice lets a stream start
an RI1 pipeline (`fs.lines(p, 4096)?.filter(l => l != "").count()`)
only where RI1 already fuses the same pipeline over an array, and
refuses it elsewhere instead of building an array silently. The order
rules are RI1's: elements in input order, each lambda called on one
element before the next element is read, a failure stopping the
pipeline at the element where it happened. Wrapping one stream in
another (decompression, decoding) waits until the checker can track a
stream inside a stream's state; until then only std may do it, inside a
single builtin.

### 4. Mapping and pools, as ADR 0066 wrote them

S4 (`std.memory.map(path) -> [byte] fails IoError`, read-only, unmapped
on the last release, bounds-checked) and S6 (`Pool[T]`, generational
`Slot[T]` handles, `get` gives none after removal) are built as ADR 0066
section 4 and section 6 describe, with no change to their semantics. A
mapping is counted apart from heap bytes (section 5): its pages belong
to the kernel's page cache, and it is the right tool for random access
to a large file, where a stream is the right tool for one pass.

### 5. Accounting and budgets

Budgets extend ADR 0107 section 6 instead of adding a second mechanism:

- **New kinds.** Heap bytes (`memory`: live bytes through `fc_rt_al`,
  counted at allocation and free), mapped bytes (`mapped`), and later
  output bytes, storage bytes and database rows. CPU time stays
  deadlines (ADR 0107 section 5).
- **Hierarchy.** A child draws from its parent, never beyond it: a
  program's budget, a worker's, a request's, a scope's. The sum of what
  children hold never exceeds the parent's limit, which is ADR 0107's
  "drawing, not multiplying" rule applied to bytes.
- **What happens at the limit.** An allocation that would pass a memory
  budget doesn't make every allocating function fallible. It cancels the
  task that owns the budget, as a passed deadline does: drops run, and
  the scope that set the budget fails with `BudgetExceeded(kind: memory,
  limit:)`. For a server request that is a 503 (ADR 0107 section 7); for
  `main`, the program ends with the error. The first slices only count
  and report; enforcement comes after the cost is measured (section 8).
- **Where limits come from.** Options first, as ADR 0107 does:
  std.http's per-request and per-worker options, std.task settings for
  other programs. A scoped form in the language waits for section 9.
- **Not counted**: the C stack, memory inside C libraries (SQLite,
  libpq, OpenSSL), and the runtime's own fixed tables. Reports say so.

### 6. Allocation planning, deterministic only

Following the second document's rule to "prefer deterministic compiler
analysis and proven algorithms over heuristic or AI-dependent
optimization", each step below is an analysis over checker facts, with a
switch and counters:

- **Inferred regions**: a loop body whose values provably don't escape
  (O5's check, run without a written `region`) gets one, so `requests`
  would make 1 allocation instead of 36,000 unwritten. The written form
  stays, as the checked claim.
- **Buffer reuse across iterations**: a value made each iteration whose
  last use is in the same iteration reuses the previous iteration's
  storage (O4 across the back edge).
- **Fixed-size locals on the stack**: an array whose length is a
  constant and which doesn't escape.
- **Fusion across statements** (ADR 0067 RI1's open item): `ys =
  xs.filter(…)` then `ys.sum()`, from O3's last use.

None of these changes what a program means; each is refused, not
approximated, when a fact is missing.

### 7. Backend parity

The facts in layer 1 are computed once, by the checker, so every backend
sees the same ones. A backend is not at parity until, on the resource
suite (`bench/resources/` and section 8's workloads), it matches the C
backend under the same profile on:

- output and exit status;
- allocations, frees and bytes allocated, exactly where the algorithm is
  the same, and never more;
- peak live bytes, never more;
- retains and releases, never more;
- the same refusals for regions, blocks, borrows and streams (they come
  from the checker, so a difference is a bug);
- fusion and reuse engaging on the same fixtures (an engagement fixture
  that fuses under C and not under the new backend fails);
- time within the stage's ADR 0096 section 2 bound, and code size
  reported.

This applies to ADR 0096's native stages and to ADR 0112's self-hosted
C generation (R2). NIR's 2.8–3.2 s against 1.9 s on unfused remap is the
standing example of a parity failure that matching output alone doesn't
catch. A backend that allocates through `fc_rt_al` gets the counters
without further work.

### 8. Evidence: tests and benchmarks

- **Counts written before the run** (ADR 0067's rule), in tests beside
  `crates/cli/tests/resources.rs`: a line stream whose body keeps
  nothing allocates the same number of times for 10 lines as for
  100,000; one whose body keeps every line allocates once per kept
  buffer; a line longer than its limit fails with `LineTooLong`; a
  `break`, `return`, failed step and cancellation each close the file
  (debug builds' leak tracker and a file-descriptor count).
- **Peak resident memory** is added to the counter report (from
  `getrusage`), beside peak live bytes, since mappings and C libraries
  don't go through `fc_rt_al`.
- **Large inputs**: 1 GiB and 10 GiB files generated by a script with a
  fixed seed, never committed; line count, sum of one numeric column,
  and grouped sum. Each run records allocations, bytes, peak live bytes,
  peak resident memory, cycles and instructions (`perf stat` where
  available), elapsed time and throughput, under GCC and Clang, and
  once under a memory limit (`prlimit --as` or a cgroup) set below the
  file's size, which must pass for streams and fail for `read_text`.
- **Budget overhead**: the bench suite with accounting on and off; the
  difference is recorded per workload, and enforcement ships on by
  default only if it is within noise on the request workloads.
- **Baseline to beat**, recorded above: 516 MiB peak for a 256 MiB
  file's line count.

### 9. No syntax yet

No `memory limit` block, no `stream` keyword and no stream type a
program can name. Streams are std functions taken by `for`, budgets are
options, and inferred regions are invisible. A syntax proposal may
follow once slices RA1 to RA4 have shipped and their tests and
measurements say what the syntax would have to guarantee.

## Slices

Each slice is experimental when it ships and has its own entry in this
ADR when implemented. Changes to `runtime/`, `std/*.c`, std.fs, std.io,
std.http and the checker's ownership and region facts are section 8
paths of `docs/security-guidelines.md`, reviewed before merging to
`main`.

| Slice | Deliverable | Exit evidence |
|---|---|---|
| RA0 | Measurement | Peak resident memory in the RI0 report; the large-input generator; baselines for `read_text` at 1 GiB and 10 GiB (or the limit it reaches) |
| RA1 | `fs.lines`, `fs.chunks` (ADR 0110 A3, by amending ADR 0074), `io.stdin_lines`, `io.stdin_chunks` | Section 8's count, limit and cleanup tests; a 10 GiB line count under a 64 MiB memory limit; docs, recipe, `fastc docs` and agent guide updated |
| RA2 | ADR 0066 S4 mapping | ADR 0066's tests; random access to a 10 GiB file under the same limit |
| RA3 | Memory accounting per task, request and worker (report only) | Counts agree with RI0's; overhead measured on the bench suite |
| RA4 | Memory budget enforcement | Over-budget requests get 503 and the worker keeps serving; children never exceed the parent; overhead within noise or off by default |
| RA5 | Streams starting RI1 pipelines | RI1's engagement and rejection fixtures over streams; order and failure tests |
| RA6 | ADR 0066 S6 pools | ADR 0066's tests; a cache workload with allocations per operation at zero |
| RA7 | Inferred regions and reuse across iterations | `requests` without `region` at 1 allocation; refusals where a value escapes |
| RA8 | Parity gate | Section 7's checks run for NIR in `cargo test -p fastc_nir`, and required by ADR 0096's and ADR 0112's stages |

## Consequences

- The 8 MB example becomes writable at RA1 with a loop, and cheap
  without a new rule, because a stream's lifetime is a loop's.
- Every later source of data (network, database, compressed, tiles)
  has one contract to meet and one set of tests to pass.
- Budgets have one mechanism. Memory joins the kinds ADR 0107 already
  counts instead of starting a parallel system.
- A new backend has a measurable bar beyond matching output.
- Streams that can't be passed around are a real limit: a function that
  returns "the lines of a file" is not expressible until a later ADR
  gives streams a move-only type.

## Rejected alternatives

- **`memory limit 64.mb { … }` now.** It names a guarantee before its
  semantics exist: what is counted, what happens at the limit inside a
  function that cannot fail, how it nests with requests. Section 5
  answers these first, as options.
- **Streams as ordinary values from the start.** That needs move-only
  types and a rule for a stream captured in a lambda or stored in a
  record. `rows` showed that loop-only streams cover the common case
  with no new rule.
- **Growing buffers.** A line reader that grows its buffer to fit any
  line is unbounded by input; a typed failure at a stated limit is not.
- **Heuristic or learned allocation decisions.** They can't be checked
  by tests that write the counts beforehand, and they differ between
  runs.

## Not decided here

- Streams between tasks, channels and their bounds (the later ADR that
  ADR 0107 leaves channels to).
- Writable mappings (ADR 0066 section 4 defers them).
- Compression codecs and which of them std carries.
- Tensor and image tiling (ADR 0064).
