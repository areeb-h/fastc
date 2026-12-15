# ADR 0107: Structured concurrency: tasks that suspend, scopes that join

- **Status:** Proposed 2026-12-15. Nothing is implemented beyond the
  research continuation emitter it builds on. The surface syntax in section 3
  is provisional until the owner's review.
- **Date:** 2026-12-15
- **Builds on:**
  - the [concurrency contract](../concurrency-contract.md): one calling
    convention, inferred suspension, `sync fn`, structured scopes, gates 1–7;
  - ADRs 0035–0039: the research continuation emitter and scheduler
    (`crates/emit_c/src/continuation*`, `research/continuations/`);
  - ADR 0048 (std.http workers, one process per core, nothing shared);
  - ADR 0087 (requirements that database calls put on this design; this ADR
    is its slice CC0);
  - ADR 0067 (ownership facts), its O5 (`region`) and O6 (`std.memory`
    blocks), ADR 0073 (`mut` parameters);
  - ADR 0083 section 8 (transactions and the owner token), ADR 0084
    (PostgreSQL, pools, `CancelRequest`);
  - ADR 0106 (std.time: `Instant`, `Duration`, `sleep`).

## Context

A Fastc program does one thing at a time. A std.http worker runs one
readiness loop, and a handler is an ordinary function: while it waits on
PostgreSQL, a sleep or a slow upstream, its worker serves nobody. With one
worker per core, the requests that can wait at once are the number of
cores. ADR 0087 records the owner's requirement that database calls stop
blocking the worker, and that programs need no `async` or `await`. Programs
also have no way to do two waits at once (fetch a user and their orders),
to put a deadline on a piece of work, or to stop work nobody wants any more.

The research that this ADR turns into a design is far along but narrow:

- **Effects.** Execution-effect inference classifies every checked
  function as Direct or Resumable from a transitive fixed point over the
  call graph, recursion included, and `sync fn` contracts are checked
  against it (the contract's "first compiler implementation boundary").
- **Frames.** The continuation emitter lowers a suspending function to a
  stackless frame using the ordinary emitter's layouts, retain and release.
  It records which owning slots are initialized, transfers last reads, keeps
  owned results and typed failures across frame destruction, and cleans up
  exactly once on completion, failure and cancellation at every wait
  (ADR 0035, OWNERSHIP.md). Acyclic branches with checked joins work
  (ADR 0039). Loops, early returns, `?` inside resumable code and calls
  nested in expressions don't.
- **Scheduler.** `research/continuations/scheduler.c` (77 lines) runs
  tasks through Ready, Running, Waiting, Done, Failed and Cancelled on a
  monotonic timer. It has no I/O and runs one root task.
- **Validation at M10.45:** 152 development tests, 114 native executions
  (19 fixtures, two compilers, three configurations), four scheduler
  lifecycle checks, 16 module tests per compiler; ASan and UBSan on. No
  release gate, no benchmark.

Other languages show the costs of the main alternatives:

- **`async`/`await`** (Rust, C#, JavaScript, Python) colors functions:
  every library comes twice, and making one function wait changes every
  caller. The contract and ADR 0087 reject it.
- **Stackful green threads** (Go, Java's virtual threads) need no coloring
  but give every task a stack and a garbage-collected or atomically counted
  shared heap, and leave tasks detached by default (`go f()` outlives its
  caller; leaks and lost errors are common).
- **Structured concurrency** (Trio's nurseries, Kotlin's `coroutineScope`,
  Swift's task groups, Java's `StructuredTaskScope`) ties every task to a
  lexical scope that waits for it, so errors and cancellation have one
  place to go. This is the model the contract already chose.

## Decision

### 1. Model

1. **No colors.** One calling convention. Whether a function can suspend
   is an inferred effect, as today; `sync fn` asserts it can't, checked
   transitively. `async fn` stays accepted as a contract that a function
   *may* suspend (so callers compiled against an exported interface stay
   correct if a later body starts waiting); it never spawns, allocates or
   changes a call. There is no `await`, no future type, and no visible
   frame.
2. **A task is the work of one scope branch or one root.** The roots are
   `main` and, in a server, each request. Inside a task, calls happen in
   the order written, exactly as today: suspension never reorders effects
   (contract, "Semantics"; ADR 0087 Revision 1).
3. **Concurrency only where written.** Two pieces of work overlap only
   inside a structured scope (section 3). The compiler never runs effectful
   calls concurrently on its own.
4. **No task outlives its scope.** There are no task handles, no `spawn`
   that returns one, and no detached tasks. A scope ends only when every
   child has completed, failed or been cancelled and cleaned up.
5. **One thread per process.** Tasks of a process run on one thread, the
   std.http worker's (ADR 0048). Concurrency comes from overlapping waits.
   Parallel CPU work in one process is slice C6, gated separately; until
   then the multicore answer stays one process per core.

Because of 5, the runtime's non-atomic reference counts and copy-on-write
stay correct, and the only races possible are logical: two branches
interleaving at suspension points. Section 4's checks rule out the ones
that would change a result.

### 2. Suspension points

A task suspends only at these, and nowhere else:

- a wait on I/O readiness: std.net and std.http reads, writes and accepts;
  PostgreSQL statements and pool waits (ADR 0087; SQLite stays a direct
  call);
- `std.time.sleep(d)`, which inside a scheduler suspends instead of
  blocking the thread (outside one, as in a plain `main` with no scope, it
  keeps ADR 0106's blocking behavior; the result is the same);
- `std.task.yield_now()`;
- joining a scope;
- the fairness check on a resumable function's loop back-edges
  (section 6).

A function is Resumable if it can reach one of these; everything else
stays a direct C call with today's code. **A program that never suspends
links no scheduler and generates the same C as today**: Hello World stays
22,568 bytes. This is a release check, not an aim.

### 3. Structured scopes (syntax provisional)

Three forms, all expressions:

```fastc
import std.task.{Timeout}
import std.time.{seconds}

fn dashboard(db: Db, id: int) -> Dashboard ! SqlError | Timeout {
    (user, orders, balance) = timeout(seconds(3)) {
        parallel {
            users.find(db, id)?
            orders.for_user(db, id)?
            accounts.balance(db, id)?
        }
    }?
    Dashboard(user, orders, balance)
}

fn thumbnails(urls: [str]) -> [Image] ! FetchError {
    parallel for url in urls limit 8 { fetch_image(url)? }
}
```

- **`parallel { a  b  c }`** runs each line as a child task and is a tuple
  of their values, in the order written (one line: that value).
- **`parallel for x in xs limit n { … }`** runs the body once per element
  with at most `n` children at a time, and is an array in `xs`'s order.
  `limit` is required and must be a positive `int`; there is no unbounded
  form.
- **`timeout(d) { … }`** runs its body as one child with a deadline `d`
  (a `Duration`) from now, and is `T ! Timeout`. `deadline(i) { … }` takes
  an `Instant`. Deadlines nest: the effective one is the earliest.

A `race { … }` (first success wins, the rest are cancelled) is deferred
until the all-fail selection is specified; channels, and dynamic task
counts other than `parallel for`, are out of scope here.

### 4. What the checker proves

| Property | How | Refused with |
| --- | --- | --- |
| No task outlives its scope | Scopes are the only way to make a task, and they are expressions; nothing can hold a running task | — (by construction) |
| No branch changes what another reads | A `mut` variable of the enclosing function that one child assigns (directly, or through a `mut` parameter, ADR 0073) can be neither read nor assigned by any other child of that scope | "`total` is changed in one branch of `parallel` and read in another; give each branch its own result and combine them after" |
| One owner for unique values | A `std.memory` `Block` (O6) or a transaction handle `tx` (ADR 0083 §8) moves into at most one child; the owner token is checked as today | "`tx` is used by two branches; a transaction runs one statement at a time" |
| Regions outlive their tasks | A scope inside `region r { }` joins before the region ends, so its children may use the region's values; a child's value escaping the region is refused as today (O5) | O5's existing escape message |
| No borrow held across a suspension that the callee doesn't own | A `borrow T` parameter is readable across suspension only because the caller is suspended with it: a borrowed value given to two children of one scope is fine (both read); a `mut` one is not | as row 2 |
| Bounded | Every `parallel for` has `limit`; every scope's child count is that limit or the number of lines | "`parallel for` needs `limit n`: the most children running at once" |
| Contracts | `sync fn` can't reach a suspension point, scope or `timeout` (transitively), as today | the existing contract message, naming the call chain |

Reading captured immutable values from several children is allowed:
values are immutable and reference counts are single-threaded (section 1,
item 5).

### 5. Errors and cancellation

- **Errors.** `?` inside a child fails that child with the error. The
  scope's error type is the union of its children's. When a child fails,
  the scope cancels the others, waits for them, and then fails with **the
  error of the earliest child in source order among those that failed**
  (not counting `Cancelled`): a fixed rule, so a test gets the same error
  every run, whatever the timing.
- **Cancellation is cooperative.** A cancelled task stops at its next
  suspension point, where the wait fails with `std.task.Cancelled`, which a
  child can't catch and continue: `catch` on `Cancelled` is refused, and
  cleanup runs (the destruction order of a normal return, exactly once,
  as the research emitter already guarantees). A task never suspends again once
  cancelled except to join its own scope.
- **Sources of cancellation:** a sibling's failure; a `timeout` or
  `deadline` passing (the child gets `Cancelled`, the scope fails with
  `Timeout`); the enclosing task being cancelled; in a server, the request's
  deadline from std.http's timeouts or the client closing its connection
  (ADR 0087 items 3–4).
- **External effects aren't undone.** A statement already sent is
  cancelled with `CancelRequest` (ADR 0084); its connection, now in an
  uncertain state, is discarded and replaced (ADR 0087 item 7). A
  transaction cancelled before commit rolls back. A cancellation after
  `COMMIT` was sent reports ADR 0083's uncertain-commit error, never a
  silent success or failure.
- **Foreign code isn't interrupted.** A blocking C call finishes; the
  cancellation takes effect at the next suspension point (slice C5's
  bridge moves such calls off the thread).

### 6. Runtime

- **Frames:** stackless, generated by the continuation emitter, sized and
  laid out at compile time; one allocation per task from a per-worker free
  list. Direct calls stay direct inside resumable code when the callee
  can't suspend (frame elision), and a call that completes without waiting
  returns on the fast path without touching the scheduler.
- **Scheduler:** one per process, linked only when something can suspend.
  A run queue in readiness order; a monotonic timer heap (std.time's
  `CLOCK_MONOTONIC`); `epoll` on Linux for sockets (the existing std.http
  loop becomes the scheduler's poller, not a second one). Other platforms'
  backends (kqueue, IOCP) sit behind the same contract later.
- **Fairness:** a resumable function's loop back-edges decrement a budget
  (one compare and branch); at zero the task yields. Direct functions are
  not instrumented, so a CPU-bound direct function runs to completion: the
  docs say so and `yield_now()` exists. This meets ADR 0087 item 6 for
  everything that can suspend.
- **Admission:** a server's worker holds at most `max_in_flight` request
  tasks (default 1024, a std.http option); the next connection gets 503
  with `Retry-After` at once. A scope's children are admitted up to its
  bound; `fastc explain resources` reports frame bytes per resumable
  function and the bound of each scope.
- **Blocking bridge (C5):** an `extern` function declared `blocking` runs
  on a bounded per-process thread pool (default 4 threads, a queue of 64);
  the calling task suspends until it returns. Thread-affine foreign calls
  are not moved silently: they are refused in a scope unless declared
  `blocking`.

### 7. std.task

A new experimental std module holding what isn't syntax:
`Cancelled`, `Timeout`, `yield_now()`, and `in_task() -> bool` for
libraries that choose between blocking and suspending. std.time's `sleep`
and std.http's server options (`max_in_flight`) change as described; no
other std API changes signature.

### 8. Interaction with existing features

- **std.http.** A handler that can suspend runs as a request task; one
  that can't runs exactly as today (direct, no frame). Mixed route tables
  work. The per-request deadline is the server's existing timeout.
- **std.sql / std.postgres.** Statements and pool waits suspend (C4);
  `transaction` pins its connection across suspensions (owner token); pools
  stay per worker (ADR 0087 item 8), and the tasks waiting for a connection
  are bounded by the pool's queue (ADR 0084), failing with its error when
  full rather than waiting without bound. SQLite stays direct.
- **Logging and output.** A line from `print` or a `Log` call is written
  whole; lines from different children interleave only at suspension
  points.
- **Tests.** `fastc test` runs each test as a root task, with the
  deterministic scheduler (section 9) so a concurrent test is repeatable.

## 9. Testing races

- **Deterministic schedule.** A test build reads `FASTC_SCHEDULE=seed:N`
  and chooses among ready tasks with a seeded generator instead of
  readiness order; I/O and timers are simulated in that mode. Every
  concurrency golden runs under 200 seeds and must give the same output and
  the same error (section 5's rule makes errors comparable).
- **Cancellation at every point.** For every fixture, cancel at each
  suspension point in turn (the research harness already does this for
  straight-line and branching frames) and check exactly-once cleanup with
  managed allocation tracking and ASan/UBSan, LeakSanitizer where the host
  allows.
- **Forced resumable lowering.** A research flag lowers every function as
  Resumable; the whole golden suite must give identical output under GCC
  and Clang. This is the differential oracle for C1.
- **Fault injection** on the poller: `EAGAIN`, short reads and writes,
  resets, a client closing mid-request, a pool connection dying mid-
  statement.
- **C6 only:** TSan clean, and the determinism test at 1, 2 and N threads
  (roadmap phase 5's exit).

## 10. What agents and tools show

- `fastc explain resources` lists each function's execution class
  (Direct, Resumable), the call chain that makes it resumable, its frame
  bytes, and each scope's bound.
- `fastc symbols --json` and the language server's hover mark functions
  that may suspend, with the reason.
- Every refusal in section 4 is a `check --json-v1` diagnostic with a fix
  in its help.
- `fastc capabilities` gains `structured_concurrency` (experimental from
  C3); `docs/stability.md`'s `stable_concurrency_api` row points here.
- The guide gains a `concurrency` topic and recipes: two queries at once
  with a timeout, a bounded `parallel for` over URLs, a server handler on
  PostgreSQL. `fastc docs std.task` documents the module.

## Slices

| Slice | What | Done when |
| --- | --- | --- |
| C0 | This ADR | Accepted by the owner, with the syntax of section 3 confirmed or changed |
| C1 | Production resumable lowering: loops, early returns, `?`, calls nested in expressions, `match`; one root task; `sleep` suspends inside it | The golden suite passes under forced resumable lowering (GCC, Clang; ASan, UBSan); cancellation at every suspension point of every fixture cleans up once; Hello World and the HTTP server sizes unchanged |
| C2 | Scheduler with `epoll` and timers; std.net and std.http suspend; request tasks; `max_in_flight` and 503; request deadlines and client-disconnect cancellation | HTTP throughput for non-suspending handlers within 2% of v0.2.7 (`bench/http`); with a handler sleeping 100 ms, 4 workers serve about `max_in_flight` × 4 requests at once; memory per suspended request reported |
| C3 | `parallel`, `parallel for … limit`, `timeout`, `deadline`; std.task; section 4's checks; failure selection | A golden for every refusal; section 9's 200-seed runs identical; failure selection repeatable; guide topic and recipes checked by `embedded_examples` |
| C4 | PostgreSQL statements and pool waits suspend; `CancelRequest` on deadline and disconnect (ADR 0087 CC1, CC2) | ADR 0087's CC1 and CC2 acceptance; no leaked connection after 10,000 cancellations |
| C5 | `blocking` foreign calls on a bounded thread pool | A blocking call in a request doesn't stall other requests; pool bounds enforced and reported |
| C6 | CPU parallelism in one process: shared marking at the boundary, atomic counts only for marked values | TSan clean; determinism at 1, 2 and N threads; a parallel kernel beats single-threaded C with its %CPU shown; decrement overhead under 3% (roadmap phase 5) |
| C7 | Promotion toward Preview | Contract gate 7: sanitizers, races, fault injection, deterministic scheduler and differential tests in the release gate; task memory, idle CPU, throughput, tail latency and synchronous overhead measured against matched Rust (tokio) and Go programs |

C1 is a compiler change with no new syntax and is checkable on its own;
C2 and C4 deliver ADR 0087's non-blocking database calls before any new
syntax exists; C3 adds the syntax.

## Not decided here (out of scope)

- `async`/`await`, futures, task handles, detached tasks, `spawn`.
- Channels, mutexes, atomics and other shared mutable state; a later ADR,
  bounded by default as the contract says.
- `race` and the all-fail selection rule.
- Preempting foreign code or direct CPU-bound functions.
- Actors, distributed tasks, tasks across processes (workers stay
  share-nothing, ADR 0048).
- Pipelining database statements (ADR 0087 Revision 1).
- Platform backends other than Linux `epoll`.
- Automatic parallelization of effectful code; of pure code only with a
  proof of equivalence and a cost model (contract gate 6), not here.

## Rejected alternatives

- **`async`/`await`.** Colors functions and splits libraries (ADR 0087).
- **Stackful tasks (a stack per task).** Simpler lowering, but a stack per
  waiting request instead of a frame of its live values, and no compile-
  time frame size for `explain resources`. Kept only as a benchmark
  comparison (contract, "Selected execution policy").
- **Detached tasks with handles** (`spawn` returning a `Task[T]`). Errors
  and cancellation would need somewhere to go after the spawner returned;
  structured scopes give them one.
- **Threads sharing one heap now.** Needs atomic counts everywhere or a
  proof per value; C6 does it only for values marked at the boundary, and
  only after C1–C3.
- **First-failure-in-time error selection.** Faster to report, but the
  error a test sees would depend on timing.
