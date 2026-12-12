# ADR 0057 — A router in `std.http`

- **Status:** Proposed 2026-12-12.
- **Date:** 2026-12-12
- **Builds on:** ADR 0046 and 0048 (`std.http`, workers), ADR 0054
  (failing function values), ADR 0055 (methods, defaults), ADR 0056
  (typed conversions), ADR 0058 (generic types).

## Context

`examples/applications/todo_server.fc` routes by splitting the path,
counting segments, parsing the id, and matching the method in nested
`if`s and `match`es. Every service repeats this, and it's where the 404
versus 405 mistakes live. With failing function values, conversions and
generic types, the routing can be a library that the compiler checks.

## Decision

### 1. Writing an app

```fastc
import std.http.{Router, Response, status, serve_router}
import std.sqlite.{Db, SqlError, open}

type Todo(id: int, title: str, done: bool = false)
type NewTodo(title: str)

fn list(db: Db) -> [Todo] fails SqlError = db.all("SELECT id, title, done FROM todos ORDER BY id")?
fn show(db: Db, id: int) -> Todo fails SqlError = db.one("SELECT id, title, done FROM todos WHERE id = ?", id)?

fn create(db: Db, input: NewTodo) -> Response fails SqlError {
    db.run("INSERT INTO todos (title) VALUES (?)", input.title)?
    status(201, Todo(db.last_id(), input.title))
}

# 204 when a row changed, 404 otherwise.
fn change(db: Db, sql: str, id: int) -> Response fails SqlError {
    n = db.run(sql, id)?
    if n == 0 then status(404, "no todo {id}") else status(204)
}

fn finish(db: Db, id: int) -> Response fails SqlError = change(db, "UPDATE todos SET done = 1 WHERE id = ?", id)?
fn remove(db: Db, id: int) -> Response fails SqlError = change(db, "DELETE FROM todos WHERE id = ?", id)?

fn respond(e: SqlError) -> Response = match e {
    NoRow => status(404, "no such todo")
    Constraint(message) => status(409, message)
    _ => status(500, "{e}")
}

# Each worker process opens its own connection and builds its own router.
fn routes() -> Router[Db, SqlError] fails SqlError {
    app = Router(open("todos.db")?, errors: respond)
    app.get("/todos", list)
    app.get("/todos/{id}", show)
    app.post("/todos", create)
    app.put("/todos/{id}/done", finish)
    app.delete("/todos/{id}", remove)
    app
}

fn main() fails {
    serve_router(routes, port: 8080)?
}
```

### 2. Routes are checked when compiled

- `Router[S, E]` holds the state `S` given to every handler and the
  function turning any handler's error `E` into a response.
- `get`, `post`, `put`, `patch` and `delete` take a pattern and a
  handler. The pattern is a string literal: segments, and `{name}` for a
  parameter taking one whole segment.
- The handler's parameters, in order:
  1. the state, as `S`;
  2. one parameter per `{name}`, **with the same name**, of `str` or a
     type `str.to(T)` converts to (ADR 0056);
  3. optionally, last: a `Request` for the raw request, or a data type
     decoded from a JSON body.
- It returns a `Response`, a data value (sent as 200 JSON), or nothing
  (204). It may fail with `E` or fewer errors.
- `status(code)` is an empty response; `status(code, text)` with a `str`
  is plain text; `status(code, value)` with any other data value is JSON.
- Each mismatch is a compile error on that route: ``error: `/todos/{id}`
  has a parameter `id`, but `show`'s second parameter is `todo_id` ``;
  a pattern that isn't a literal; a duplicate route; two patterns that
  match the same paths.

The compiler checks each registration and generates its adapter: the
code that converts the parameters and the body, calls the handler and
turns its result into a response. That's the one part a library can't
write in fastc; the rest of the router is ordinary `std.http` code.

### 3. Matching

- Routes match on the method and the whole path, segment by segment,
  literal segments before parameters. Percent-escapes in a segment are
  decoded before converting it.
- No route matches the path: `404`. Routes match the path but not the
  method: `405` with an `Allow` header. `HEAD` answers like `GET`
  without a body.
- A parameter that doesn't convert (`/todos/abc` for an `int`): `404`,
  since no route for that path exists. A body that doesn't decode:
  `400` with the `JsonError` message.
- `/todos/` and `/todos` are different paths; neither redirects.

### 4. Serving

- `serve_router(setup, port: int = 8080, workers: int = 0)` serves on
  every core (ADR 0048): each worker calls `setup` once and serves its
  router. `serve` and `serve_workers` with plain handlers stay.

## Consequences

- An app is its handlers, its error mapping and a list of routes. The
  todo server goes from about 140 lines to about 40.
- The compiler gains route checking and adapter generation, scoped to
  `std.http`'s `Router` methods and not available to user code. If
  another library needs it, generics (ADR 0058) and a later ADR decide
  how to open it up.
- Agents get errors naming the route and the parameter, instead of a
  404 at run time.

Exit checks:

- goldens: each method, path parameters of `str`, `int` and a sized
  integer, a JSON body, a `Request` parameter, each return form, a
  handler error through `errors`, 404, 405 with `Allow`, `HEAD`,
  percent-escapes, a parameter that doesn't convert;
- error goldens: each mismatch in section 2;
- the HTTP fuzzing (ADR 0046) runs through a router;
- `bench/http` measures the router against today's hand-written
  routing; it must stay within 5% on one core.

## Rejected alternatives

- **Routes as annotations** on handlers (`@get("/todos/{id}")`): spreads
  the route table across files and needs annotations fastc doesn't have.
- **Run-time route parsing** with untyped parameters (`r.param("id")`):
  every handler converts its own parameters again, and a typo is a 404
  in production.
- **A regex router.** Segments cover REST paths; regex routes are slower
  and ambiguous to order.
