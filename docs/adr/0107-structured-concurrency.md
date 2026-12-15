# ADR 0107: Structured concurrency: tasks that suspend, scopes that join

- **Status:** Proposed 2026-12-15, revised the same day after the owner's
  design review (see *Revision 1* at the end). Nothing is implemented beyond
  the research continuation emitter it builds on. The owner kept the syntax
  of section 3 (`parallel`, `limit`, `timeout`, `deadline`); the ADR awaits
  final acceptance before C1 starts.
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
    (PostgreSQL, pools, `CancelRequest`, `CommitUnknown`) and its
    *Revision 2* (isolation, `lock_timeout`, row locks);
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
   transitively. There is no `await`, no future type, no task handle and no
   visible frame, and no annotation is ever required to call, define or
   export a function that suspends.
2. **`async fn` is an optional interface contract, nothing more.** Writing
   `async fn f(…)` promises that callers must be prepared for `f` to
   suspend, even if today's body never does. The checker accepts it on any
   body; it changes no call, no generated code for a body that doesn't
   suspend, and nothing a caller writes. Its one effect: an exported
   `async fn` is classified Resumable in its module's interface, so a later
   body that starts waiting doesn't change the interface callers were
   checked against (and a `sync fn` caller is refused against it from the
   start). It never spawns, allocates or starts a task. A program that
   never writes `async` loses nothing: the classification is inferred.
3. **A task is the work of one scope branch or one root.** The roots are
   `main` and, in a server, each request. Inside a task, calls happen in
   the order written, exactly as today: suspension never reorders effects
   (contract, "Semantics"; ADR 0087 Revision 1).
4. **Concurrency only where written.** Two pieces of work overlap only
   inside a structured scope (section 3). The compiler never runs effectful
   calls concurrently on its own.
5. **No task outlives its scope.** There is no `spawn`, no task handle and
   no detached task. A scope ends only when every child has completed,
   failed or been cancelled and cleaned up.
6. **One thread per process until C6.** Tasks of a process run on one
   thread, the std.http worker's (ADR 0048). Concurrency comes from
   overlapping waits. Parallel CPU work in one process is slice C6, gated
   separately; until then the multicore answer stays one process per core.

Because of 6, the runtime's non-atomic reference counts and copy-on-write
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
- joining a scope, and waiting for admission to a budget (section 6);
- the fairness check on a resumable function's loop back-edges
  (section 7).

A function is Resumable if it can reach one of these; everything else
stays a direct C call with today's code. **A program that never suspends
links no scheduler and generates the same C as today**: Hello World stays
22,568 bytes. This is a release check (section 11), not an aim.

### 3. Structured scopes

The owner kept these names in review. All three forms are expressions.
Error types are written with `fails`, as everywhere in the current language
(the legacy `!` form is not used in this ADR).

```fastc
import std.task.{Timeout}
import std.time.{seconds}

fn dashboard(db: Db, id: int) -> Dashboard fails SqlError | Timeout {
    (user, orders, balance) = timeout(seconds(3)) {
        parallel {
            users.find(db, id)?
            orders.for_user(db, id)?
            accounts.balance(db, id)?
        }
    }?
    Dashboard(user, orders, balance)
}

fn thumbnails(urls: [str]) -> [Image] fails FetchError {
    parallel for url in urls limit 8 { fetch_image(url)? }
}
```

- **`parallel { a  b  c }`** runs each line as a child task and is a tuple
  of their values, in the order written (one line: that value). Its type is
  `(A, B, C) fails EA | EB | EC`.
- **`parallel for x in xs limit n { … }`** runs the body once per element
  with at most `n` children at a time, and is an array in `xs`'s order:
  `[T] fails E`. `limit` is required and must be a positive `int`; there is
  no unbounded form. `n` is a request, capped by the enclosing budget
  (section 6).
- **`timeout(d) { … }`** runs its body as one child with a deadline `d`
  (a `Duration`) from now; **`deadline(i) { … }`** takes an `Instant`. If
  the body has type `T fails E`, the scope has type `T fails E | Timeout`:
  the body's own error when the body fails before expiry, `Timeout` when the
  deadline passes first. A body that fails *after* expiry but before it
  observed the cancellation still reports `Timeout` (the deadline is why the
  work is being abandoned). Deadlines nest: the effective one is the
  earliest of the scope's and all enclosing ones. Section 5.3 defines
  exactly what a deadline guarantees.

A `race { … }` (first success wins, the rest are cancelled), channels, and
dynamic task counts other than `parallel for` are out of scope here.

### 4. What the checker proves

#### 4.1 Branch isolation by places, not names

The unit of the check is a **place**: a root (a local, a parameter, a
capture) followed by a path of fields and indexes (`a`, `a.b`, `a.items[i]`,
`a.items[_]` for an index the checker can't evaluate). Every child of a
scope gets a **write set** and a **read set** of places, computed from:

- assignments and in-place updates in the child's body, including through
  `mut` parameters (ADR 0073) of every function it calls: a call passing
  `p` as a `mut` argument adds `p` to the write set;
- values captured by function values the child creates or calls (a closure
  that assigns its capture writes the captured place);
- aliases: two names bound to the same `mut` storage (a `mut` parameter and
  the caller's variable it came from) are the same root, so a write through
  either is a write to both;
- foreign handles and `std.memory` `Block`s: a `Block`, or a value passed to
  an `extern` call that its declaration marks as kept or written, is a
  **unique resource**; using it in a child puts its identity in that child's
  write set;
- resource identities: a transaction handle `tx`, an exclusive database
  connection (section 8.2), a socket or listener, and any value of an
  `opaque` type its module marks unique are identified by their identity,
  not their name, so copying the reference into another variable doesn't
  hide it.

Two places **overlap** when one is a prefix of the other, or when they
differ only in indexes the checker can't prove distinct (`a[i]` and
`a[j]`, `a[_]` and `a[0]`). Constant distinct indexes (`a[0]`, `a[1]`) and
distinct fields (`a.x`, `a.y`) don't overlap.

**Rule:** a child's write set may not overlap any other child's read set
or write set in the same scope. Reads may overlap freely: values are
immutable and reference counts are single-threaded. A unique resource may
appear in at most one child.

| Program | Verdict | Why |
| --- | --- | --- |
| `parallel { total = total + a()   print(total) }` | refused | `total` written in child 1, read in child 2 |
| `parallel { s.x = f()   s.y = g() }` | accepted | `s.x` and `s.y` are distinct fields |
| `parallel { xs[0] = f()   xs[1] = g() }` | accepted | distinct constant indexes |
| `parallel for i in ids limit 4 { xs[i] = f(i) }` | refused | `xs[i]` across iterations: `i` not provably distinct per child |
| `parallel { bump(n)   show(n) }` where `bump(x: mut int)` | refused | `bump` writes `n` through a `mut` parameter |
| `parallel { add()   print(n) }` where `add` is a closure assigning its capture `n` | refused | the closure writes its capture `n` |
| `parallel { q.run(tx, a)   q.run(tx, b) }` | refused | `tx` is a unique resource in two children |
| `parallel { users.find(pool, 1)   users.find(pool, 2) }` | accepted | a pool is shareable (section 8.2) |
| `c = conn` then `parallel { c.run(a)   conn.run(b) }` | refused | `c` and `conn` are the same exclusive connection |
| `parallel { read_le(block, 0)   write_le(block, 8, x) }` | refused | a `Block` is a unique resource |

Messages name both places and both lines, and the help says how to
restructure: "`total` is changed in one branch of `parallel` (line 4) and
read in another (line 5); give each branch its own result and combine them
after the scope."

A `parallel for` body counts as one child per iteration: a body writing a
place that doesn't depend on the loop variable through a provably distinct
index is refused.

#### 4.2 Other properties

| Property | How | Refused with |
| --- | --- | --- |
| No task outlives its scope | Scopes are the only way to make a task, and they are expressions; nothing can hold a running task | — (by construction) |
| Regions outlive their tasks | A scope inside `region r { }` joins before the region ends, so its children may use the region's values; a child's value escaping the region is refused as today (O5) | O5's existing escape message |
| Borrows across suspension | A `borrow T` value given to several children is read by all of them, which section 4.1 allows; the caller is suspended at the join, so the borrow outlives every child | — |
| Bounded | Every `parallel for` has `limit`; every scope's child count is that limit or the number of lines | "`parallel for` needs `limit n`: the most children running at once" |
| Contracts | `sync fn` can't reach a suspension point, scope or `timeout` (transitively), as today | the existing contract message, naming the call chain |
| Cooperation under deadlines | A `timeout` or `deadline` body that can reach no suspension point and no resumable back-edge (section 7) can't observe cancellation | a warning: "this `timeout` body can't be interrupted: `fib` never suspends, so it runs to the end whatever the deadline; call `yield_now()` in its loop, or move the work outside the deadline" |

### 5. Errors, cancellation and deadlines

#### 5.1 Failure selection

- `?` inside a child fails that child with the error. The scope's error
  type is the union of its children's.
- **Fail-fast.** When a child fails, the scope cancels its other running
  children immediately and stops admitting new ones (`parallel for`).
- After every child has finished, failed or been cancelled and cleaned up,
  the scope fails with **the error of the child with the lowest source
  index among the failures actually observed** (`Cancelled` is not a
  failure for this rule). For `parallel { … }` the index is the line; for
  `parallel for` it is the element's index in `xs`.
- **What is guaranteed:**
  - *Same-seed reproducibility.* Under the deterministic scheduler
    (section 10), with the same seed and the same simulated I/O, a scope
    gives the same value or the same error every run.
  - *Schedule independence* holds only for the value of a scope in which no
    child fails (results are in source or input order, whatever finishes
    first), and for a scope in which exactly one child can fail on the given
    inputs.
  - *Not guaranteed:* which error a scope reports, across schedules, when
    two or more children can fail. A sibling may be cancelled before it
    reaches its own failure, so the set of observed failures depends on
    timing. Prompt cancellation is not traded away to manufacture a
    schedule-independent error. A test that needs one error makes the
    failure single, or checks the error against the union.

#### 5.2 Cancellation

- **Cooperative.** A cancelled task stops at its next suspension point,
  where the wait fails with `std.task.Cancelled`. A child can't catch it and
  continue: a `catch` that would handle `Cancelled` is refused. Cleanup runs
  in the destruction order of a normal return, exactly once, as the research
  emitter already guarantees. A cancelled task doesn't suspend again except
  to join its own scope and to finish cleanup that itself waits (closing a
  socket, rolling back or discarding a connection). That cleanup runs under
  a cleanup allowance (default 1 s, a std.task setting), after which the
  resource is handed to the runtime's background close.
- **Sources:** a sibling's failure; a `timeout` or `deadline` passing; the
  enclosing task being cancelled; in a server, the request's deadline from
  std.http's timeouts or the client closing its connection (ADR 0087
  items 3–4).
- **Foreign code isn't interrupted.** A blocking C call finishes; the
  cancellation takes effect at the next suspension point (slice C5's bridge
  moves such calls off the thread).

#### 5.3 What a deadline guarantees

Four moments are distinct, and the ADR promises only what this table says:

| Moment | Definition | Guarantee |
| --- | --- | --- |
| Expiry | The monotonic clock reaches the effective deadline | Observed by the scheduler's timer heap within one scheduler turn |
| Cancellation delivery | Every task inside the scope is marked cancelled, and the waits it is suspended in are woken with `Cancelled` | Immediately after expiry for suspended tasks; for a running task, at its next suspension point or resumable back-edge |
| Cleanup completion | Every cancelled task has run its cleanup | After delivery, bounded by the cleanup allowance for cleanup that waits |
| Scope completion | The scope returns `Timeout` (or the body's earlier error) to its caller | When every child's cleanup is complete |

A deadline is a **cooperative cancellation deadline, not a hard bound on
running time**. Code that never suspends (a direct CPU-bound function, a
foreign call) runs to its end, and the scope completes after it, late.
Section 4.2's warning flags bodies that can't observe cancellation at all.
The cancellation latency of suspended tasks is a C2 target (section 11).

### 6. Budgets: bounded across nesting and requests

A mandatory `limit` bounds one scope; nested scopes would still multiply
(`limit 100` inside `limit 100` is 10,000 tasks). Every task therefore runs
inside a **budget**, and child scopes draw from their parent's budget
instead of creating their own.

- **What a budget counts:** live tasks; frame memory (bytes of resumable
  frames, known at compile time); pending I/O operations; database
  connections held; entries waiting for admission; nesting depth of scopes.
- **Where budgets come from:** each root task gets one. For `main` the
  defaults are std.task settings; for a server request they come from
  std.http's options (`max_tasks_per_request`, `max_frame_bytes_per_request`,
  defaults 256 tasks and 1 MiB), and a worker admits at most
  `max_in_flight` requests (section 7).
- **Drawing, not multiplying.** A scope's children are admitted only while
  the budget has room. `limit n` is the most the scope *asks* for; the
  budget decides how many run. So `parallel for c in customers limit 100 {
  parallel for o in c.orders limit 100 { … } }` runs at most the request's
  256 live tasks in total, however the two limits multiply.
- **No admission deadlock.** A task waiting at a join holds no permit: when
  a parent suspends to join its scope, its own task permit is **lent to its
  children** (the first child admitted runs on it) and returned when the
  scope ends. Permits are held only by tasks that can run, i.e. counted per
  leaf of the task tree, so a parent can never hold the permits its children
  need. Frame memory can't be lent (a joining parent's frame still holds its
  live values), so admission of frame bytes waits only on frames that will be
  released: if the frames of the asking scope's ancestors plus one child
  frame don't fit in the budget, waiting can't help, and the scope fails at
  once with `BudgetExceeded` instead of waiting (below). `fastc explain
  resources` reports this chain's bytes, so the case is visible before it
  runs.
- **When a budget is full:**
  - *Back-pressure* (default): admission suspends the asking scope until a
    permit or frame bytes are free. Children of one scope are admitted in
    source or input order, first come first served.
  - *Error* when waiting can't help: if a child's frame plus its
    ancestors' frames exceed the budget, or nesting passes the depth limit
    (default 16), the scope fails at once with
    `std.task.BudgetExceeded(kind:, limit:)`.
  - A request that can't be admitted at all gets 503 with `Retry-After`
    (section 7).
- **Diagnostics.** `fastc explain resources` reports each scope's `limit`,
  the worst-case frame bytes per child and per nesting chain, and flags a
  chain whose product of limits exceeds the default budget ("these nested
  scopes ask for up to 10,000 tasks; a request's budget runs 256 at once").
  At run time `BudgetExceeded` names the kind, the limit and the scope's
  source line; a debug build logs back-pressure waits longer than 100 ms.
- **Every queue is bounded.** Run-queue entries are bounded by live tasks;
  admission waiters by the budget's queue size; pool waiters by the pool's
  queue (ADR 0084); the C5 thread pool's queue by its own bound. Each has a
  defined behavior when full. There is no unbounded queue.

### 7. Runtime

- **Frames:** stackless, generated by the continuation emitter, sized and
  laid out at compile time; one allocation per task from a per-worker free
  list. Direct calls stay direct inside resumable code when the callee
  can't suspend (frame elision), and a call that completes without waiting
  returns on the fast path without touching the scheduler.
- **Scheduler:** one per process, linked only when something can suspend.
  A run queue in readiness order; a monotonic timer heap (std.time's
  `CLOCK_MONOTONIC`); `epoll` on Linux for sockets (the existing std.http
  loop becomes the scheduler's poller, not a second one). Other platforms'
  backends sit behind the same contract later.
- **Fairness:** a resumable function's loop back-edges decrement a counter
  (one compare and branch); at zero the task yields. Direct functions are
  not instrumented, so a CPU-bound direct function runs to completion
  (section 5.3); `yield_now()` exists for it.
- **Request admission:** a server's worker holds at most `max_in_flight`
  request tasks (default 1024, a std.http option); the next connection gets
  503 with `Retry-After` at once.

### 8. Interaction with existing features

#### 8.1 std.http, logging, tests

- A handler that can suspend runs as a request task with its own budget;
  one that can't runs exactly as today (direct, no frame). Mixed route
  tables work. The per-request deadline is the server's existing timeout.
- A line from `print` or a `Log` call is written whole; lines from
  different children interleave only at suspension points.
- `fastc test` runs each test as a root task under the deterministic
  scheduler (section 10), so a concurrent test is repeatable by seed.

#### 8.2 Databases: pools, connections and cancellation

The checker distinguishes two kinds of database values:

- **Shareable:** a pool (std.postgres's pooled `Db`, ADR 0084 section 6,
  slice PG3). Several children may use it at once; each statement takes a
  connection from the pool for its duration.
- **Exclusive:** a single physical connection (a `Db` opened without a
  pool, a connection taken from a pool, SQLite's `Db`) and a transaction
  handle `tx` (ADR 0083 §8, ADR 0084). These are unique resources
  (section 4.1): using one in two children of a scope is refused, so
  statements on one physical connection never interleave.

PostgreSQL cancellation follows this state table; each row is tested in C4
with fault injection (section 10):

| State when cancelled | What happens | Error the cancelled child sees | Connection afterwards |
| --- | --- | --- | --- |
| Waiting for a pool connection | Removed from the pool's wait queue | `Cancelled` | none was taken |
| Statement not yet sent | Not sent | `Cancelled` | returned to the pool, clean |
| Statement executing (including a row-lock wait) | `CancelRequest` sent on a separate connection (ADR 0084); the task waits, within the cleanup allowance, for the server's error or completion | `Cancelled` | returned if the server answered and the protocol is in sync; otherwise discarded and replaced |
| Transaction open, before `COMMIT` | `ROLLBACK` sent; if it can't finish within the cleanup allowance the connection is discarded (the server rolls back on disconnect) | `Cancelled` | returned after a confirmed rollback, else discarded |
| `COMMIT` sent, outcome confirmed | The committed outcome stands; cancellation doesn't undo it | none for the transaction (its value is kept); the child unwinds with `Cancelled` at its next suspension point | returned |
| `COMMIT` sent, outcome unknown (connection lost or cancelled in flight) | Nothing is retried | `CommitUnknown` (ADR 0084), which takes precedence over `Cancelled` for that child and counts as an observed failure under section 5.1 | discarded |

- **Never retried automatically.** No layer of the runtime or std retries a
  statement or transaction whose outcome is unknown. A program may retry a
  write after `CommitUnknown` only with an idempotency key, so a second
  attempt can't apply the write twice. The hook is an idempotency key on
  `transaction` blocks, to be specified in ADR 0084 with PG3 (a revision
  there, as ADR 0084's error table already anticipates for `CommitUnknown`);
  until it ships, `CommitUnknown` reaches the program and the guide's recipe
  shows the manual pattern (a key column with a unique constraint, checked
  on retry).
- **Row locks and `lock_timeout`** (ADR 0084 *Revision 2*): a lock wait is a
  statement executing, and cancellation follows that row. A `lock_timeout`
  expiry is the server's error, not `Timeout`.
- Pools stay per worker (ADR 0087 item 8); their waiters are bounded by the
  pool's queue (ADR 0084) and count against the request's budget
  (section 6). SQLite stays direct.

#### 8.3 The blocking bridge (C5): verified transfer

An `extern` function declared `blocking` may run on a bounded per-process
thread pool (default 4 threads, a queue of 64) while the calling task
suspends. Because this is the first time Fastc values cross a thread, C5
introduces a **verified transfer boundary** in the same slice; `blocking`
alone never moves anything. Each argument and the result must be one of:

- **copied:** a value of a plain type (integers, `float`, `bool`, `byte`,
  `layout(c)` records of them), or a `str` or `[byte]` the bridge copies
  into a buffer owned by the call;
- **moved exclusively:** a unique value (a `Block`, an owned array) whose
  last use is the call, moved to the worker thread and back; the checker
  proves from ADR 0067's last-use facts that the caller holds no other
  reference;
- **proven thread-safe:** a type its module marks safe to share, kept out of
  non-atomic reference counting (only std types until C6 defines the
  marking for user types).

Everything else is refused at the call: "`conn` can't be passed to a
`blocking` call: a database connection belongs to its thread; call it
directly, or pass the values it needs." Thread-affine resources (sockets the
scheduler polls, database connections, values with non-atomic counts shared
elsewhere) are refused even when the function is declared `blocking`.

### 9. std.task

A new experimental std module holding what isn't syntax: `Cancelled`,
`Timeout`, `BudgetExceeded`, `yield_now()`, `in_task() -> bool` for
libraries that choose between blocking and suspending, and the settings for
`main`'s budget and the cleanup allowance. std.time's `sleep` and std.http's
server options (`max_in_flight`, `max_tasks_per_request`,
`max_frame_bytes_per_request`) change as described; no other std API
changes signature.

### 10. Testing races

- **Deterministic scheduler, same-seed reproducibility.** A test build reads
  `FASTC_SCHEDULE=seed:N` and chooses among ready tasks with a seeded
  generator instead of readiness order; I/O and timers are simulated. A run
  with a given seed must reproduce exactly: same output, same error, same
  cleanup order. Every concurrency golden runs under **200 seeds**; its
  expected output may list the alternatives section 5.1 permits, and every
  seed's result must be one of them.
- **Exhaustive exploration of small graphs.** For fixtures of up to 4 tasks
  and 6 suspension points each, a model-checking mode enumerates every
  interleaving (with partial-order reduction) and checks the fixture's
  invariants and permitted results on all of them.
- **Cancellation at every suspension point.** For every fixture, cancel at
  each suspension point in turn and check exactly-once cleanup with managed
  allocation tracking and ASan/UBSan, plus LeakSanitizer where the host
  allows.
- **Randomized fault injection** on the poller and the database client:
  `EAGAIN`, short reads and writes, resets, a client closing mid-request,
  timeouts firing early, a pool connection dying mid-statement and during
  `COMMIT` (every row of section 8.2's table).
- **Stress runs.** Long runs (30 minutes in the nightly gate, 8 hours before
  C7) of mixed request loads with random cancellations and faults, checking
  that RSS, file descriptors, frames and pool connections don't grow.
- **Forced resumable lowering.** A research flag lowers every function as
  Resumable; the whole golden suite must give identical output under GCC
  and Clang. This is the differential oracle for C1.
- **C6 only:** TSan clean, and the determinism test at 1, 2 and N threads
  (roadmap phase 5's exit).

### 11. Acceptance targets

These are **targets**, to be measured when each slice lands; none is a
measurement yet.

| Target | Value | Checked from |
| --- | --- | --- |
| Hello World executable | unchanged at 22,568 bytes | C1, then every slice |
| Throughput of non-suspending HTTP handlers | within 2% of v0.2.7 (`bench/http`) | C2 |
| Minimal suspended task | under 256 bytes, excluding captured data | C1 (frame), C2 (with scheduler state) |
| Idle scheduler CPU | effectively zero: blocked in `epoll_wait`, no busy polling | C2 |
| Cancellation of a suspended local task | under 1 ms at p99 under controlled load | C2 |
| Connection leaks after 10,000 cancellations | zero | C4 |
| Unbounded queues | zero (section 6) | C2, C4, C5 |
| Atomic reference counts | zero before C6 | every slice before C6 |

### 12. What agents and tools show

- `fastc explain resources` lists each function's execution class (Direct,
  Resumable), the call chain that makes it resumable, its frame bytes, each
  scope's limit, and nested chains whose limits exceed the budget.
- `fastc symbols --json` and the language server's hover mark functions
  that may suspend, with the reason.
- Every refusal and warning in section 4 is a `check --json-v1` diagnostic
  with a fix in its help.
- `fastc capabilities` gains `structured_concurrency` (experimental from
  C3); `docs/stability.md`'s `stable_concurrency_api` row points here.
- The guide gains a `concurrency` topic and recipes: two queries at once
  with a timeout, a bounded `parallel for` over URLs, a server handler on
  PostgreSQL. `fastc docs std.task` documents the module.

## Slices

**Order: C1 → C2 → C4 → C3 → C5 → C6 → C7.** The labels are kept; the
engine is built and proven on real database work before its syntax is
exposed. C2 depends on C1; C4 on C2; C3 on C1, C2 and C4; C5 on C3; C6 on
C5; C7 on all of them.

| Slice | What | Done when |
| --- | --- | --- |
| C0 | This ADR | Accepted by the owner |
| C1 | Production resumable lowering: loops, early returns, `?`, calls nested in expressions, `match`; one root task; `sleep` suspends inside it | Golden suite identical under forced resumable lowering (GCC, Clang; ASan, UBSan); cancellation at every suspension point of every fixture cleans up once; Hello World 22,568 bytes and HTTP server sizes unchanged; minimal frame under 256 bytes |
| C2 | Scheduler with `epoll` and timers; std.net and std.http suspend; request tasks; budgets and admission (section 6); `max_in_flight` and 503; request deadlines and client-disconnect cancellation | Non-suspending HTTP throughput within 2% of v0.2.7; idle CPU effectively zero; suspended-task cancellation under 1 ms p99; with a handler sleeping 100 ms, 4 workers serve about `max_in_flight` × 4 requests at once; memory per suspended request reported; no unbounded queue |
| C4 | PostgreSQL statements and pool waits suspend; section 8.2's state table; `CancelRequest` on deadline and disconnect (ADR 0087 CC1, CC2); pools versus exclusive connections in the checker | Every row of section 8.2 tested with fault injection; zero leaked connections after 10,000 cancellations; ADR 0087's CC1 and CC2 acceptance |
| C3 | `parallel`, `parallel for … limit`, `timeout`, `deadline`; std.task; section 4's checks; section 5's failure selection and deadline semantics | A golden for every refusal and warning in section 4; 200-seed runs reproducible per seed and within the permitted results; exhaustive exploration of the small fixtures; guide topic and recipes checked by `embedded_examples` |
| C5 | `blocking` foreign calls on a bounded thread pool with section 8.3's verified transfer | A blocking call in a request doesn't stall other requests; every refused transfer has a golden; pool bounds enforced and reported; zero atomic counts |
| C6 | CPU parallelism in one process: shared marking at the boundary, atomic counts only for marked values | TSan clean; determinism at 1, 2 and N threads; a parallel kernel beats single-threaded C with its %CPU shown; decrement overhead under 3% (roadmap phase 5) |
| C7 | Promotion toward Preview | Contract gate 7: sanitizers, races, fault injection, stress runs, deterministic scheduler and differential tests in the release gate; every target of section 11 met and recorded; task memory, idle CPU, throughput, tail latency and synchronous overhead measured against matched Rust (tokio) and Go programs |

C1 is a compiler change with no new syntax and is checkable on its own. C2
and C4 deliver ADR 0087's non-blocking database calls, inside request
tasks, before any new syntax exists; C3 then exposes the validated model.

## Not decided here (out of scope)

- `await`, futures, task handles, detached tasks, `spawn`.
- Channels, mutexes, atomics and other shared mutable state; a later ADR,
  bounded by default as the contract says.
- `race` and its all-fail selection rule.
- A general-purpose async framework or executor API.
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
  waiting request instead of a frame of its live values, and no compile-time
  frame size for `explain resources`. Kept only as a benchmark comparison
  (contract, "Selected execution policy").
- **Detached tasks with handles** (`spawn` returning a `Task[T]`). Errors
  and cancellation would need somewhere to go after the spawner returned;
  structured scopes give them one.
- **Threads sharing one heap now.** Needs atomic counts everywhere or a
  proof per value; C6 does it only for values marked at the boundary, and
  only after C1–C5.
- **Per-scope limits only.** Nested scopes multiply them; section 6's
  budgets bound the whole tree.
- **Waiting for every child before choosing an error** (to make the error
  schedule-independent). It gives up fail-fast cancellation: a failing
  request would keep its siblings running to the end.
- **Isolation by variable names.** Misses aliases, fields, `mut` parameters,
  closures and resources reached through copies; section 4.1 checks places
  and identities.

## Revision 1 (2026-12-15): design review

The owner approved the direction and the syntax (`parallel`, `limit`,
`timeout`, `deadline`; no `async`/`await` requirement, no `spawn`) and asked
for these changes before acceptance, all made in the body above:

1. **Failure semantics (section 5.1).** The first draft claimed the same
   error every run whatever the timing, which fail-fast cancellation can't
   give. Now: the lowest source index among observed failures, same-seed
   reproducibility guaranteed, schedule independence only for all-success
   and single-failure scopes.
2. **Hierarchical budgets (section 6).** Budgets per root task, drawn on by
   nested scopes; a joining parent's permit lent to its children so
   admission can't deadlock; back-pressure by default and `BudgetExceeded`
   when waiting can't help; diagnostics; every queue bounded.
3. **Deadlines (sections 3 and 5.3).** Expiry, delivery, cleanup and
   completion defined separately; a deadline is cooperative, not a hard
   bound; a warning for bodies that can't observe cancellation; the result
   type `T fails E | Timeout` and which error wins; examples use `fails`,
   not the legacy `!`.
4. **Databases (section 8.2).** A state table for PostgreSQL cancellation;
   `CommitUnknown` never retried, a retry only through an idempotency key
   (to be specified with PG3); pools shareable, connections and
   transactions exclusive and refused in two children.
5. **Isolation (section 4.1).** Places, aliases, `mut` parameters, closure
   captures, foreign handles and resource identities instead of names, with
   accepted and refused examples.
6. **Blocking bridge (section 8.3).** A verified transfer boundary (copy,
   exclusive move, proven thread-safe types) introduced in C5 itself;
   thread-affine resources refused; `blocking` alone moves nothing.
7. **Order.** C1 → C2 → C4 → C3 → C5 → C6 → C7, stated once and used
   everywhere.
8. **Testing (section 10).** Same-seed reproducibility, 200 seeds,
   exhaustive exploration of small graphs, randomized fault injection,
   stress runs.
9. **Timeout errors.** Covered by 3.
10. **`async fn` (section 1, item 2).** Kept as an optional interface
    contract with an exact meaning; no coloring, nothing required of
    callers.

Section 11 adds acceptance targets per slice, labelled as targets, not
measurements.
