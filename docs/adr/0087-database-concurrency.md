# ADR 0087: Database calls and concurrency

- **Status:** Accepted in direction 2026-12-14 (the owner's review);
  pipelining revised in *Revision 1*. These are requirements on the
  concurrency design, not that design. Nothing is implemented.
- **Date:** 2026-12-14
- **Builds on:**
  - the concurrency contract, gate 4: native readiness I/O, and a bounded
    bridge for blocking calls;
  - the research continuation emitter (`crates/emit_c/src/continuation.rs`:
    research only, not scheduled);
  - ADR 0048 (one process per core);
  - ADR 0083 and 0084.

## Context

**Today.** Each std.http worker runs one readiness loop, and a handler
is an ordinary function. A SQLite call blocks the loop while SQLite
works; ADR 0045 records this. For a local file that is usually short.

**With PostgreSQL** the call waits on a network round trip. While it
waits, a blocked worker serves nothing else. With one worker per core,
the requests waiting on the database at any moment are limited to the
number of workers.

The owner asked that database calls not block the worker, and that
programs not need `async` or `await`.

## Decision

### 1. Requirements on the scheduler

The concurrency design must give these before ADR 0084's PG3 is
qualified. Until then, PG1 and PG2 block, and that is measured and
documented.

1. **Database calls are suspension points.** A handler calling
   `db.one(…)` is suspended while the connection waits, and the worker
   runs other requests' frames. No `async`, no `await`, and no colored
   functions: suspension is the compiler's and runtime's business, as
   the continuation research explores.
2. **Bounded everywhere.** Each worker has fixed limits on:
   - the frames it holds (the number of requests in progress);
   - the pool connections it holds (ADR 0084's `max`);
   - the requests waiting for a connection.

   A full queue answers 503 at once, with `Retry-After`; it never waits
   without bound. Memory per suspended frame is reported by
   `fastc explain resources`.
3. **Deadlines.** Every request has one, from std.http's existing
   timeouts. Waiting for a connection and running a statement both count
   against it. When it passes, the statement is cancelled with the
   protocol's `CancelRequest` (ADR 0084) and fails with `Cancelled`.
4. **Cancellation when the client goes.** A closed client connection
   cancels its request's database work the same way.
5. **Transaction affinity.** A frame in a transaction keeps its pinned
   connection across suspensions. No other frame can use it, because
   the owner token is checked (ADR 0083 section 8).
6. **Fairness.** Frames resume in the order their I/O became ready, and
   no frame runs more than a bounded slice before the loop polls again.
   For CPU-heavy handlers that needs the yield points the concurrency
   design defines.
7. **Recovery.** A connection with a protocol error, or in an uncertain
   state after cancellation, is discarded and replaced in the
   background. Its frame gets the error, and others are unaffected.
8. **Across workers.** Pools are per worker. ADR 0084's `max_total` is
   checked when the server starts, against the number of workers.

### 2. What doesn't change

- **SQLite stays a direct call.** Suspending around a local file read
  costs more than it saves for short statements. DB0 measures this. If
  long SQLite statements need it, they move to the bounded blocking
  bridge (gate 4), not to suspension.
- **Handlers stay ordinary functions.** Code that is correct today stays
  correct, with the same results.

### 3. Pipelining: only when the program asks (revised)

Once database calls suspend, independent statements in one handler
could be sent together:

```fastc
user = find_user(db, id)?
orders = find_orders(db, id)?
```

This is only allowed where both of these are proven:

- the second doesn't depend on the first's result, which ADR 0067's
  facts can show;
- reordering can't be observed, which ADR 0085's effects can show:
  - both statements only read;
  - neither is in a transaction;
  - they use the same database.

Whether this is worth doing, and whether an explicit form is still
needed, is decided after ADR 0084's PG4 measures pipelining. No program
changes meaning either way.

## Rejected alternatives

- **`async` and `await`.** They split every library in two and make
  every caller of a database function change. Fastc's continuation
  research aims to avoid that.
- **A thread per request.** That needs memory per thread and a shared
  heap, against ADR 0048's process-per-core design.
- **Unbounded waiting for connections.** It hides overload until memory
  runs out.

## Slices and acceptance criteria

| Slice | What | Acceptance |
| --- | --- | --- |
| CC0 | The concurrency design's ADR, meeting section 1: [ADR 0107](0107-structured-concurrency.md), accepted 2026-12-15 (its section 8.2 and slice C4 deliver CC1 and CC2) | Done: accepted 2026-12-15 |
| CC1 | PostgreSQL calls suspend; bounded frames and queues; 503 when full | With 4 workers and 100 ms queries, throughput scales with frames, not workers; memory per frame reported |
| CC2 | Deadlines and client-disconnect cancellation reach `CancelRequest` | Cancellation latency measured; no leaked connection after 10,000 cancellations |
| CC3 | Pipelining of independent reads, if PG4's numbers justify it | Results identical to sequential runs on every test; latency measured |

## Revision 1 (2026-12-14, after the owner's review)

Section 3 is withdrawn as written. Sending two independent reads together
is **not** equivalent to sending them one after the other, even with
no writes of the program's own:

- **Another session's write can commit between them.** Sequential
  reads see it in the second read, and pipelined ones may not.
- **A volatile function** (`now()`, `random()`, a sequence) is evaluated
  at a different moment.
- **Errors arrive in a different order.** The second read's failure can
  be reported while the first is still being processed.

So the compiler never pipelines on its own. Pipelining happens only:

- inside the runtime, where the order can't be observed (ADR 0084
  section 3: `Bind` with `Execute`, `insert` with `RETURNING`);
- where the program asks for it, in a form designed after ADR 0084's PG4
  measures the gain. Until then, statements run one at a time, in the
  order written.

The explicit form must:

- state that its statements may see different snapshots, unless it
  runs inside a `transaction read`, which gives one snapshot;
- require ADR 0085's *no external mutation* property of every
  statement;
- report errors in the order written.

CC3 changes to: the explicit form, if PG4's numbers justify it, with
results identical to sequential runs inside `transaction read`.
