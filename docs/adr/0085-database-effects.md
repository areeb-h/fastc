# ADR 0085: Database effects: inferred, then used for read-only, retry and routing

- **Status:** Proposed 2026-12-14. Nothing is implemented.
- **Date:** 2026-12-14
- **Builds on:**
  - ADR 0083 (the Native Data IR, whose statements carry `read`, `write`,
    `schema` or `unknown`);
  - ADR 0067 (the checker's summaries per function, already used to prove
    pipeline stages pure for RI1);
  - ADR 0084 (PostgreSQL errors).

## Context

A function's signature says what it takes, returns and fails with. It
doesn't say what it does to a database, or to the world.

Three of ADR 0083's and 0084's rules need that to be known:

- a `transaction read` must not call something that writes;
- a retried transaction must not repeat something outside the database;
- a read could go to a replica only if it is known to only read.

The owner asked for this without new syntax on ordinary functions.

## Decision

### 1. Effects, inferred per function

The checker computes a summary for every function, from its body and
what it calls, over the call graph, to a fixed point for recursion. The
effects are:

| Effect | Comes from |
| --- | --- |
| `db.read(D)` | A statement on database `D` whose effect is `read` |
| `db.write(D)` | `write` or `schema` statements; the key operations other than `get` and `require` |
| `db.unknown(D)` | `trusted` text, or `exec` |
| `io.net` | std.net, std.http clients, the PostgreSQL driver outside the transaction's own connection |
| `io.fs` | std.fs |
| `io.process` | std.process (spawning, exiting) |
| `io.log` | std.log and `print`/`eprint`: output that may repeat harmlessly |
| `time`, `random` | clocks and entropy |
| `foreign` | any `extern` call not marked in std as one of the above |
| `unknown` | calling a function value whose effects aren't known |

- **Conservative.** A function value's effects are unknown unless every
  value that can reach it is known. ADR 0067's facts give that for
  locals, and std's higher-order functions pass their arguments' effects
  through. A stored procedure or server function called from SQL makes
  the statement's effect `write` unless the catalogue (ADR 0084) marks
  it `IMMUTABLE` or `STABLE`.
- **No syntax.** Effects are never written on ordinary functions.
  `fastc explain effects FILE [--json]` prints each function's summary
  and, for each effect, the call chain that causes it.
- **Interfaces and exports.** A summary is part of a module's checked
  interface, so a change of effects in a dependency is visible in its
  API diff (`docs/api-baseline.json`).

### 2. Uses

**Read-only transactions.** In `transaction read db as tx { … }`, any
call whose summary includes `db.write` or `db.unknown` on `tx`'s
database is refused when compiling, naming the call chain. The engine
still enforces read-only at run time (ADR 0083 section 8), so this check
adds safety, not trust.

**Retry.**

```fastc
transaction serializable db as tx retry 3 {
    reserve(tx, order)?
    create_order(tx, order)?
}
```

- **The block is run again** on `SerializationFailure` or `Deadlock`,
  and nothing else, at most N more times. There is a randomized backoff
  between attempts, bounded by the request's deadline (ADR 0087).
- **It needs the body's effects to be safe to repeat.** The body may
  have:
  - database effects on `tx` only;
  - `io.log`;
  - `time` and `random`, which are re-evaluated per attempt.

  `io.net`, `io.fs`, `io.process`, `foreign`, `unknown`, and effects on
  any other connection or database are refused, naming the chain that
  causes them:

  ```text
  error: this transaction is retried, but `send_email` reaches the network
   --> orders.fc:14:9
  help: send it after the transaction, or through an outbox written in it
  ```
- **Values from outside are kept between attempts.** Bindings made before
  the block keep their values. Values made inside are made again.
- **`CommitUnknown` is never retried.** Neither is any other error. They
  pass on as usual.
- **`retry` is contextual after the block's head,** and allowed only
  with `serializable`, or with `transaction` on PostgreSQL, where
  `40P01` can occur.

**Routing (later).** A request whose handler's summary has only
`db.read(D)` may be routed to a replica of `D` (ADR 0084's later
replicas ADR). Read-your-writes needs care: a request that wrote within
its session must wait for the replica, using the server's LSN wait where
it exists. That is designed there.

### 3. What effects don't claim

- They describe what a function may do, not what it does on a given
  call. The analysis is conservative, so a function may be marked as
  writing on a path it never takes.
- They don't make server-side functions safe. Those are trusted
  according to the catalogue's volatility marks.
- `io.log` is treated as harmless to repeat. A retried transaction may
  log twice, and the guide says so.

## Rejected alternatives

- **Written effect annotations** (`fn f() effects db.write`). They are
  noise on most functions. Inference gives the same, and `explain
  effects` shows it.
- **Retrying in the driver,** or a retry helper around a closure. The
  checker can't prove a closure's body repeatable unless it is analysed
  as a block. This is that block.
- **Treating `foreign` as pure.** A C call can do anything.

## Slices and acceptance criteria

| Slice | What | Acceptance |
| --- | --- | --- |
| EF1 | Summaries for the effects above; `fastc explain effects` | Summaries for std and the recipes are reviewed; recursion and function values covered |
| EF2 | Read-only transactions refusing write chains | A write three calls deep is refused, naming the chain |
| EF3 | `retry`, with the effect rule and backoff | A body reaching std.http is refused; `40001` retried up to N times, tested with injected failures; `CommitUnknown` not retried |
| EF4 | API baseline records effects | A dependency gaining `io.net` shows in the API diff |
