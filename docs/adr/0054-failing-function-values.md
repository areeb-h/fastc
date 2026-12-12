# ADR 0054 — Failing function values

- **Status:** Proposed 2026-12-12.
- **Date:** 2026-12-12
- **Builds on:** ADR 0008 (function values, point 7 deferred this),
  ADR 0040 (explicit `fail`), ADR 0046 (`std.http`).

## Context

A function that can fail can't be a value (ADR 0008, point 7). That
didn't stop error handling at a boundary: a handler declared
`-> Response fails SqlError` uses `?` throughout, and one `catch` where
requests enter turns every error into a response.
`examples/applications/todo_server.fc` now works that way.

What it stops is passing a failing function somewhere: a route table of
handlers, a retry helper, a callback that reads a file. Each needs a
non-failing wrapper that handles the error early, far from where it
should be handled. A router in `std.http` (ADR 0056) needs this too.

## Decision

### 1. Function types say how they fail

```fastc
type Route(method: str, path: str, handler: fn(Db, Request) -> Response fails SqlError)

fn retry(times: int, attempt: fn() -> str fails NetError) -> str fails NetError {
    for _ in 1..times {
        s = attempt() catch continue
        return s
    }
    attempt()?
}
```

- `fn(A) -> R fails E` and `fn(A) -> R fails E | F` are types. Without
  `fails`, a function type can't fail, as now.
- The errors are written out. A function type never infers them: the
  type is what callers rely on, and a changed body must not change it.

### 2. Which functions fit

- A named function, or a lambda, fits a failing function type when every
  error it can fail with is listed. A function that can't fail fits any
  failing type, since failing with nothing is a case of failing with `E`.
- A lambda's errors are inferred from its body (`?`, `fail`, calls) when
  a failing function type is expected. Where no failing type is
  expected, a lambda that can fail is an error that says where the
  failure comes from and how to handle it there.
- A failing function never fits a type that can't fail: its errors would
  have nowhere to go.

```fastc
routes = [
    Route("GET", "/todos", (db, _r) => list(db)),
    Route("GET", "/todos/{id}", show_route),
]
```

### 3. Calling one

- A call through a failing value is handled like a direct call: `?`,
  `catch`, or the enclosing function lists the errors (or infers them).
- `f(x)` alone, unhandled, is the same error as calling a failing
  function directly.

### 4. Unchanged

- Function values still can't suspend, be compared, be map keys, or
  hold a function of their own type (ADR 0008).
- A module's function as a value stays refused (ADR 0008); write
  `x => m.f(x)`. Lifting that is separate work.

## Consequences

- Route tables, retries and callbacks keep their errors until the
  boundary that should handle them.
- `defunc` (the pass that turns function values into tagged dispatch)
  gives each failing function type a dispatch that returns its result
  with the error set of the type; a function with fewer errors is
  widened at the call into the dispatch, as `?` widens today.
- Every place that prints, checks or documents function types learns
  `fails`: the checker's type names, `fastc symbols`, `fastc docs`, the
  agent guide, the VS Code grammar (already highlights `fails`).

Exit checks:

- goldens: a stored failing handler called with `?` and with `catch`; a
  route table of failing functions; a lambda whose errors are inferred
  from the expected type; a non-failing function in a failing slot;
  each in debug and release, under the sanitizers;
- error goldens: a failing function where a non-failing type is
  expected; a function failing with an unlisted error; a failing lambda
  with no failing type expected; an unhandled call through a value;
- `examples/applications/todo_server.fc` routes through a table of
  failing handlers.

## Rejected alternatives

- **Inferring a function type's errors.** Convenient at first, but a
  type that changes when a body changes breaks every caller silently.
- **One erased `Error` type** (Go's `error`, Rust's `Box<dyn Error>`).
  Handling it means matching on types at run time; typed error sets keep
  every handler checked. If a boundary must take any error, a later
  ADR can add it on top.
- **`f catch handler` on function values,** making a non-failing
  function from a failing one. `x => f(x) catch handler(it)` already
  says it with existing syntax.
