# ADR 0107: Structured concurrency: tasks that suspend, scopes that join

- **Status:** Accepted 2026-12-15 by the owner, after two design reviews
  the same day (*Revision 1* and *Revision 2* at the end). The owner kept
  the syntax of section 3 (`parallel`, `limit`, `timeout`, `deadline`).
  Slice C1 is implemented (2026-12-15; *C1 implementation record* at the
  end). The engineering branch includes C2's request tasks in std.http,
  admission limits and handler deadlines (see the C2 records below).
  The rest of C2 is open. No concurrency capability is promoted until its
  slice's acceptance gate (sections 11 and *Slices*) passes.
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
  `(A, B, C) fails EA | EB | EC | BudgetExceeded` (see *Admission in the
  type* below).
- **`parallel for x in xs limit n { … }`** runs the body once per element
  with at most `n` children at a time, and is an array in `xs`'s order:
  `[T] fails E | BudgetExceeded`. `limit` is required; there is no
  unbounded form. `n` is a request, capped by the enclosing budget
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

**Admission in the type.** Admission can fail (section 6), and concurrency
adds no hidden failure: `std.task.BudgetExceeded` is part of a scope's
checked error type unless the checker proves the scope can't fail
admission. The proof holds when the scope's nesting depth is within the
depth limit and its worst-case reservation (section 6: its children's
chain reserves, from compile-time frame sizes) fits the **minimum budget**
std.task and std.http accept (64 KiB of frames and 16 tasks; a setting
below the minimum is refused when the program starts, with the setting's
name). Then `BudgetExceeded` is left out of the type, and `fastc explain
resources` says which scopes carry it and why. `timeout` and `deadline` add
no admission of their own beyond their body's one child, which the
enclosing reservation already covers.

**Invalid limits and expired deadlines.**

- `limit` must have type `int`; any other type is refused when checking. A
  constant `limit` of 0 or less is refused when checking ("`limit 0` runs
  nothing; the least is 1"). A computed `limit` of 0 or less is a contract
  violation found at run time and panics with the value and the line, like
  an index out of bounds; it is not an error value, so it doesn't widen the
  type.
- `deadline(i)` with `i` at or before now, and `timeout(d)` with `d` zero
  or negative, admit no child: the body doesn't start, and the scope fails
  with `Timeout` at once, without suspending. An enclosing deadline that has
  already passed does the same to every scope inside it.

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

**Disjoint places inside shared storage.** Fastc arrays and records are
reference-counted and copied on write, so "distinct places" needs more than
distinct paths. When children write disjoint fields or indexes of one
container, the checker and the scope also require:

- **Unique before forking.** Every container on a written path (`xs` for
  `xs[0]`, `s` and `s.items` for `s.items[2]`) is made uniquely owned
  *before* the first child starts: the scope copies it once if its count is
  above one. No copy-on-write can then happen inside a child, so children
  never race to replace the same storage.
- **Metadata untouched.** No child may change a written container's length
  or capacity or replace it whole: `push`, `pop`, `insert`, `remove`,
  slicing assignment, assigning the container itself, or passing it (or a
  prefix place) as a `mut` argument to a function that may do any of these
  is refused. Reading the length is allowed, since it can't change.
- **No retain while written.** Taking the whole container (copying `xs`
  into a variable, passing `xs` by value) in one child while another writes
  `xs[k]` is refused already by the prefix rule above: `xs` overlaps
  `xs[k]`. This is what keeps the count at one through the scope.
- **Maps and strings:** writing a map inserts or rehashes, and a `str` is
  immutable, so any write to a map in one child conflicts with every use of
  that map in another; there are no disjoint-key writes here.
- **Conservative.** When uniqueness, the indexes or the absence of resizing
  can't be proven, the program is refused, with help to give each child its
  own result and combine them after the scope.
- **Future CPU parallelism (C6).** Disjoint element writes on one thread
  only release the old elements' counts on that thread. On several threads
  two old elements may share a value whose count isn't atomic, so C6
  accepts disjoint writes only for elements of plain types or of types
  marked shared, and otherwise defers the releases of replaced elements to
  the join, where they run on the owning thread. C6 can't relax the rules
  above, only add to them.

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
- **`CommitUnknown` is never masked.** An unknown outcome of a write
  (section 8.2) outranks every other error at every enclosing scope:
  - a scope in which any child, at any depth, observed `CommitUnknown`
    fails with `CommitUnknown`, whatever else happened: a lower-index
    sibling's error, `Timeout`, `BudgetExceeded`, or the scope itself being
    cancelled by an enclosing scope or a request deadline;
  - if several were observed, the scope reports the one with the lowest
    source index, and the runtime logs every other one at error level
    (statement's source line, database name, request id) before the scope
    returns, so none is lost;
  - a scope's error type includes `CommitUnknown` whenever any child's does,
    and `timeout` keeps it in `T fails E | Timeout` rather than replacing
    it;
  - at a root task (`main`, a request handler) a `CommitUnknown` that the
    program doesn't handle is logged at error level before the task ends,
    including when the request was cancelled because the client left.
- **What is guaranteed:**
  - *Deterministic positions.* A scope's results are in source or input
    order, whatever finishes first.
  - *Same-seed reproducibility.* Under the deterministic scheduler
    (section 10), with the same seed and the same simulated environment
    (I/O, timers, database), a scope gives the same values or the same error
    every run.
  - *Schedule-independent values* only when the children's own effects are
    schedule-independent. Ordered results don't make values deterministic:
    two children that write and then read the same database row can each
    see the other's write or not, depending on which ran first, and their
    results differ across schedules though their positions don't. The same
    holds for any shared external state (files, the clock, a server).
  - *Schedule-independent errors* only for a scope in which exactly one
    child can fail on the given inputs (and, by the rule above, whenever a
    `CommitUnknown` is observed it is reported).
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

#### 5.4 Cleanup after a scope exits

A scope completes only when its children's cleanup is complete or has been
handed to the runtime; user code never runs after its scope has returned.

- **Who owns pending cleanup.** Cleanup that waits (closing a socket,
  `ROLLBACK`, waiting for a `CancelRequest` answer) runs in the cancelled
  task, under the cleanup allowance (default 1 s, a std.task setting, at
  least 10 ms and at most 30 s). If it hasn't finished when the allowance
  ends, the resource itself, not the task, moves to the worker's
  **background close list**, and the task finishes. The list is owned by the
  worker's scheduler, holds only runtime-owned resources (sockets, database
  connections, foreign handles with a declared close function), and never
  calls user code.
- **Bounded.** Each entry has a hard limit (default 5 s): a socket is
  aborted (closed with an immediate reset), a database connection is closed
  by closing its socket (the server rolls back an open transaction on
  disconnect), a foreign handle's close function is called once. The list
  holds at most 256 entries per worker (a std.task setting); while it is
  full, the worker admits no new request (503 with `Retry-After`, section 7)
  and admission inside requests waits.
- **Accounting.** A pending cleanup's memory and its resource stay charged
  to the request's budget until the allowance ends; on moving to the list
  they are charged to the **worker budget** (section 6) until closed, so a
  finished request leaves nothing uncounted. `fastc explain resources` and
  the debug log report background closes.
- **Blocking foreign calls (C5).** A blocking call can't be interrupted.
  When the task that waits on it is cancelled, the task stops waiting and
  unwinds; the scope doesn't wait for the call. The call finishes on its
  pool thread; its result is dropped by the runtime on the owning thread;
  values moved into the call (section 8.3) are released there too; buffers
  the bridge copied are freed with the call. Until it returns, its thread
  stays occupied and counts against the C5 pool, and its memory counts
  against the worker budget; a debug build logs calls abandoned longer than
  the allowance.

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
  `max_in_flight` requests (section 7). Request budgets are drawn from the
  **worker budget** (below), so the per-request numbers are ceilings, not
  allocations.
- **Runnable permits versus allocated tasks.** A budget counts two things
  for tasks: *runnable permits*, held only by tasks that can run (not
  suspended at a join), and *allocated tasks and frames*, every live task
  and frame including parents waiting at a join. Limits apply to both: a
  joining parent gives up its permit (lent to its first child) but keeps its
  frame.
- **Drawing, not multiplying.** A scope's children are admitted only while
  the budget has room. `limit n` is the most the scope *asks* for; the
  budget decides how many run. So `parallel for c in customers limit 100 {
  parallel for o in c.orders limit 100 { … } }` runs at most the request's
  256 live tasks in total, however the two limits multiply.
- **No admission deadlock: chain reserves.** Lending task permits isn't
  enough for frame memory: a joining parent's frame still holds its live
  values. With 100 bytes of frames, two parents of 40 bytes each, each
  waiting for a 20-byte child, neither child fits in the 20 bytes left and
  neither parent can finish; every ancestor chain fits alone, yet nothing
  moves. Admission therefore reserves progress up front:
  - Every function has a static **chain reserve**: its own frame bytes plus
    the largest chain reserve among the first children of the scopes it can
    reach, one child per scope, along one path (the maximum over paths, not
    the sum). It comes from compile-time frame sizes and the call graph; a
    cycle through a scope is bounded by the depth limit, and `fastc explain
    resources` prints each reserve.
  - A task is **admitted only by reserving its whole chain reserve** from
    its budget at once, in one step; it never acquires frame bytes
    piecemeal. A parent's reserve therefore already contains the bytes for
    the first child of each scope it opens, and the first child of a scope
    runs on that part of its parent's reservation (as it runs on its lent
    permit).
  - Further children of a scope (the second line of `parallel`, the next
    elements of `parallel for`) are *extra*: each reserves its own chain
    reserve from the budget, waiting (back-pressure) until it fits.
  - **Invariant:** every admitted task holds enough reserved bytes and one
    permit for a single chain of descendants down to a leaf. **Progress:**
    by induction on the height of the task tree, an admitted task either
    can run, or is at a join whose first child was admitted from its own
    reservation; so the tree of admitted tasks always contains a runnable
    leaf, and every leaf finishes (or suspends on I/O or a timer that
    completes or is cancelled by a deadline), returning its reservation.
    Waiting for extra children never blocks a reserved chain, so waits
    can't form a cycle. In the example, the first parent is admitted with
    40 + 20 = 60 bytes; the second needs 60 and waits *before it starts*
    rather than after.
  - **When progress is impossible** (a root's chain reserve exceeds its
    budget, or nesting passes the depth limit), admission fails at once with
    `BudgetExceeded`; it never waits for something that can't happen. A
    scope's static proof (section 3, *Admission in the type*) covers exactly
    this case.
- **When a budget is full:**
  - *Back-pressure* (default): admission suspends the asking scope until a
    permit or frame bytes are free. Children of one scope are admitted in
    source or input order, first come first served.
  - *Error* when waiting can't help: if a chain reserve exceeds the
    budget, or nesting passes the depth limit (default 16), the scope fails
    at once with `std.task.BudgetExceeded(kind:, limit:)`, where `kind` is
    `tasks`, `frames`, `io`, `connections`, `queue`, `depth` or `worker`.
  - A request that can't be admitted at all gets 503 with `Retry-After`
    (section 7).
- **Worker budget.** Per-request ceilings alone would let 1,024 requests ×
  1 MiB promise 1 GiB of frames per worker, and four workers 4 GiB. Each
  worker therefore also has one aggregate budget that every request budget
  and the background close list (section 5.4) draw from:
  - `max_worker_frame_bytes` (default 64 MiB) and `max_worker_tasks`
    (default 16,384 allocated tasks; runnable permits default to the same),
    std.http options, with std.task settings for programs that aren't
    servers;
  - a request is admitted only when its root's chain reserve fits in the
    worker budget; otherwise its connection gets 503 with `Retry-After` at
    once, before any handler code runs;
  - inside an admitted request, extra children wait while the worker budget
    is full (back-pressure); its reserved chain is already counted, so it
    always makes progress and a busy worker never fails an admitted request
    with `BudgetExceeded` unless that request's own chain can't fit;
  - the worker budget is what bounds a worker's memory for tasks; the
    per-request options only stop one request from taking all of it.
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
  request tasks (default 1024, a std.http option), and only while their
  chain reserves fit in the worker budget (section 6) and the background
  close list isn't full (section 5.4); otherwise the next connection gets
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
| `COMMIT` sent, outcome unknown (connection lost or cancelled in flight) | Nothing is retried | `CommitUnknown` (ADR 0084), which takes precedence over `Cancelled` for that child and over every other error at every enclosing scope (section 5.1) | discarded |
| A write outside a transaction (autocommit) sent, answer lost (connection lost, or `CancelRequest` raced with completion and the answer can't be read) | Nothing is retried | `CommitUnknown`, as above; a statement the checker's SQL shape analysis (ADR 0083) knows to be read-only gets `Cancelled` instead | discarded |

- **Reusing a connection after cancellation.** A connection goes back to
  its pool only when the server has confirmed its state: after the
  cancelled statement's error or completion, the client reads to the next
  `ReadyForQuery`, and that message's status is idle (`I`). Status `T` (in a
  transaction) or `E` (failed transaction) gets a `ROLLBACK`, and the
  connection is returned only on a following `ReadyForQuery` with status
  `I`. A protocol error, a lost connection, a `CommitUnknown`, or no
  `ReadyForQuery` within the cleanup allowance means the connection is
  discarded (closed and replaced), never returned. A connection with a
  pending `CancelRequest` is never handed to another task before this
  check, so a late cancellation can't hit the next task's statement.
- **Never retried automatically.** No layer of the runtime or std retries a
  statement or transaction whose outcome is unknown. A program may retry a
  write after `CommitUnknown` only with an idempotency key, so a second
  attempt can't apply the write twice. The hook is an idempotency key on
  `transaction` blocks, to be specified in ADR 0084 with PG3 (a revision
  there, as ADR 0084's error table already anticipates for `CommitUnknown`);
  until it ships, `CommitUnknown` reaches the program and the guide's recipe
  shows the manual pattern (a key column with a unique constraint, checked
  on retry).
- **No suspension inside a `transaction` block.** A block holds its
  connection's owner token until it ends, so while its task waited every
  other task on that connection would fail with `InTransaction`. The checker
  refuses a call inside a block that may suspend (one that can reach
  std.time's `sleep`, by `crate::suspension`'s lowering), as ADR 0083's
  `transaction.suspends` (`err_sql_transaction_suspends.fc`).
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
Cancelling a task waiting on a blocking call follows section 5.4: the call
runs to its end on its thread, the runtime drops its result and releases
what was moved into it, and its thread counts against the pool until then.

### 9. std.task

A new experimental std module holding what isn't syntax: `Cancelled`,
`Timeout`, `BudgetExceeded`, `yield_now()`, `in_task() -> bool` for
libraries that choose between blocking and suspending, and the settings for
`main`'s budget, the worker budget of programs that aren't servers, the
cleanup allowance and the background close list. std.time's `sleep` and
std.http's server options (`max_in_flight`, `max_tasks_per_request`,
`max_frame_bytes_per_request`, `max_worker_frame_bytes`,
`max_worker_tasks`) change as described; no other std API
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
- **Admission and `CommitUnknown` regressions.** Fixed fixtures, run under
  the 200 seeds and in exhaustive mode where small enough:
  - sibling frame admission (section 6's 100-byte example and wider
    variants) completes, with the second parent waiting before it starts;
  - a chain larger than its budget fails with `BudgetExceeded` at once and
    never hangs; a worker at its cap answers 503 while admitted requests
    finish;
  - `CommitUnknown` in one child with a lower-index sibling failing, under
    an expiring `timeout`, under an enclosing scope's cancellation, under a
    client disconnect, and for an autocommit write: every case reports
    `CommitUnknown` (or logs it at a root), and multiple unknowns log all
    but the reported one;
  - a cancelled connection returns to its pool only after `ReadyForQuery`
    with status `I`; a late `CancelRequest` never reaches the next task's
    statement;
  - disjoint writes to a shared array: the copy happens before the fork,
    resizing in a child is refused, and the result matches the sequential
    program;
  - background closes stay bounded under a server that never answers, and
    their memory is charged to the worker budget;
  - **(C2)** the chain reserve reserves allocated-task slots as well as
    frame bytes, and progress holds across every bounded resource (tasks,
    frames, pending I/O, connections, queues): a fixture where siblings
    contend for task slots, not only frame bytes, completes, with the
    later sibling waiting before it starts;
  - **(C4)** a connection whose statement was cancelled is reused only
    after the `CancelRequest` has settled: the cancelled statement's own
    response (`ErrorResponse` with SQLSTATE 57014, or its completion) has
    been read, then `ReadyForQuery` with status `I`. A bare idle
    `ReadyForQuery` is not proof against a late cancel reaching the next
    statement; without the settled response the connection is discarded.
    Test: a cancel that arrives late never cancels a later statement on a
    reused connection.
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
| C2 | Scheduler with `epoll` and timers; std.net and std.http suspend; request tasks; budgets, chain reserves and the worker budget (section 6); background closes (section 5.4); `max_in_flight` and 503; request deadlines and client-disconnect cancellation | Non-suspending HTTP throughput within 2% of v0.2.7; idle CPU effectively zero; suspended-task cancellation under 1 ms p99; with a handler sleeping 100 ms, 4 workers serve about `max_in_flight` × 4 requests at once; memory per suspended request reported; no unbounded queue; section 10's admission regressions pass |
| C4 | PostgreSQL statements and pool waits suspend; section 8.2's state table; `CancelRequest` on deadline and disconnect (ADR 0087 CC1, CC2); pools versus exclusive connections in the checker | Every row of section 8.2 tested with fault injection; `CommitUnknown` never masked (section 10's regressions); connections reused only after `ReadyForQuery` idle; zero leaked connections after 10,000 cancellations; ADR 0087's CC1 and CC2 acceptance |
| C3 | `parallel`, `parallel for … limit`, `timeout`, `deadline`; std.task; section 4's checks; section 5's failure selection and deadline semantics | A golden for every refusal and warning in section 4; 200-seed runs reproducible per seed and within the permitted results; exhaustive exploration of the small fixtures; guide topic and recipes checked by `embedded_examples` |
| C5 | `blocking` foreign calls on a bounded thread pool with section 8.3's verified transfer | A blocking call in a request doesn't stall other requests; every refused transfer has a golden; pool bounds enforced and reported; zero atomic counts |
| C6 | CPU parallelism in one process: shared marking at the boundary, atomic counts only for marked values | TSan clean; determinism at 1, 2 and N threads; a parallel kernel beats single-threaded C with its %CPU shown; decrement overhead under 3% (roadmap phase 5) |
| C7 | Promotion toward Preview | Contract gate 7: sanitizers, races, fault injection, stress runs, deterministic scheduler and differential tests in the release gate; every target of section 11 met and recorded; task memory, idle CPU, throughput, tail latency and synchronous overhead measured against matched Rust (tokio) and Go programs |

C1 is a compiler change with no new syntax and is checkable on its own. C2
and C4 deliver ADR 0087's non-blocking database calls, inside request
tasks, before any new syntax exists; C3 then exposes the validated model.

[ADR 0117](0117-std-par.md) (accepted for P0–P2 on 2026-12-19; P0 and
P1 implemented, experimental) designs `std.par`'s fork-join pool. Its
open question 3, that C6 reuse that pool rather than build a second one,
is decided by default pending the owner: there is one pool. A `par` call
inside a request task is not a suspension point and runs on the calling
worker (its question 4, decided by the owner). The slices above
otherwise stand as written.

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
- **Lending frame memory or acquiring it piecemeal.** A joining parent's
  frame is still live, and piecemeal admission lets siblings deadlock
  (section 6's example); chain reserves taken whole at admission don't.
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

## Revision 2 (2026-12-15): final review

The owner accepted the direction, the syntax and Revision 1, asked for
these corrections, and accepted the ADR once they were made in the body
above:

1. **Frame admission across siblings (section 6).** Lending permits doesn't
   stop sibling scopes deadlocking on frame memory. Admission now reserves a
   task's whole static chain reserve at once; the first child of each scope
   runs on its parent's reservation, extra children wait for their own.
   The invariant and a progress proof are stated; when progress is
   impossible admission fails with `BudgetExceeded` at once.
2. **Worker budgets (section 6, section 7).** An aggregate worker budget
   (`max_worker_frame_bytes`, default 64 MiB; `max_worker_tasks`, default
   16,384) bounds every request and background close together; runnable
   permits are distinguished from allocated tasks and frames; a full worker
   answers 503 before running a handler, and admitted requests keep their
   reserved chain.
3. **`CommitUnknown` never masked (sections 5.1, 8.2, 10).** It outranks
   every other error at every enclosing scope, including `Timeout`,
   cancellation and sibling errors; extra unknowns are logged; autocommit
   writes are covered; a cancelled connection is reused only after
   `ReadyForQuery` with status idle; regression tests listed.
4. **`BudgetExceeded` in the type (section 3).** Part of every scope's
   error type unless the checker proves admission can't fail against the
   minimum budget; invalid `limit` values and already-expired deadlines are
   defined.
5. **Schedule independence (section 5.1).** Positions are deterministic and
   same-seed runs reproduce; values are schedule-independent only when the
   children's effects are.
6. **Disjoint places in shared storage (section 4.1).** Written containers
   are made unique before the fork, children can't resize or retain them,
   maps have no disjoint writes, unproven cases are refused, and C6 may only
   add rules.
7. **Cleanup after exit (section 5.4).** Pending cleanup runs under the
   allowance, then moves to a bounded, runtime-owned background close list
   charged to the worker budget; cancelled blocking calls finish on their
   thread with their result dropped and their resources released by the
   runtime.

No syntax was added and the scope of the ADR didn't grow.

## C1 implementation record (2026-12-15)

Slice C1 is implemented, with no new syntax. What was built:

- **Classification** (`crates/check/src/suspension.rs`). A function is
  Resumable when it reaches std.time's `sleep` (its shim
  `fastc_time_sleep`, the one suspension point C1 has) through direct calls.
  Function values are already plain calls after defunctionalization, so
  they are followed too. `sync fn` contracts are seeded with the same
  suspension point, so a `sync fn` is refused exactly when it would be
  lowered as Resumable; the refusal names the calls.
- **Lowering** (`crates/emit_c/src/frame.rs`, `frame_c.rs`). The ordinary
  emitter writes the body; each call to a Resumable function and each sleep
  becomes a resume point. A second pass moves every local of a block that
  contains a resume point, and every parameter, into the frame, and turns
  returns into stores. Loops, early returns, `?`, `match`, `catch`, calls
  nested in expressions, recursion, regions and owned blocks all go
  through the ordinary emitter unchanged. Each function gets a frame, a
  step function, start, take and free helpers, and a direct entry with its
  ordinary signature for callers that can't suspend (direct code, C
  callbacks, `main`'s entry), which runs it as a task to its end.
- **Cancellation.** At each resume point a cancelled task unwinds with the
  releases a `return` there would make (pending temporaries, every scope,
  borrows, regions), frees the owned blocks the linear check says are
  still held there (ADR 0067 O6), frees a block made for a call whose
  later argument is running (owned by nothing until the call; amended
  2026-12-23), and closes the std.json scratch arrays the function
  opened. A callee cancelled before its first step frees the blocks
  handed to it.
- **Runtime** (`runtime/include/fastc/task.h`). One root task per thread;
  frames from a size-class free list (release builds); the run loop sleeps
  until the timer when the root waits; debug builds check every run loop
  gives back every frame it took. Included only by programs with a
  Resumable function.
- **Tools.** `fastc explain resources` gives each Resumable function's
  execution class, the call chain and its frame's bytes (the C compiler's
  `sizeof`, from a probe that runs none of the program), and marks the
  releases that run only on cancellation. The research flag
  `FASTC_FORCE_RESUMABLE=1|yield` lowers every function, `yield` also
  suspending once at every call; debug builds read `FASTC_CANCEL_AT=N` and
  `FASTC_CANCEL_SITE=N` to cancel the root task for the tests.

Validation, on Linux x86-64 with GCC 13 and Clang 18:

| C1 gate (section *Slices*) | Result |
| --- | --- |
| Golden suite identical under forced lowering, GCC and Clang, ASan and UBSan | `FASTC_FORCE_RESUMABLE=yield`: all 170 golden programs that run (the other 128 goldens are compile errors) print exactly their expected output with GCC and with Clang, in debug (ASan, UBSan, leak tracker, `-Wall -Wextra -Werror`) and release (`-O3`) builds (`crates/cli/tests/resumable.rs`) |
| Cancellation at every suspension point of every fixture cleans up once | every golden, with every call a resume point, and the two programs that sleep as shipped: cancelled once at each of the 5,529 resume-point sites they reach (172 programs; `decoded_arrays`' 252 in an explicitly run test, as they take 15 minutes), each run exiting cleanly under ASan, UBSan, the leak tracker and the frame count, with GCC and Clang; the run found and fixed three leaks (std.json's scratch stack, owned blocks held at a call, blocks handed to a callee cancelled before it starts) |
| Hello World 22,568 bytes; HTTP server sizes unchanged | Hello World 22,568 bytes before and after; `todo_server` 230,312 bytes before and after; the generated C of every golden that doesn't sleep is byte-identical to the compiler before C1 |
| Minimal frame under 256 bytes | a function that only sleeps: 24 bytes; `main` calling it: 16 bytes |

Limits carried to later slices, none of them visible in C1 because one root
task runs at a time: the region allocator (O5) and std.json's scratch stack
are per thread, not per task, so C2 must give each task its own or forbid a
suspension inside them; a sleeping function called from C (a std.http
handler) still blocks its worker, as section 8.1 expects until C2; an
`__into` writer is not generated for a Resumable function; the experimental
split translation units keep the direct lowering.

## C2 implementation record, first part (2026-12-17)

This historical record describes request tasks at `claude/c2-http` 52a0155c, with
no new syntax and no public API. Not yet the whole of slice C2: the parts
built and measured are below, and the rest is listed at the end.

- **One server loop.** std.http's existing loop (`run_server` in
  `std/http.fc`) is the scheduler's poller, as section 7 says; there is no
  second HTTP stack in std.http. The engineering branch's C exchange
  (`runtime/include/fastc/task_http_*.h`, `scripts/test-generated-scheduler.sh`)
  is not used by it and stays internal research.
- **Request tasks.** std.http calls a handler through std-internal builtins
  (`task_call`, `task_resume`, `task_cancel`, `task_due`, `task_wait_us`,
  `task_last`, `task_count`; `crates/check/src/task_builtins.rs`, lowered
  by `crates/emit_c/src/task_call.rs`). A handler that can't suspend is
  called directly, as before. One that can is started on a stack task
  record and stepped at once; if it finishes, that was the whole cost. If
  it suspends, it moves into a bounded per-worker table (`FC_TASK_MAX`,
  1,024; std.http's `max_in_flight` option sets a lower limit), takes a
  reference to each argument (generated `__reparam`), and its connection
  reads nothing more until it is answered, so answers keep their order.
  A call through a function value calls the variant's function directly
  as the task (`crates/check/src/task_dispatch.rs`), with no frame for the
  dispatch, when the variant is one call whose arguments call nothing;
  otherwise the whole dispatch is the task. A lambda passed straight to
  `serve` that does more than that is lifted into a function of its own
  (`crates/check/src/specialize.rs`) rather than inlined into the server
  loop, so a sleep in, say, `r => text(200, slow(r))` parks the request
  and never stops the loop.
- **Refused waits.** Where seccomp or an LSM refuses `epoll_pwait2` (EPERM or
  EACCES, as container profiles may), a worker falls back to
  `epoll_wait` as it does when the kernel lacks it (ENOSYS).
- **Per task:** its cancellation flag, its timer (on the
  `task_timers.h` heap), the region allocator (O5) and std.log's request
  context are swapped in while it runs. std.json's scratch stack is
  balanced at every suspension point (no decoder suspends), so it stays
  per thread.
- **Timers.** The loop's wait ends when the earliest task timer is due,
  to the microsecond (`epoll_pwait2` where the kernel has it, through an
  internal hook in `std/net.c`; otherwise rounded up to milliseconds).
- **Admission.** With the table full, a request is answered 503 with
  `retry-after: 1` at once; nothing is queued.
- **Cancellation.** A client that closes or half-closes its connection
  cancels its waiting handler, which unwinds as in C1 (each release once);
  a handler past the request deadline (`request_ms`, 30 s) is cancelled
  and its connection closed. A run whose frame unwinds cancels the tasks
  it parked.
- **Nothing suspends, nothing linked.** A program with no function that
  can suspend gets constants for the builtins and no task runtime.

Measured on Linux x86-64 (4 vCPUs of a cloud VM, GCC 13), 2026-12-17. The
throughput run is `bench/http/results-cloud-4cpu-c2.md`, made at a7de0cd,
before the dispatch rewrite and the borrowed first step, which only take
work away from a request:

| C2 target | Result |
| --- | --- |
| `/sleep` (100 ms) at 128 connections, 2 workers: at least Fiber v3's throughput, p99 ≤ 106 ms | fastc 1,270 req/s, p99 102.735 ms; Fiber 1,267, p99 102.687; axum 1,259, p99 103.638 (`bench/http/run.sh`, 10 s; one thread: fastc 1,258 p99 103.100, Fiber 1,256 p99 103.530). The ceiling is 1,280 |
| Every endpoint against Fiber | fastc ahead in requests per second on every endpoint in both layouts, one 10 s run each (`bench/http/run.sh` with `LAYOUTS="1 thread\|0\|1\|2-3;2 threads\|0-1\|2\|2-3"`) |
| Non-suspending handlers within 2% | Not confirmed. Wall-clock runs on this VM vary by about 20% between runs, in both directions. Counted with callgrind instead, std.http's per-request work in the bench app (whose handler is a task, as it has a `/sleep` route) is 16,240 user-space instructions for `/plaintext` against 15,724 on the compiler before C2 (+3.3%), `/json` 17,585 against 17,041 (+3.2%); kernel time is not counted. A server with no handler that suspends doesn't use tasks |
| Idle CPU effectively zero | 0.00 s of CPU over 5 idle seconds after a burst |
| Cancellation of a suspended request under 1 ms p99 | client half-close to server close, 1,000 samples with 64 other connections sleeping: p50 0.148 ms, p99 0.373 ms, max 1.384 ms |
| Memory per suspended request reported | 1,491 bytes per connection with a request suspended in `/sleep`, against 901 for a connection answered (fresh process, 1,000 connections) |
| 10,000 connections | 369 bytes per idle keep-alive connection, against 337 before (the three new fields of `Client`) |
| 4 workers serve about `max_in_flight` × 4 at once | 4,000 connections: 38,700 answers a second at 100 ms each, so about 3,870 at once, and 503s from workers that got more than 1,024 connections (the kernel spreads connections unevenly); 2,048 and 3,000 connections: 20,346 and 29,320 req/s, no 503 |
| No unbounded queue | the task table is fixed; a full table answers 503 (`crates/cli/tests/std_http_tasks.rs`) |
| Hello World | 22,568 bytes. `todo_server`, which never sleeps, is 245,424 bytes against 240,872 (the new loop code in std.http) |

Tests: `crates/cli/tests/std_http_tasks.rs` (handlers overlap; a client
going away cancels its handler with nothing leaked under ASan, UBSan and
the leak tracker; 503 when full); the goldens; and
`crates/cli/tests/resumable.rs`, whose forced-lowering cancellation sweep
covers std.http's loop and found that a run unwinding left its parked
tasks.

Open at 52a0155c: budgets, chain reserves and the worker budget (section
6); background closes (section 5.4); `max_in_flight` and the request
budgets as std.http options; the fairness counter (section 7); section 10's
admission regressions; std.net and std.http I/O suspending inside a
handler (only `sleep` suspends); an answer (rather than a closed
connection) when a handler passes the deadline; and a concurrency gate on
a quieter machine for the 2% target. A half-closed client cancels its
handler, as it can't be told from one that has gone.

## C2 engineering integration (2026-12-17)

The engineering branch adopted 52a0155c in 5431129d. The existing Fastc
server loop owns request tasks. The C listener remains an independent
test fixture. Its shared-socket hints do not balance Linux workers with
separate listening queues. The first-part measurements above predate this
integration and cannot qualify it.

Both forms of `serve`, `serve_count`, `serve_workers` and `serve_workers_on`
accept the following optional trailing arguments. Validation runs before
the server loop or worker supervisor starts.

| Argument | Default | Meaning |
|---|---:|---|
| `max_in_flight` | 1024 | Per-worker request slots, 1 through 1024 |
| `handler_timeout_ms` | 30000 | Positive cooperative timeout in milliseconds |
| `max_frame_bytes_per_request` | 1048576 | Positive byte ceiling for a resumable call chain |
| `max_worker_frame_bytes` | 67108864 | Positive aggregate byte ceiling for those reservations |

The compiler records child frame starts as it emits them. It computes
the rounded C frame sizes in leaf-first order at program startup and
keeps one bound per resumable handler. Sibling calls reuse the same
reservation. An unbounded recursive chain or an over-budget request
gets 503 with `Retry-After: 1` before the handler runs. A direct handler
needs no task. Each started task checks its live frame charges against
its reservation until completion or cancellation. These are bounds on
generated heap frames, excluding native stacks, allocator caches, socket
buffers, user allocations and foreign code. Each request has one root.
Nested parallel scopes and their separate task budgets are still open.

At admission each handler gets its own monotonic timestamp, independent
of earlier handlers in the same poll batch. The worker arms one timer
for the earlier of the next sleep and the original handler deadline.
The worker checks the clock again before resuming a parked handler.
A tie cancels the handler. Neither repeated sleeps nor later pipelined
input renews that deadline. A timeout attempts a 504, discards
later requests on that connection and closes after flushing. Running
code remains cooperative and completed effects are not rolled back.
The 30 s bound on receiving a whole request is independent. Poll failure
unwinds the worker's parked requests. A finite server counts each parked
request against its remaining replies and gives the slot back on cancellation.

Each loop turn processes up to 64 ready timers and up to 64 accepts per
listener event (one on a shared socket). If a handler is already parked
when the worker polls, the kernel returns at most 64 readiness events
before the next timer check. The kernel retains the remaining readiness.
A poll that starts with no parked handlers keeps the usual 1,024-event
limit, even if a handler parks later in that batch. These are event
counts, not a limit on time in a running handler. A due timer keeps
the next poll nonblocking. The optional 100 µs spin also stops at the next timer.
An interrupted [network wait](0044-std-net.md) retries within its original
time budget. The OS can still deliver a wakeup late. Sockets and timers
get turns under load. Running code does not yield at arbitrary loop
back-edges. Background closes, suspending I/O inside handlers and the
controlled performance gate remain open.

### Input while a request is suspended

A Linux worker defers new pipeline input when it encounters a readable
socket with a parked task and no outstanding response bytes. The private
watch keeps `EPOLLRDHUP` active without repeated read notifications.
The worker still cancels on a disconnect. Closing a connection with
unread input may give the client a TCP reset. When a timeout or
`Connection: close` ends a suspended request with reads disabled, the
worker makes one nonblocking read of up to 64 KiB to discard queued
bytes. It never waits for the remaining body or runs the next handler.
More input than that read consumes, or data arriving later, can still
cause a reset. A handler returning to keep-alive restores the usual
read and write interests as needed.
Sockets without later input need no extra registration. The kqueue
path continues buffering input. This is transport backpressure only.
General I/O suspension inside a handler remains open.

The [live server regression](../../crates/cli/tests/std_http_tasks/backpressure.rs)
checks the kernel watch, a fragmented POST in order, overload rejection,
and recovery after a disconnect with one available task slot. Two
deadline cases require a single complete 504 and a clean close with a
small partial or complete POST already queued. The handler entry log
must show that neither queued POST ran.

### Cancellation evidence on the engineering branch

The Linux [disconnect stress test](../../crates/cli/tests/std_http_tasks/cancel.rs)
reuses the real Fastc server fixture. It verifies admission, overload,
clean EOF and capacity recovery for 10,000 cancellations per profile
with 64 other requests parked. It records half-close latency and
observes worker CPU ticks after the burst. See the
[procedure and limitations](../nightly-qualification.md#http-cancellation-stress).
The historical measurements above apply only to their original build.
The controlled C2 latency target and C4 database checks remain separate.
