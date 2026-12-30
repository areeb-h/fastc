# ADR 0117: std.par: data parallelism with results identical at any thread count

- **Status:** Accepted 2026-12-19 for slices P0–P2, with the owner's
  decisions below (*Owner decisions*); P3–P5 stay proposed. Slices P0
  and P1 are implemented (experimental, `std_par`): `par.map`,
  `par.map_indexed`, `par.tabulate`, `par.sum`, `par.reduce` and
  `par.map_reduce` over plain values. P2 and later are not implemented,
  and their examples below (section 2.1's buckets, section 2.2's
  butterflies, section 2.3's rows) are still proposed syntax that no
  compiler accepts. Proposed 2026-12-19. Amended 2026-12-21: every call
  takes `threads:`, and `chunk:` reaches the shape-preserving calls
  (*Amendment: `chunk:` and `threads:`*).
- **Date:** 2026-12-19
- **Builds on:**
  - ADR 0064 section 7 (`std.par`, NC7), which this ADR refines if it is
    accepted (see *Amendments*), and ADR 0064 section 5's reduction order
    and section 10's comparison rules;
  - ADR 0107 (structured concurrency): its model (section 1), place
    isolation and unique-before-fork (section 4.1), failure selection
    (section 5.1), its C1 frames (`crates/emit_c/src/frame.rs`), its C2
    scheduler headers (`runtime/include/fastc/task_*.h`) and its slice C6;
  - ADR 0048 (`serve_workers`, one process per core, nothing shared);
  - ADR 0066 and ADR 0067 (the ownership facts: O2 borrows, O2b `borrow`
    parameters, O3 moves at the last use, O4 reuse in place, O5 regions,
    O6 blocks), ADR 0073 (`mut` parameters);
  - ADR 0008 and ADR 0054 (function values, failing function types),
    ADR 0062 (`= builtin` declarations), ADR 0110 (in-place `sort`,
    motivated by the same k-mer counter), ADR 0115 (std.math);
  - the [concurrency contract](../concurrency-contract.md), `design.md`
    section 9, roadmap phase 5 and the
    [parallel execution plan](../parallel-selfhost-execution.md) (its C6
    item: "Numerical NC7 must reuse this mechanism").
- **Numbering:** 0116 is the highest number on `main` at 947ddd3; 0109 is
  unused.

## Owner decisions (2026-12-19)

The owner answered the open questions on 2026-12-19. Answers 1, 2, 4 and
5 are the owner's; 3, 6, 7, 8 and 9 were decided by default, as the
owner asked (the ADR's own recommendation where it states one, otherwise
the most conservative option), and are pending the owner's review.

1. **API (owner).** Section 2's API as proposed: `par.pairs` and
   `par.quads` as named butterfly forms, `Buckets[T]` a record,
   `par.tabulate` instead of `par.for`.
2. **Start before ADR 0064 slice 5 (owner).** `par.sum`'s order is
   defined here (section 3.3) and implemented in P1's runtime
   (`runtime/src/par.c`); `tensor.sum` reuses it when std.tensor lands.
   ADR 0064 section 7 is amended accordingly (*Amendments*).
3. **One pool (by default, pending the owner).** The ADR's
   recommendation: `std.par`'s pool is the first piece of ADR 0107 C6's
   mechanism, and C6 (and C5's blocking bridge, if it needs threads)
   reuses it rather than building a second one.
4. **A `par` call in a request task (owner).** Not a suspension point
   for now: it runs to completion on the calling worker (section 6.3).
   Revisit with C6.
5. **Container quotas (owner).** The default thread count is
   min(the CPUs of the affinity mask, ceil(quota / period) of the
   tightest cgroup v2 `cpu.max` among the process's cgroup and its
   ancestors), 1 in a `serve_workers` child; `FASTC_THREADS` overrides
   both (section 8). The cgroup is `/proc/self/cgroup`'s `0::` line,
   wherever it is (hybrid v1/v2 hosts list v1's first); the quotient is
   computed without overflow for any quota.
6. **A block form with `mut` chunks (by default, pending the owner).**
   The conservative answer: no block form now; `pairs` and `quads` as
   accepted in 1. A block form or `par.groups` needs its own ADR.
7. **Ordered output (by default, pending the owner).** The ADR's
   recommendation: refused through P5; workers can't print.
8. **Default chunk count (by default, pending the owner).** The ADR's
   proposal as written: a fixed maximum of 4,096 leaves, `c = max(1,
   ceil(n / 4096))`, so `par.reduce` and `par.sum` don't share leaves
   (`par.sum`'s blocks are 4,096 elements).
9. **`FASTC_THREADS` in `serve_workers` children (by default, pending
   the owner).** The ADR's proposal: per child, so W workers may run
   W × T threads; it is said once on stderr (below).

What P0 and P1 implement differs from the text above in these points,
each the conservative choice, recorded here rather than by editing the
sections:

- **Nested calls are refused** (section 6.4 allows them): a nested call
  allocates its result or its partial sums, and workers allocate nothing
  until P4. The refusal says so; P4 lifts it.
- **The fork check** is `fork()` itself in a program that imports
  `std.par` (`runtime/include/fastc/par.h` defines it as `fc_par_fork`),
  which covers `serve_workers` (`std/http.c`) and any other fork:
  once the pool has started it fails with errno `EBUSY`, so
  `serve_workers` fails with `NetError.Other(code: 16)`, and the cause is
  printed on stderr ("std.par started 3 threads before serve_workers;
  call serve_workers first or set FASTC_THREADS=1"). `NetError` gets no
  new variant, so the C of programs that don't import `std.par` is
  unchanged. Because the parent doesn't pass the worker count to `fork`,
  the W × T notice is printed once, at the first fork, when
  `FASTC_THREADS` is set above 1: it names how many workers fit the
  CPUs rather than W × T.
- **The cutoff** is the same for every P0 and P1 call: fewer than
  8,192 elements (2 × 4,096; for `par.sum`, two blocks) run on the
  calling thread. For reductions this replaces "fewer than two leaves":
  below 4,096 elements the default leaves hold one element each.
  `FASTC_PAR_CUTOFF` accepts `0` (off) and `1` (the default); any other
  value exits with 2, as an invalid `FASTC_THREADS` does.
- **Panics in workers** use `fc_panic`'s existing hook, made per thread
  in programs that import `std.par` (`runtime/include/fastc/par_hooks.h`),
  rather than a change to `fc_panic` itself: the runtime's sources, and
  so every other program's binary, stay byte-identical.
- **Debug borrows.** A worker's loops over captured arrays read them
  without a snapshot and register no debug borrow (the list is per
  thread and a panic leaves the piece in the middle of a loop); the
  checker's rules (no array changes in a worker, the caller blocked) are
  what make that safe.
- **ADR 0121's panic notifier** (`fc_panic_notify`, std.http's 500 for
  the request being handled) is per thread in programs that import
  `std.par`, through the same header, and inside a piece it reads as
  unset: a panic in a piece may lose to a lower index's typed error, and
  a pool thread must not touch the request's connection. The panic the
  call reports is raised again on the calling thread, which notifies as
  before. A stack overflow, which ends the process at once, is the
  exception: inside a piece, on any thread, it answers the request
  through the notifier the outermost call saved (`fc_par_overflow_notify`,
  at most once), so the client gets its 500 as without `std.par`.
- **Stack overflow on a pool thread** is reported as on the main thread:
  pending stdout, "panic: stack overflow" on stderr, exit status 101.
  Pool threads start with every signal blocked; each then gives itself a
  64 KiB alternate signal stack and its own stack top
  (`fc_stack_guard_thread`, in the runtime's `stack.c` under `FC_PAR`,
  where the stack top becomes per thread) and unblocks only `SIGSEGV`
  and `SIGBUS`, which the main thread's guard handles. A pool thread
  never calls `fc_stack_guard_init` (one static alternate stack, for the
  main thread). If its alternate stack can't be set, the two signals stay
  blocked and a fault takes its default action. Pool threads have
  glibc's one-page guard, so on Linux every program and the runtime are
  compiled with `-fstack-clash-protection` where the C compiler accepts
  it: a frame larger than a page is probed page by page and faults on
  the guard rather than past it. GCC on Ubuntu enables the flag by
  default; Clang does not. The driver asks the compiler once, with
  `-Werror`, and caches the answer like tool discovery (`native_flags.rs`):
  Clang only warns on targets it can't protect (riscv64), and compilers
  older than GCC 8 or Clang 11 reject it, so there the flag is left out. An overflow ends the
  program when it happens: unlike a panic or an error, it isn't ordered
  by index, so at several threads a lower index's failure that hasn't
  happened yet is never reported. Programs without `std.par` compile
  `stack.c` as before (`scripts/par-identity.sh`). Checked by
  `stack_overflow_in_a_piece_is_reported` in `crates/cli/tests/par.rs`
  at 1, 2, 4 and 8 threads, and through a server at 1 and 4.
- **Panic messages** carried from a piece to the caller are cut to 2,047
  bytes (`FC_PAR_MESSAGE`), as the runtime's hooked `fc_panic` formats
  them; the same at every thread count, where `xs.map` writes a longer
  message whole.
- **`fastc explain resources`** doesn't yet list each `par` call
  (section 7.4); P0 and P1 allocate only the caller's result and
  partials, which it reports as for any call.

## Amendment: `chunk:` and `threads:` (2026-12-21)

Two downstream programs reported, after 0.2.12, that the cutoff counts
elements rather than work (2,000 expensive elements never left the
calling thread, while 100,000 trivial ones always paid for the hand-off),
and that the thread count could be set only from outside the program
(one numeric library measured a memory-bound pass at 72 ms on 3 threads
and 110 ms on the default 6). Section 2's rule that `chunk:` is
"reductions only", and the fixed cutoff above, change as follows. These
arguments say how a call is split; section 1's principle, the same
result at every thread count, is unchanged, so neither is read from the
environment and neither can change a shape-preserving call's result.

- **`threads: t`** on all six functions (`int`, named or after `chunk:`
  by position; an `int?` passes as it is, `none` meaning not given): the call uses at most `t` threads, the calling thread
  included. It is checked when the call runs: below 1 panics where the
  call is (`par.map needs a thread count of 1 or more, not 0`); above
  the pool's size (`FASTC_THREADS` or the default) it is the pool's
  size. `threads: 1` runs the call on the calling thread. Pool threads
  beyond `t - 1` skip the call and wait for the next one
  (`runtime/src/par.c`, `fc_par_thread`), and the call's pieces are
  about four per thread it uses.
- **`chunk: c`** on `map`, `map_indexed` and `tabulate` (`int`, named or
  after the work function by position): no piece holds fewer than `c`
  elements but the last, and the cutoff becomes two pieces, so a call of
  fewer than `2c` elements runs on the calling thread and `chunk: 1`
  lets two elements use two threads. Below 1 panics where the call is.
  Without `chunk:` the cutoff stays 8,192 elements.
- **A reduction's `chunk:`** keeps its meaning, the leaf size (section
  3.2), and now also sets the cutoff to two leaves rather than 8,192
  elements. Its result doesn't change: the tree is the same whichever
  thread runs a leaf.
- **`par.sum`** takes `threads:` only: its blocks of 4,096 are part of
  its float order (section 3.3).
- **Not done here.** Per-element weights (a cost function) were
  considered and left out: `chunk:` gives the same control for the
  reported cases, without a second work function to check. A
  project-wide default thread count (a `fastc.toml` setting compiled
  into the program) waits for a measured case that `threads:` and
  `FASTC_THREADS` don't cover; it would change the driver's C
  invocation, which section 8 of the security guidelines reviews.

Tests: `tests/golden/par_chunk_threads.fc` (the same results with each
argument, at every thread count the golden suite runs, debug and
release, the cutoff on and off; a chunk above the input's count; a
`threads:` argument that changes the array, read before it; `int?`
arguments), `par_threads_zero.fc` (the panic), `err_par_shapes.fc` (named
twice, `chunk:` on `par.sum`, too many arguments) and
`runtime/tests/par_pool.c` (a call never uses more than `threads:`
threads, no piece but the last is smaller than `chunk:`, the cutoff
with `chunk:`).

## Context

### What the user needs

The programs that asked for this are scientific:

- **Sequence analysis.** A k-mer counter (the FastBio program of
  ADR 0110) packs each k-mer's 2-bit codes into a `u32`, groups the codes
  into buckets by their top bits in two passes (count, then place), sorts
  each bucket in place and counts runs. The recipe `bucket_counts` is
  that algorithm on one core. Every stage is data parallel: computing
  codes, counting and placing per bucket, sorting buckets, counting runs.
- **Quantum simulation.** A state vector of 2^n complex amplitudes is
  updated gate by gate. A one-qubit gate on qubit q combines amplitude
  pairs (i, i + 2^q) for every i whose bit q is 0; a two-qubit gate
  combines groups of four. Norms and probabilities are float reductions.
  The state is the program's largest value, so updating it in place
  matters as much as using cores.
- **Rows.** Both domains process matrices row by row (score matrices,
  density matrices, per-sequence tables).

They want parallel maps, buckets and rows, with results they can trust:
the same output on a laptop and on a 64-core node.

### What Fastc has today (947ddd3)

- **Reference counts are plain integers.** `FcObj` is `{ i64 rc; }`
  (`runtime/include/fastc/rt.h`); `fc_rc_retain` and `fc_rc_release`
  increment and decrement without atomics, and copy-on-write decides from
  `rc == 1` whether an array may change in place (`fc_arr_unique`).
- **One global allocator.** Every string, array and map comes from
  `fc_rt_al`, a global `FcAlloc` (`rt.h`); regions (O5) install their own
  by swapping it. Release builds use `fc_heap` (malloc, huge pages for
  large blocks). The debug leak tracker and the RI0 counters are
  single-threaded (`runtime/include/fastc/alloc.h`).
- **A panic ends the process.** `fc_panic` prints
  `panic at FILE:LINE: message` and exits with 101
  (`runtime/include/fastc/core.h`).
- **One thread per process.** ADR 0107 section 1 item 6: tasks run on one
  thread until its slice C6. The C2 scheduler headers (`task_loop.h`,
  `task_ready.h`, `task_timers.h`, `task_budget.h` and the others) are a
  single-thread readiness loop. `serve_workers` gets cores by forking one
  process per core (ADR 0048).
- **Resumable frames.** Functions that can reach std.time's `sleep` are
  compiled to stackless frames (ADR 0107 C1); every other function is a
  direct C call.
- **Effects.** `crates/check/src/effects.rs` computes syntactic
  may-effects per function (allocation, failure, output, unknown calls,
  divergence), transitively; `fastc_check::suspension` classifies
  functions as Direct or Resumable.
- **Ownership facts.** O2 reads without snapshots, O2b proves a
  parameter is only read, O3 moves an owned value at its last use, O4
  writes `xs = xs.map(f)` into `xs`'s storage when it is unshared, and
  ADR 0110's `xs.sort(a..b)` sorts part of an array in place.
- **No parallel API.** No program can start a thread. `std.par` is named
  only in ADR 0064 section 7, the roadmap and NC7.

### What ADR 0064 section 7 already decided

ADR 0064 section 7 (direction accepted 2026-12-13) fixes the frame this
ADR works in: parallelism only where `std.par` is called; results that
don't depend on the thread count, with chunks combined in chunk order;
no reference count crossing a thread; the lowest-index failure raised
after the join; a pool started at the first call and linked only into
programs that import `std.par`; `FASTC_THREADS`, an error for an
unparseable value, a default of 1 in `serve_workers` children, and no
fork after the pool starts; a size threshold below which work stays on
the calling thread; TSan and thread-count determinism as exit checks.

It leaves open what the scientific programs need: buckets, in-place
updates of a large array, reductions with a combine function of the
program's own, typed failures, and what happens to counted values. It
also orders `std.par` after slice 5 (kernels and reduction order), which
is not implemented. This ADR decides those, keeps everything section 7
decided, and proposes to start without slice 5 (section 3.3).

## Decision

### 1. Principles

1. **Functions, not syntax.** `std.par` is a std module of functions the
   compiler writes (`= builtin`, ADR 0062). No keyword, no `par for`, no
   annotation. ADR 0107's `parallel` scopes stay the construct for
   overlapping waits; `std.par` is for CPU work over data (section 9.3).
2. **Same result as one thread, always.** Every function's result,
   output and failure are a function of its arguments alone: the same at
   `FASTC_THREADS=1` and at any other count, on every run. There is no
   faster nondeterministic mode.
3. **Same result as the sequential program, where one exists.**
   `par.map(xs, f)` equals `xs.map(f)`, including which failure is
   reported. Reductions equal a documented sequential evaluation order
   (section 3), which for an associative combine with a true identity is
   the sequential fold's result.
4. **Workers compute; they don't act.** A worker reads its inputs and
   the values its function captured, computes, and writes its own part
   of a fresh result. It doesn't print, log, read the clock, do I/O,
   suspend, or change anything another worker can see. The checker
   refuses what would break this, naming the operation (section 4).
5. **No atomic reference counts.** Workers never change the count of a
   value that another thread can reach (section 7). Atomics exist only
   inside the pool's own scheduling code.
6. **Pay only when imported.** A program that doesn't import `std.par`
   generates the same C, links the same runtime and has the same binary
   size as today.

### 2. API surface (proposed; P0 and P1 implemented)

Every function takes its work function as a lambda or a function name
whose body the checker can see (section 4.1), and is generic over plain
element types from P0 and over counted ones from P4 (section 10).

| Function | Result | Sequential meaning | Slice |
| --- | --- | --- | --- |
| `par.map(xs, f)` | `[R]` | `xs.map(f)` | P0 |
| `par.map_indexed(xs, f)` with `f: fn(int, T) -> R` | `[R]` | `xs.enumerate().map(…)` | P0 |
| `par.tabulate(n, f)` with `f: fn(int) -> R` | `[R]` | `[f(0), f(1), …, f(n - 1)]` | P0 |
| `par.sum(xs)` over `[float]`, `[f32]` (once it exists) or integers | `T` | section 3.3's order | P1 |
| `par.reduce(xs, identity, combine, chunk: c)` | `T` | section 3.2's tree | P1 |
| `par.map_reduce(xs, identity, f, combine, chunk: c)` | `A` | section 3.2's tree over `f(x)` | P1 |
| `par.pairs(xs, stride, f)` with `f: fn(int, T, T) -> (T, T)` | `[T]` | section 2.2 | P2 |
| `par.quads(xs, s1, s2, f)` with `f: fn(int, T, T, T, T) -> (T, T, T, T)` | `[T]` | section 2.2 | P2 |
| `par.buckets(xs, n, key)` with `key: fn(T) -> int` | `Buckets[T]` | a stable partition | P3 |
| `par.sort_segments(xs, starts)` | `[T]` | `xs.sort(starts[b]..starts[b + 1])` for each b | P3 |
| `par.segments(xs, starts, f)` with `f: fn(int, borrow [T]) -> R` | `[R]` | `f(b, xs[starts[b]..starts[b + 1]])` for each b | P3 |
| `par.rows(data, width, f)` with `f: fn(int, borrow [T]) -> [T]` | `[T]` | each row of a row-major array replaced by `f(r, row)` | P4 |

- **Typed failures.** If `f` (or `key`, or `combine`) has type
  `fn(…) -> R fails E`, the call has type `… fails E` and needs `?` or
  `catch`, as a direct call to a failing function does (ADR 0054).
- **In place by value semantics.** None of these functions takes a `mut`
  parameter. `xs = par.map(xs, f)`, `state = par.pairs(state, s, f)` and
  `items = par.sort_segments(items, starts)` write into the argument's
  storage when O3 and O4's facts show the argument is at its last use and
  unshared, exactly as `xs = xs.map(f)` does today; otherwise the result
  is a new array, the copy-on-write the program's meaning already
  implies. `fastc explain resources` says which happened and why
  (section 7.4).
- **`Buckets[T]`** is a `sealed` record `(items: [T], starts: [int])`:
  `items` holds every element of `xs`, those of bucket 0 first, then
  bucket 1, and so on, each bucket in `xs`'s order (stable);
  `starts` has `n + 1` entries, `starts[0] == 0`,
  `starts[n] == xs.count()`, bucket b being
  `items[starts[b]..starts[b + 1]]`. A key outside `0..n` panics with
  the element's index and the key, at the lowest such index.
- **`chunk:`** (reductions only; amended 2026-12-21, see *Amendment:
  `chunk:` and `threads:`*) is the number of elements per leaf of
  the reduction tree. Its default depends only on `xs.count()`
  (section 3.2). It is part of the result's definition for floats, so it
  is a named argument, not a tuning knob read from the environment.
- **Why no `par.for`.** `for` is a keyword, and Fastc ranges are not
  values (they appear only in `for`, slices and `sort(a..b)`). A
  parallel loop with no result could only be useful by mutation, which
  workers can't do (principle 4). `par.tabulate(n, f)` is the parallel
  loop over `0..n`; an offset is added in `f`.
- **Nothing else.** No `par.filter` (a two-pass `map_indexed` and
  `buckets` covers it; it may be added later with its own exit), no
  `par.sort` of a whole array (P3's `sort_segments` after `buckets` is
  the parallel sort for the k-mer counter; a general one is an open
  question), no scan.

#### 2.1 Examples: k-mer counting (proposed syntax)

```fastc
# Proposed syntax (ADR 0117): not implemented, not checked by any compiler.
import std.par

const K = 15
const BUCKET_BITS = 12

# The 2-bit code of one base; a base other than A, C, G, T makes the
# k-mer invalid (the caller filters them out, see code_at).
fn base(b: byte) -> int = match b {
    'A' => 0
    'C' => 1
    'G' => 2
    'T' => 3
    _ => -1
}

# The packed code of the k-mer starting at i, or -1 if it holds another
# base. Reads `seq` only, allocates nothing: a valid P0 worker body.
fn code_at(seq: [byte], i: int) -> int {
    mut code = 0
    for j in i..i + K {
        v = base(seq[j])
        if v < 0 {
            return -1
        }
        code = (code << 2) | v
    }
    code
}

# How many distinct k-mers there are, and the most times one appears.
fn count(seq: [byte]) -> (int, int) {
    starts_at = par.tabulate(seq.count() - K + 1, i => code_at(seq, i))
    codes: [u32] = par.map(starts_at.filter(c => c >= 0), c => c.to(u32))
    shift = 2 * K - BUCKET_BITS
    b = par.buckets(codes, 1 << BUCKET_BITS, c => c.to(int) >> shift)
    items = par.sort_segments(b.items, b.starts)
    runs = par.segments(items, b.starts, (_, seg) => distinct_and_most(seg))
    par.reduce(runs, (0, 0), (x, y) => (x.0 + y.0, x.1.max(y.1)))
}

# Sequential: count runs in one sorted bucket.
fn distinct_and_most(seg: borrow [u32]) -> (int, int) {
    mut distinct = 0
    mut most = 0
    mut run = 0
    for i in 0..seg.count() {
        if i > 0 and seg[i] == seg[i - 1] {
            run += 1
        } else {
            distinct += 1
            run = 1
        }
        most = most.max(run)
    }
    (distinct, most)
}
```

`par.reduce`'s combine here is associative and `(0, 0)` is its
identity, so the result equals the sequential count whatever the chunk
size. The sequential `filter` in `count` stays on one thread; it could
become `par.buckets` with two buckets, at the cost of clarity.

#### 2.2 Examples: a state vector (proposed syntax)

`par.pairs(xs, s, f)`, for `s` a power of two with `0 < s < xs.count()`
and `xs.count()` a multiple of `2 * s`, calls `f(i, xs[i], xs[i + s])`
for every i whose bit `s` is clear, and puts the two results at i and
i + s. `par.quads(xs, s1, s2, f)`, for powers of two `s1 < s2`, does the
same for the groups (i, i + s1, i + s2, i + s1 + s2) with both bits
clear. Any other stride or length panics before any work starts, naming
the values. Each element belongs to exactly one group, so workers write
disjoint places, and each group reads only its own elements.

```fastc
# Proposed syntax (ADR 0117): not implemented, not checked by any compiler.
import std.par
import std.math

const QUBITS = 20

type C(re: float, im: float)

fn mul(a: C, b: C) -> C = C(a.re * b.re - a.im * b.im, a.re * b.im + a.im * b.re)
fn add(a: C, b: C) -> C = C(a.re + b.re, a.im + b.im)

# The gate [[u00, u01], [u10, u11]] on qubit q.
fn apply1(state: [C], q: int, u00: C, u01: C, u10: C, u11: C) -> [C] =
    par.pairs(state, 1 << q, (_, a, b) => (add(mul(u00, a), mul(u01, b)), add(mul(u10, a), mul(u11, b))))

# A controlled phase on qubits c and t: only the |11> amplitude changes.
fn cphase(state: [C], c: int, t: int, phase: C) -> [C] =
    par.map_indexed(state, (i, a) => if (i >> c) & 1 == 1 and (i >> t) & 1 == 1 then mul(phase, a) else a)

fn norm2(state: [C]) -> float =
    par.map_reduce(state, 0.0, a => a.re * a.re + a.im * a.im, (x, y) => x + y)

fn main() {
    mut state = par.tabulate(1 << QUBITS, i => if i == 0 then C(1.0, 0.0) else C(0.0, 0.0))
    h = 1.0 / math.sqrt(2.0)
    for q in 0..QUBITS {
        state = apply1(state, q, C(h, 0.0), C(h, 0.0), C(h, 0.0), C(-h, 0.0))
    }
    print(norm2(state))
}
```

`state = apply1(state, …)` hands `state` over at its last use (O3), so
`par.pairs` finds it unshared and writes in place: one array of 2^20
amplitudes for the whole run, no allocation per gate. If the program
kept another reference to the old state, the gate would write a new
array instead, and `explain resources` would say so. `norm2` prints the
same bits at every thread count; whether those bits equal a left-to-right
sum is not promised (section 3.2).

#### 2.3 Example: rows (proposed syntax)

A row-wise normalization needs no allocation in workers if written in
two passes, which P0 and P1 can run:

```fastc
# Proposed syntax (ADR 0117): not implemented, not checked by any compiler.
fn normalize_rows(data: [float], width: int) -> [float] {
    sums = par.tabulate(data.count() / width, r => row_sum(data, r, width))
    par.map_indexed(data, (i, x) => x / sums[i / width])
}
```

P4's `par.rows(data, width, (r, row) => …)` gives the worker the whole
row as a borrowed view and takes a new row of exactly `width` elements
(any other count panics, naming the row), for row operations that need
a temporary per row.

### 3. Chunking and determinism

#### 3.1 Two kinds of operation

- **Shape-preserving operations** (`map`, `map_indexed`, `tabulate`,
  `pairs`, `quads`, `buckets`, `sort_segments`, `segments`, `rows`):
  every output place is computed from its inputs alone, so how the work
  is split can't change any value. The runtime may split them however
  it likes, including by thread count and with work stealing. This
  refines ADR 0064 section 7's "split into chunks by the data's size
  alone", which is needed only for reductions. `buckets` is stable by
  construction: per-chunk counts are combined by prefix sums in chunk
  order, so each element's final position is the same for any split.
- **Reductions** (`sum`, `reduce`, `map_reduce`): the grouping of the
  combine is part of the result for floats and for combines that are not
  associative. Their tree is a function of the input's count and
  `chunk:` alone, never of the thread count, the machine or timing.

#### 3.2 The reduction tree

For `n` elements and chunk size `c`:

1. **Default chunk size:** `c = max(1, ceil(n / 4096))`, so there are at
   most 4,096 leaves, from the count alone. `chunk:` overrides it; a
   value below 1 panics.
2. **Leaves:** leaf j covers elements `j*c` up to `min((j+1)*c, n) - 1`.
   Its value is the left fold from `identity`:
   `acc = identity; for x in leaf { acc = combine(acc, f(x)) }` (`f` is
   the identity function for `reduce`).
3. **Tree:** the leaf values are combined pairwise, level by level:
   level 0 is the leaves; level k+1's value i is
   `combine(v[2i], v[2i + 1])`, and an odd last value moves up unchanged.
   The root is the result. An empty input gives `identity`.
4. **Sequential order:** for failures (section 5) the tree is evaluated
   in this order: leaves in index order, each element in index order,
   then each level's combines in index order, levels upward.

Consequences:

- The result is the same at any thread count, on any run, by
  construction. That holds even for a combine that isn't associative
  and an identity that isn't one: the program gets the tree's value,
  documented, not the sequential fold's.
- For an associative combine with a true identity (integer `+` without
  overflow, `max`, tuple-wise versions of these, the k-mer example's
  combine) the result equals the sequential `reduce`.
- Float `+` isn't associative, so a float `par.reduce` is the tree's
  value, reproducible but generally different in its last bits from
  `xs.reduce(0.0, …)`. The pairwise tree's error bound is better than a
  running sum's. The documentation says so beside each function.
- Changing `n` or `chunk:` may change float results; that is the
  program's input changing, not nondeterminism.

#### 3.3 `par.sum`

`par.sum` over floats uses ADR 0064 section 5's documented order: eight
interleaved accumulators (element i to accumulator i mod 8) within fixed
blocks of 4,096 elements, the eight combined pairwise as
`((a0+a1)+(a2+a3))+((a4+a5)+(a6+a7))`, and the block sums combined in
section 3.2's tree. Scalar, SSE2, AVX2 and AVX-512 code compute the same
bits, so it equals `tensor.sum` when std.tensor exists.

ADR 0064 orders `std.par` after slice 5 because a fixed order must exist
first. This ADR proposes to define the order here and implement it once
in P1's runtime code, for `tensor.sum` to reuse later, so that `std.par`
doesn't wait for std.tensor and its kernels. Whichever lands first fixes
the bits; the other must match them (open question 2). `[float].sum()`
keeps its left-to-right order.

Over integers, `par.sum` follows ADR 0064's rule for `tensor.sum`:
partials are exact (128-bit), and it panics only when the exact total
doesn't fit the element type, whatever the order. This differs from
`[int].sum()`, which panics at the first prefix that overflows, and the
documentation says so.

### 4. What a worker may do

#### 4.1 Which functions may be workers

The function argument must be a lambda or the name of a function whose
body the checker sees, as RI1's fusion requires. A function value held
in a variable, a field or a parameter is refused: "`par.map` needs a
lambda or a function name here: the checker must see what `f` does on
other threads." The emitter generates one chunk function per call site
with the body inlined, so there is no indirect call per element (as
rayon's monomorphized closures).

#### 4.2 Captures

A worker's captured bindings are **read-only borrows for the duration of
the call**. The caller is blocked in the call (it runs chunks itself),
so a captured binding, `mut` or not, can't change while any worker reads
it, and the closure's environment, built once on the calling thread,
keeps every captured value alive until the join. Workers read captured
values without retaining them.

Refused, each naming the binding and the line:

| Program | Message |
| --- | --- |
| `par.map(xs, x => { total += x; x })` | "a `par` worker can't change `total`: workers run at once; return the values and combine them with `par.reduce`" |
| `par.map(xs, x => { seen.push(x); x })` | the same, for `seen` |
| `par.tabulate(n, i => bump(counter, i))` with `bump(c: mut int, …)` | "`counter` is passed as `mut` inside a `par` worker" |
| a captured `std.memory` `Block` | already refused for every lambda (O6) |
| a captured value of a type that is thread-affine: a `Db`, a connection, a socket, a transaction handle, a handle from `extern` | "a database connection belongs to its thread; read what you need from it before `par.map`" |

A lambda that captures the array it is given (`xs = par.map(xs, x => x +
xs[0])`) is accepted: `xs` isn't at its last use at the call, so the
result is written to a new array (section 7.4). Values are never shared
between a reader and a writer.

#### 4.3 Effects

The checker computes a transitive **worker-safe** fact for every
function, beside `effects.rs`'s may-effects and the suspension
classification, and refuses a worker that can reach any of these,
naming the operation and the call chain:

| Operation | In a worker | Why |
| --- | --- | --- |
| `print`, `eprint`, std.log calls | refused (P0–P5) | output order would depend on timing; see *Alternatives* for ordered output |
| std.fs, std.net, std.http, std.sqlite, std.postgres, std.process | refused | I/O and process state |
| std.time's clocks, std.crypto's random bytes, std.uuid's generators | refused | results would differ by run |
| a call that may suspend (`sleep`, a resumable function, `parallel`, `timeout`) | refused | a worker has no scheduler; see section 9.2 |
| an `extern` call | refused unless std marks the function worker-safe | foreign code may keep state |
| std.math's functions | allowed | std marks them worker-safe: C's libm functions are reentrant, and `errno` is per thread |
| `panic`, `assert`, checked arithmetic, bounds checks | allowed | failures (section 5) |
| a nested `par` call | allowed | runs on the calling worker, sequentially (section 6.4) |
| allocation (strings, arrays, records holding them) | refused in P0–P3, allowed from P4 | section 7 |
| reading a counted value (an element of `[str]`, a captured `[[float]]`) | refused in P0–P3, allowed from P4 as a borrow | section 7 |

The marking is std-only, like `builtin` (ADR 0062): a user's `extern`
function can't claim to be worker-safe. Examples of the messages:
"`log.info` can't run in a `par` worker (`par.map` at line 12, through
`score` at line 30): workers run at once and their lines would
interleave; return what you want to log and log it after the call."

#### 4.4 Determinism the checker can't see

Nothing above can make a result depend on timing: workers read values
that don't change, write disjoint places of a fresh or unique result,
and reach no clock, random source or I/O. The tree of section 3.2 fixes
every grouping. Two sources remain, and the design closes both:

- **Floating-point environment.** Every thread runs with the default
  rounding mode and no flush-to-zero, which the runtime sets when a pool
  thread starts (Fastc has no API to change them).
- **Panic message text** is formatted by the failing worker with the
  same code the sequential program uses.

### 5. Failures

A worker's element can fail in two ways: a panic (an overflow, an index
out of bounds, an ordered NaN comparison, `panic`, a key outside the
buckets) or a typed failure from a failing `f`. Both are failures for
this rule, ordered by their position in the sequential order (for shape
preserving operations the element's index; for reductions section 3.2's
order).

1. **The first failure by index wins.** After the join, the call raises
   the failure with the lowest position, on the calling thread: a panic
   with exactly the message, file and line the sequential program would
   print (and exit code 101), or the typed error as the call's error.
   Because workers have no effects, this is the failure the sequential
   program would have had, and it is the same at every thread count. This
   is stronger than ADR 0107 section 5.1, which can't promise a
   schedule-independent error because its children have effects.
2. **Everything below a failure runs; everything above it is
   cancelled.** The pool keeps the lowest failing position seen so far.
   A chunk that starts above it isn't started; a running chunk above it
   stops at its next check (at chunk start and every 1,024 elements);
   chunks below it run to completion, since one of them may fail at a
   lower position. So the reported failure is never a later one that
   happened first.
3. **How a worker stops.** In a pool thread, `fc_panic` doesn't exit:
   it formats its message into the thread's failure record and
   `longjmp`s to the chunk loop. This is safe because, through P3,
   workers allocate nothing and hold no counts; from P4, what a worker
   allocated in the failed chunk is released by the chunk's cleanup list
   (section 7.2). On the calling thread the panic hook (ADR 0063's panic
   events) runs once, for the reported panic only.
4. **Typed errors cross the join by move.** A typed error is a value the
   failing worker made; it is unique, and it is handed to the calling
   thread at the join (section 7.3). The errors of cancelled or
   higher-index chunks are released by their workers before the join.
5. **Out of memory** in a worker is a panic like any other.

### 6. Threading model

#### 6.1 A pool of OS threads, separate from the C2 scheduler

- **A fixed pool of pthreads.** It starts at the first `par` call that
  needs more than one thread, never before, and lives until the process
  exits. Its size is section 8's thread count minus one: **the calling
  thread is worker 0** and runs chunks too. At `FASTC_THREADS=1` no
  thread is ever started and `-lpthread` work is never done.
- **A thread that can't be started** (a memory or thread limit:
  `pthread_create` fails) doesn't end the program. The pool keeps the
  threads it has and stderr says once "std.par couldn't start thread
  14 of 1024 (Resource temporarily unavailable), so it runs on 13";
  with none started, every call runs on the calling thread. Chunks come
  from a shared counter and results don't depend on the thread count,
  so the answer is the same, only slower. The pool is started once:
  a later call doesn't try again, but a `serve_workers` child (forked
  only while no pool thread exists) starts its own. Checked by `par.rs`'s
  `a_thread_that_cant_start_leaves_the_answer_unchanged`, which makes
  `pthread_create` fail after 0, 1 and 3 threads with a preloaded
  library, over the `par_*` goldens and a served request. In 0.2.12 the
  program panicked.
- **Fork-join per call.** The caller publishes the call (a chunk
  function, its environment, the chunk count), wakes the pool, takes
  chunks from a shared atomic counter like every other worker, and waits
  for the last chunk. Idle pool threads block on a futex (a condition
  variable on other systems); they never spin for longer than a short,
  bounded period after a call ends.
  Implemented 2026-12-30 (`fc_par_spin`, `runtime/src/par.c`): the pool
  sleeps on a condition variable on every system. A pool thread whose
  last wait for a call was under 100 µs looks for the next one for up to
  50 µs before it sleeps, and the caller waits as long for the last
  chunk; with more threads than CPUs neither spins. Until then every call
  woke sleeping threads. On a 4-vCPU Xeon at 2.1 GHz (GCC 13.3), a call of
  16 pieces took 22 µs before and 7 µs after when they did nothing, and
  43 µs and 11 µs when each did 1,000 multiply-adds. 1,000 calls 1 ms
  apart used the same CPU time, about 0.1 s.
- **Why not the C2 scheduler.** The scheduler (ADR 0107 C2) multiplexes
  tasks that wait on one thread; workers never wait, they compute. A
  worker needs no frame, no timer and no poller. Using the scheduler
  would make every worker body Resumable for no benefit and put CPU
  work in the readiness loop. The pool is a few hundred lines of C in
  `runtime/include/fastc/par.h` and `runtime/src/par.c`, compiled only
  into programs that import `std.par`.
- **The same pool is C6's.** The parallel execution plan says NC7 must
  reuse ADR 0107 C6's mechanism and not build a second scheduler. This
  ADR proposes the converse order, which leaves one mechanism: `std.par`'s
  pool is the first piece of C6 (its "explicit bounded pure array
  kernels"), and when C6 runs tasks on several threads it uses this pool
  rather than a second one (open question 3).

#### 6.2 With `serve_workers`

- In a `serve_workers` child the default thread count is 1 (ADR 0064
  section 7): each child already has a core. An explicit `FASTC_THREADS`
  applies to each child, so W workers start W × T threads; the
  documentation says so, and the server logs it once at start when
  W × T exceeds the CPUs the process may run on.
- `serve_workers` refuses to fork once a pool has started, failing with
  `NetError` naming the cause, because a forked child keeps only the
  forking thread ("std.par started 3 threads before serve_workers; call
  serve_workers first or set FASTC_THREADS=1"). A program that calls
  `par` before `serve_workers` with `FASTC_THREADS=1` has no pool and
  forks as today.

#### 6.3 With resumable frames and request tasks

- A `par` call is a direct call. Inside a resumable function or a
  request task it runs to completion on the task's thread without
  suspending; it isn't a suspension point. Its arguments live in the
  frame like any other call's.
- A worker body is always compiled Direct, and the checker refuses one
  that can suspend (section 4.3). `FASTC_FORCE_RESUMABLE` (the research
  control that lowers every function as resumable) doesn't apply to
  worker bodies; the resumable test suite runs the `par` goldens with
  that exemption recorded.
- Like any CPU-bound direct call, a `par` call can't be cancelled in the
  middle by a request deadline or a client leaving (ADR 0107
  section 5.3): the cancellation takes effect at the task's next
  suspension point after the call. ADR 0107 section 4.2's warning for
  `timeout` bodies that can't be interrupted applies to a body whose
  work is a `par` call. Making a `par` call a suspension point that
  hands the work to the pool and lets the worker serve others is not
  decided here (open question 4).
- Under the deterministic scheduler (`FASTC_SCHEDULE=seed:N`, ADR 0107
  section 10), a `par` call is one step: its result doesn't depend on
  the seed.

#### 6.4 Nesting

A `par` call inside a worker runs sequentially on that worker, through
the same chunk code, so its result is the same as at the top level. No
nested fork, no deadlock, no oversubscription. Spreading nested calls
over the pool (work stealing across levels) is a later optimization
that can't change results.

### 7. Memory and reference counts

#### 7.1 Through P3: workers allocate nothing and count nothing

- The calling thread allocates every result before the fork, from its
  own allocator (a region's, inside a `region`): the `[R]` of a map,
  `Buckets[T]`'s two arrays, the per-chunk partials of a reduction, the
  per-chunk counts of `buckets`. Workers write disjoint places of them.
- Workers read input elements and captured values of plain types
  (integers, `float`, `bool`, `byte`, and records and tuples of them):
  no count is read or written. This is ADR 0064 section 7's "safe
  shared representation".
- So through P3 neither the allocator nor any count is touched by more
  than one thread, and the runtime's thread safety needs no audit beyond
  the pool itself.

#### 7.2 From P4: allocation in workers

- **Thread-local allocator.** `fc_rt_al` is `_Thread_local` in every
  program (ahead of P4; the planned `FC_PAR`-only switch
  wasn't needed). Each pool thread's allocator is the process heap, set
  when the thread starts (`fc_par_thread`): `fc_heap` is malloc, which is
  thread-safe. Inside a `region`, a `par` call's workers still allocate
  from the heap, not from the region, whose allocator is
  single-threaded.
- **Temporaries** a worker makes are counted and freed on that worker
  as usual: nothing else can reach them.
- **A chunk's cleanup list** records what the chunk allocated and still
  owns, so a failure (section 5) releases it before the chunk ends.
- **Per-chunk regions** for temporaries are an optimization to be
  measured in P4 with RI0's counters, adopted only if they pay, as O5
  was.
- **Debug and metrics builds.** The leak tracker takes a lock when
  `FC_PAR` is defined; the RI0 counters are kept per thread and summed
  at the join.

#### 7.3 Counted values across the join: proven unshared or deferred

No atomic counts. Instead, three rules, each enforced by the checker
from O2b, O3 and O4's facts, and in debug builds checked at run time:

1. **Borrowed reads.** A worker may read counted inputs and captures
   (an element of `[str]`, a row of a captured `[[float]]`) only as
   borrows: it never retains or releases them. The caller's references
   keep them alive until the join. A worker that would retain one (to
   store it in its result, for example) is compiled to log the retain
   instead (below).
2. **Unique results move.** A value a worker allocates is unique (count
   1) and only that worker reaches it. Writing it into a result place
   transfers it; the join (a release on the worker's side and an acquire
   on the caller's) makes every write visible before the caller reads
   the result. Ownership moves across threads without any count changing
   after it was set.
3. **Deferred count changes.** A count change to a value the worker
   didn't make (a captured string placed into the result, the old rows
   of an array of rows being replaced) is appended to the chunk's log and
   applied by the calling thread after the join. The value stays alive
   until then because the caller holds it. Count changes commute, so the
   order of the logs doesn't matter. This is ADR 0107 section 4.1's C6
   note ("defers the releases of replaced elements to the join, where
   they run on the owning thread"), extended to retains.

For in-place operations on counted elements (`par.map` over `[[float]]`
whose rows are replaced), a worker may reuse an element's storage only
when its count is 1 and it is not a view. Reading the count is not a race:
under rule 3 no thread writes the count of a value another thread can
reach during the call. Otherwise the worker builds a new element and logs
the old one's release. The result is the same either way.

**Shared marking** (design section 9, roadmap phase 5: a value's graph
flagged shared at a boundary and counted atomically) stays ADR 0107 C6's
decision. `std.par` doesn't need it, because its workers never share a
count; it is needed only when values cross between long-lived tasks.

#### 7.4 What sharing costs

- **A shared input** costs nothing: `par.map(xs, f)` reads `xs` whatever
  its count.
- **A shared array given to an in-place form** (`xs = par.map(xs, f)`,
  `par.pairs`, `par.sort_segments`) gets a new result: one allocation of
  the result and no copy of the old contents beyond what the operation
  writes anyway (every element is written). For `sort_segments` the
  input is copied once before sorting. This is the sequential program's
  copy-on-write, not an extra cost of parallelism.
- **Views.** A slice (ADR 0049) as input is read in place; a view given
  to an in-place form is never written in place (O4's rule).
- `fastc explain resources` lists each `par` call with: in place or new
  result, and the reason ("`state` is shared: also held by `saved` at
  line 40"); the bytes allocated before the fork; and from P4 the
  deferred count changes per call.

### 8. Sizing

- **`FASTC_THREADS`**: the number of threads a `par` call may use,
  including the calling thread. A whole number from 1 to 1,024. Anything
  else (empty, 0, negative, text, above 1,024) is an error when the
  program starts, if it imports `std.par`: it prints
  "FASTC_THREADS must be a whole number from 1 to 1024, not 'four'" and
  exits with 2, before `main` runs. Never a silent default
  (`helix-lessons.md` section 4). Values above the CPU count are allowed:
  the determinism tests use 8 threads on 4 CPUs.
- **Default:** the number of CPUs the process may run on
  (`sched_getaffinity` on Linux, `sysconf(_SC_NPROCESSORS_ONLN)` on
  macOS), and 1 in a `serve_workers` child. Whether a cgroup CPU quota
  (`cpu.max`) lowers it is open question 5.
- **Small inputs run serially.** Below a cutoff the call runs every
  chunk on the calling thread, through the same chunk code, so the
  result is identical; no pool thread wakes. The cutoff is per
  operation, measured in its slice (initially: fewer than 2 × 4,096
  elements for `map`, `map_indexed` and `tabulate`; fewer than two
  leaves for reductions; fewer than 2 buckets' worth for `buckets`),
  and not part of any result. `FASTC_PAR_CUTOFF=0`, a test control
  documented in the optimization inventory, turns it off so tests on
  small inputs still exercise the pool.
- **No per-call thread count.** A call can't ask for a number of
  threads: results don't depend on it, and `FASTC_THREADS` is the one
  place the machine is described.

### 9. Composition with the rest of the language

#### 9.1 Regions, `borrow`, blocks, layouts

- A `par` call inside `region r { … }`: results allocated by the caller
  come from the region (section 7.1), and O5's escape rules apply to
  them as to any value. Worker allocations (P4) come from the heap.
- A function with a `borrow` parameter may pass it to `par`: workers
  only read it.
- `std.memory` blocks are refused as captures already (O6) and as
  inputs to `par` (a `Block` isn't an array); `memory.to_array(b)`
  first.
- `layout(c)` and `layout(packed)` records are plain types and may be
  elements.

#### 9.2 ADR 0107's scopes

- `parallel { … }` and `parallel for … limit n` overlap waits on one
  thread (until C6) and allow effects, with failure selection that may
  depend on the schedule. `std.par` runs computation on many threads,
  allows no effects, and its failure is schedule-independent. They
  answer different questions and don't replace each other.
- A `parallel` branch may call `par` (a direct call). A `par` worker
  can't contain `parallel`, `timeout` or `deadline` (suspension).

#### 9.3 Explicitness and the compiler's own choices

The compiler never turns a sequential loop into a `par` call, as
`design.md` section 9 and ADR 0059 require. ADR 0059 section 1's
"parallelism only when it lowers total CPU time" governs the compiler's
choices; for an explicit `par` call, benchmarks report CPU time beside
wall time, so a wall-time win bought with cores is visible.

### 10. Tooling and agent surfaces (when each slice lands)

Per the language change contract, each slice updates, in its own batch:
`fastc docs std.par` and the std module, `capabilities-v1.json` and
`stability.md` (`std_par`, experimental, from P0), `fastc --help`'s
environment variables (`FASTC_THREADS`), the optimization inventory
(`FASTC_PAR_CUTOFF`), the agent quickstart and a guide topic, recipes
(a parallel k-mer count, a state vector, rows; each with a refused
example), `explain resources`, `check --json-v1` diagnostics with a fix
in their help, the self-hosted checker's port where the rule lives in a
ported component, and the feature matrix. None of these change with
this ADR.

## Slices

Each slice is accepted on its exit checks: correctness checks pass or
fail (ADR 0064 section 10); performance targets follow section 10's
statistical rules (interleaved runs, at least 15 samples after warm-up,
medians, spread, 95% bootstrap intervals, **inconclusive** on a loaded
machine). Every number below is a target, not a measurement.

| Slice | What | Exit (deterministic) | Exit benchmarks (targets) |
| --- | --- | --- | --- |
| P0 | The pool, `FASTC_THREADS`, the cutoff; `par.map`, `map_indexed`, `tabulate` over plain types, reading plain captures; panics and plain typed failures by lowest index; `serve_workers` default and fork refusal; the worker-safe checker rules of section 4 | Goldens identical at threads 1, 2, 3, 7, 8 and the machine's count, equal to the sequential `map`; TSan clean; a failure in the last chunk and failures in two chunks report the lowest index; every refusal of section 4 has an error golden; programs without `std.par` byte-identical C and binary | K4: compute-bound map within 1.15× of OpenMP's and rayon's wall time at 4 threads, speedup ≥ 3.0× over `FASTC_THREADS=1`; at 1 thread within 5% of `xs.map`; memory-bound map reported, no target |
| P1 | `par.sum`, `reduce`, `map_reduce`, `chunk:`; section 3's tree and order | Float results bit-identical at every thread count and equal to an independent Python oracle that evaluates the same tree; integer `par.sum` exact; tree-order failures | K3: `par.sum` and `map_reduce` over 10^8 floats within 1.15× of matched-order OpenMP and rayon at 4 threads; rayon's own `.sum()` reported beside it, labelled unmatched |
| P2 | In-place forms: `par.pairs`, `par.quads`, `map`/`map_indexed` into a unique argument | Results equal sequential reference programs; RI0 shows 0 allocations per gate after the first when the state is unique, and one when it is shared; stride and length panics | K2: one- and two-qubit gate sweeps over 2^24 amplitudes within 1.2× of OpenMP and rayon (`par_chunks_mut`) at 4 threads; K5 two-pass row normalization of 4096 × 4096 within 1.2× |
| P3 | `par.buckets`, `sort_segments`, `segments` | Buckets stable and identical at every thread count; distinct and maximum counts equal the sequential `bucket_counts` recipe and a Python oracle on seeded data | K1: k-mer count of 10^8 bases (k = 15, 4,096 buckets) within 1.25× of the same algorithm in OpenMP C and in rayon, peak RSS within 1.1× of the C program's |
| P4 | Counted values: borrowed reads, allocation in workers, unique results moved at the join, deferred count changes, typed errors that need dropping, `par.rows`; the thread-local allocator, the locked tracker | ASan, UBSan, LeakSanitizer and TSan clean; debug builds verify every borrowed read and every deferred change; a sabotage that retains in a worker without the log must make TSan report | K6: parsing 10^7 `[str]` lines with `?` within 1.3× of rayon's `collect::<Result<…>>` at 4 threads (rayon reports any error; the difference is listed) |
| P5 | Toward Preview | The release gate runs the TSan and determinism stages; every target above met on a controlled machine, recorded with revision, date and machine; guide topic, recipes and `embedded_examples` | All of K1–K6 at 1, 2, 4 and the machine's thread count, with %CPU and peak RSS |

P0 depends on nothing unimplemented. P1 needs open question 2's answer.
P2 needs O3 and O4's facts for the call's arguments, which exist for
`map`. P4 is the only slice that changes the allocator or touches counts
from another thread.

### Benchmark kernels and comparators

The kernels live in `bench/par/` with a fastc, a Rust (rayon) and a C
(OpenMP) program each, written to ADR 0064 section 10's matched rules:
same algorithm, same operation order (the reduction tree of section 3.2
for float reductions: the comparators reduce fixed chunks and combine
them pairwise, rather than use rayon's or OpenMP's own grouping), same
data from the same seeded generator, same thread budget
(`FASTC_THREADS`, `RAYON_NUM_THREADS`, `OMP_NUM_THREADS`), same output
bytes. Matched safety: Rust in release with `-C overflow-checks=on` and
bounds checks, C with `__builtin_*_overflow` and explicit bounds tests;
an unchecked C build at `-O3 -ffp-contract=off -fno-fast-math` reported
as the floor. Every report gives wall time, total CPU time, %CPU and
peak RSS, at 1, 2, 4 and the machine's thread count.

| Kernel | Work | Domain |
| --- | --- | --- |
| K1 | k-mer codes, buckets, sort, run counts over 10^8 seeded bases | sequences |
| K2 | Hadamard on every qubit, then CNOT and controlled phase on neighbours, 2^24 amplitudes | quantum |
| K3 | float sum and sum of squares over 10^8 elements | reductions |
| K4 | `map` compute-bound (a 32-step polynomial per element) and memory-bound (`x * x + 1.0`) over 10^8 floats | maps |
| K5 | row sums then normalization of a 4096 × 4096 row-major matrix | rows |
| K6 | parsing 10^7 decimal lines to `int` with typed errors | failures |

Memory-bound kernels are expected to scale poorly, as Helix found; the
report says so rather than hiding them.

### Tests

- **TSan in CI.** A gate stage builds every `par` golden and the
  runtime's pool tests with `-fsanitize=thread` under GCC and Clang, runs
  them at 1, 2, 3 and 8 threads, and fails on any report. A runtime test
  with a deliberate race must be reported, run once per gate to prove the
  stage can fail.
- **Determinism across thread counts.** `crates/cli/tests/par.rs` runs
  every `par` golden at `FASTC_THREADS` = 1, 2, 3, 7, 8 and the machine's
  count, with `FASTC_PAR_CUTOFF=0`, and requires byte-identical output,
  equal to the sequential program's (for reductions, to the documented
  tree). 7 is kept from ADR 0064 because, like 3, it splits work
  unevenly. A research control that makes a reduction combine in
  completion order must make this test fail; it is run once to prove the
  test can fail.
- **Oracles.** Maps against the same program with `xs.map`; reductions
  against a Python program evaluating section 3.2's tree in Python floats
  (IEEE binary64, the same operations in the same order) and against
  integer sums computed exactly; buckets and k-mer counts against the
  sequential recipe; quantum gates against a sequential Fastc reference
  and against probabilities computed exactly for small circuits.
- **Failures.** A panic in the first, a middle and the last chunk; a
  typed error and a panic in different chunks (the lower index wins,
  whichever kind); failures in two chunks completing in either order
  (forced by a test control that delays chosen chunks); a combine that
  overflows inside the tree.
- **Sanitizers.** ASan and UBSan on the goldens in debug builds;
  LeakSanitizer and the tracker for P4's allocation, including failed
  chunks.
- **Stress.** Many short calls in a loop (pool wake-up and join); a call
  at 1,024 threads; `FASTC_THREADS` values refused at start.
- **No change elsewhere.** Hello World's size and the generated C of
  every existing golden are unchanged; a `serve_workers` program
  without `std.par` forks as before.

## Alternatives considered

- **`par for` syntax, or `parallel for` on threads.** A loop body
  invites mutation of outer variables, which would need the place rules
  of ADR 0107 section 4.1 across threads, and a syntax change touches the
  parser, formatter, editor grammar and self-hosted ports. Functions
  give the same work with no syntax, and ADR 0064 already chose them.
- **Implicit parallelism** (the compiler parallelizing pure loops).
  Rejected by `design.md` section 9 and principle 13; Helix's automatic
  parallel kernels used 4× the CPU for 1.2× C.
- **Atomic reference counts everywhere.** Correct and simple, but every
  retain and release in every program pays (the roadmap's 3% bound is for
  one branch per decrement, not a locked increment), and `std.par`
  doesn't need it.
- **Shared marking now** (design section 9). Needed for long-lived tasks
  exchanging values; for fork-join over arrays, deferred count changes
  and unique moves are enough and cost nothing per element. Left to C6.
- **Running workers as C2 tasks.** Section 6.1: workers never wait, and
  the scheduler is one thread by design until C6.
- **A nondeterministic fast mode** (combine in completion order, as
  OpenMP's `reduction` and rayon's `sum` may). Rejected by ADR 0064 and
  principle 2; the fixed tree costs one partial per chunk.
- **Chunks by thread count** for reductions. Faster to schedule,
  different floats per machine. Rejected; allowed only for operations
  whose results can't depend on it (section 3.1).
- **`mut` chunk parameters** (`par.chunks(xs, n, (start, block: mut
  [T]) => …)`). Gives kernels full control of a block, but needs function
  values with `mut` parameters (refused today), a view type whose length
  can't change, and the metadata rules of ADR 0107 section 4.1 on other
  threads. The value-semantic forms plus O4's reuse cover the motivating
  kernels; a block form is open question 6.
- **Ordered output from workers.** Each chunk would buffer its `print`
  lines, and the join would write the buffers in chunk order, truncated
  at the failing element, which reproduces the sequential program's
  output exactly. Useful for debugging, but it costs memory proportional
  to the output and complicates the failure path. Refused through P5;
  open question 7.
- **OpenMP in the generated C.** It would tie the output to a compiler
  feature (Clang and GCC differ in runtime and reduction order), add
  `libgomp` or `libomp` as a dependency, and give no control of failure
  order or determinism.
- **Linking a Rust or C++ runtime (rayon, TBB).** ADR 0064 section 9
  rejected rayon: the runtime is C and pays only for what is imported.

## Risks

- **Memory-bound kernels won't scale.** The state vector and the k-mer
  buckets are bandwidth-bound at large sizes; speedups may be well under
  the thread count, and the reports will show it.
- **The checker's worker-safe fact is a new transitive analysis.** If it
  is too coarse, programs are refused that are safe (a helper that logs
  only in a branch never taken); if it is wrong, a race is possible.
  TSan and the determinism stage are the backstop, not the proof.
- **`longjmp` out of a failing worker** must never skip a release. Through
  P3 there is nothing to release; P4's cleanup list must be right, and
  LeakSanitizer and the tracker check it on every failure golden.
- **`_Thread_local` allocator** may cost on the hot path of programs that
  import `std.par` (a TLS access per allocation). P4 measures it with
  RI0 against the same program without `FC_PAR`.
- **Two pools later.** If C6 or C5 builds its own threads, there would
  be two pools competing for cores. Section 6.1 proposes one; the owner
  decides (open question 3).
- **Forking.** Any std function that forks (only `serve_workers` today)
  must check for a started pool; a new one that forgets would leave a
  child without its threads. P0 adds the check to the one fork site and a
  test.
- **Bits that differ from the sequential fold** surprise users of float
  `par.reduce`. The documentation states the tree; `par.sum`'s order is
  documented and testable against an oracle.
- **ADR 0064's order.** Starting `std.par` before slice 5 (open
  question 2) moves the reduction-order work earlier; if slice 5 later
  wants a different order, one of them changes bits.

## Open questions for the owner

Answered 2026-12-19: see *Owner decisions* at the top. The questions as
they were asked:

1. **Accept the API of section 2**, in particular `par.pairs` and
   `par.quads` as named butterfly forms for state vectors, `Buckets[T]`
   as a record, and `par.tabulate` in place of `par.for`?
2. **Start before ADR 0064 slice 5?** This ADR defines `par.sum`'s order
   (section 3.3) and proposes implementing it in P1, ahead of std.tensor;
   `tensor.sum` would reuse it. The alternative is to wait for slice 5 as
   ADR 0064 orders, which delays every slice here.
3. **One pool for C5, C6 and `std.par`?** The parallel execution plan
   says NC7 must reuse C6's mechanism; this ADR proposes that `std.par`'s
   pool *is* the start of that mechanism and that C6 (and possibly C5's
   blocking bridge) reuse it.
4. **A `par` call in a request task as a suspension point**, handing the
   work to the pool so the worker keeps serving? It would make a large
   `par` call in a handler not stall its worker, but it means pool
   threads in every `serve_workers` child.
5. **Container CPU quotas.** Should the default thread count also respect
   a cgroup v2 `cpu.max` quota, as Go 1.25 and Java do, or only the
   affinity mask?
6. **A block form with `mut` chunks** for kernels the value-semantic
   forms can't express (three-qubit gates, stencils)? Or a general
   `par.groups(xs, strides, f)` instead of `pairs` and `quads`?
7. **Ordered output** (alternatives): worth a later slice, or refused
   for good?
8. **Default chunk count** of 4,096 leaves for reductions: a fixed
   number, or tied to ADR 0064's block of 4,096 elements so that
   `par.reduce(xs, 0.0, add)` and `par.sum(xs)` share leaves?
9. **`FASTC_THREADS` in `serve_workers` children**: per child, as
   proposed, or divided by the worker count automatically?

## Amendments to existing documents

Made 2026-12-19: ADR 0064 section 7 carries an *Amendment (ADR 0117)*;
ADR 0107 notes question 3's answer, decided by default; the roadmap,
NC7 and the concurrency contract say that P0 and P1 are implemented.
`design.md` is unchanged until the slices it would describe land.

- **ADR 0064 section 7.** "Work is split into chunks by the data's size
  alone" applies to reductions; shape-preserving operations may split by
  any rule (section 3.1). Workers may read counted values and allocate
  from P4, under section 7.3's rules, which replace "Counted elements and
  allocation in workers wait for C11 proper". The dependency on slice 5
  becomes open question 2's answer. The determinism thread counts become
  1, 2, 3, 7, 8 and the machine's count.
- **ADR 0107.** Slice C6 reuses `std.par`'s pool (open question 3);
  section 4.1's C6 note on deferred releases is the rule of section 7.3
  here.
- **Roadmap C11 and NC7.** `std.par` delivers NC7's bounded workers,
  deterministic mode, race and cancellation tests for fork-join over
  arrays; C11 still requires shared marking for values crossing between
  tasks.
- **`design.md` section 9.** `par` is a module of functions, not
  `par for`; shared marking stays the design for tasks and channels.

## Consequences

- If accepted, scientific programs get parallel maps, reductions,
  buckets, butterflies and rows that print the same bits at any thread
  count, with the sequential program's failure.
- Programs that don't import `std.par` are unchanged, in their C and
  their binaries.
- No atomic reference count is introduced; the runtime's single-threaded
  assumptions hold everywhere except the pool and, from P4, the
  allocator in programs that import `std.par`.
- Float reductions are reproducible but not equal to sequential folds;
  the documentation states the order.
- `serve_workers` children keep one thread unless told otherwise, and a
  started pool forbids forking.
- P0 and P1 are implemented (experimental): `capabilities-v1.json`
  and `stability.md` list the std module `par` as experimental,
  `fastc --help` names `FASTC_THREADS` and `FASTC_PAR_CUTOFF`, and the
  agent guide has a `par` topic.
