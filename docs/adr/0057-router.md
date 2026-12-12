# ADR 0057 — Routes as values in `std.http`

- **Status:** Accepted 2026-12-12, as revised: routes are values, and
  duplicates are checked when compiled because tables are static. The
  first version,
  accepted earlier that day, registered routes on a mutable `Router`. A
  review argued that this, and any route-block syntax, makes fastc look
  like a configuration language. This version keeps its compile-time
  checks and makes routes ordinary immutable values.
- **Date:** 2026-12-12
- **Builds on:** ADR 0046 and 0048 (`std.http`, workers), ADR 0054
  (failing function values), ADR 0055 (methods from a type's module,
  defaults, named arguments), ADR 0056 (typed conversions), ADR 0058
  (generics).

## Context

`examples/applications/todo_server.fc` routes by splitting the path,
counting segments, parsing the id, and matching the method in nested
`if`s and `match`es. Every service repeats this, and it's where the 404
versus 405 mistakes live.

The first version of this ADR added `Router[S, E]` with `app.get(…)`
calls that mutate it. That works, but a route table built by mutation
can't be returned from a module, combined with another or wrapped in a
check without more router-specific API. The same problem returns for
events, queues and command-line tools, each wanting its own registry.

The principle here: **no syntax and no mutable registry for web code.**
A route is a value, and a table is an array of them. Combining tables
uses functions on arrays, which ADR 0055 lets you call as methods.

## Decision

### 1. Writing an app

`tasks.fc`, the domain module:

```fastc
import std.sqlite.{Db, SqlError}

export type Task(id: int, title: str, done: bool = false)
export type Input(title: str)

export fn list(db: Db) -> [Task] fails SqlError = db.all("SELECT * FROM tasks ORDER BY id")?
export fn show(db: Db, id: int) -> Task fails SqlError = db.one("SELECT * FROM tasks WHERE id = ?", id)?
export fn create(db: Db, input: Input) -> Task fails SqlError =
    db.one("INSERT INTO tasks (title) VALUES (?) RETURNING *", input.title)?
export fn finish(db: Db, id: int) -> Task fails SqlError =
    db.one("UPDATE tasks SET done = 1 WHERE id = ? RETURNING *", id)?
export fn remove(db: Db, id: int) fails SqlError {
    db.run("DELETE FROM tasks WHERE id = ?", id)?
}
```

`api.fc`, its routes: a value, exported like any other.

```fastc
import std.http.{get, post, put, delete, Route}
import std.sqlite.{Db, SqlError}
import tasks

export fn routes() -> [Route[Db, SqlError]] = [
    get("/", tasks.list),
    get("/{id}", tasks.show),
    post("/", tasks.create),
    put("/{id}/done", tasks.finish),
    delete("/{id}", tasks.remove),
]
```

`main.fc`:

```fastc
import std.http.{serve, status, Response}
import std.sqlite.{SqlError, open}
import api
import auth

fn respond(e: SqlError) -> Response = match e {
    NoRow => status(404, "no such task")
    Constraint(message) => status(409, message)
    _ => status(500, "{e}")
}

fn main() fails {
    serve(
        routes: [
            auth.routes().mount("/auth"),
            api.routes().mount("/tasks").through(auth.required),
        ].flatten(),
        state: () => open("app.db"),
        errors: respond,
        port: 8080,
    )?
}
```

Nothing above is new syntax. `get` is a generic function, `.mount` and
`.through` are `std.http` functions on `[Route[S, E]]` found by ADR
0055's method rule without importing them, and `serve` takes named
arguments with defaults.

### 2. A route is checked where it is made

- `Route[S, E]` is a method, a path pattern and an adapter: a function
  value of type `fn(S, Request, [str]) -> Response fails E`. It is
  immutable, and its fields are private to `std.http`.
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
  (204). It may fail with `E`.
- `status(code)` is an empty response; `status(code, text)` with a `str`
  is plain text; `status(code, value)` with any other data value is JSON.
- Each mismatch is a compile error at that call: ``error: `/{id}` has a
  parameter `id`, but `show`'s second parameter is `task_id` ``, or a
  pattern that isn't a literal.

The compiler checks each `get(…)` call and generates its adapter, which
converts the parameters and the body, calls the handler and turns its
result into a response. That is the one part a library can't write in
fastc. The rest is ordinary `std.http` code over arrays.

### 3. Composition is functions on arrays

```fastc
export fn mount[S, E](routes: [Route[S, E]], prefix: str) -> [Route[S, E]]
export fn through[S, T, E](routes: [Route[T, E]], guard: fn(S, Request) -> T fails E) -> [Route[S, E]]
```

- `mount` prefixes every pattern. The prefix is a literal path without
  parameters.
- `through` is middleware with a type. A guard turns the outer state into
  what the routes need, or fails:

  ```fastc
  export type Authed(db: Db, user: User)

  export fn required(db: Db, r: Request) -> Authed fails SqlError, AuthError {
      token = r.header("authorization") catch none => fail Unauthorized
      Authed(db, db.one("SELECT * FROM users WHERE token = ?", token)?)
  }
  ```

  Handlers that need a user take `Authed` as their state, so they can't
  be served without the guard: it's a type error, not a forgotten line.
  A guard that only checks returns its state unchanged.
- One route takes the same: `[post("/", tasks.create)].through(auth.admin)`.
- `[[Route[S, E]]].flatten()` joins tables, as with any array of arrays.

- **Open question:** a guard usually adds an error (`AuthError`) that
  the routes don't have. Then `E` is a set of error types, so generics
  need to accept one (`Route[Db, SqlError | AuthError]`) and let a
  handler failing with fewer errors fit. ADR 0058's implementation
  settles how. This ADR isn't implemented before that.

### 4. Tables are static, so the whole table is checked when compiled

A table is a value, but its shape is fixed when compiled. A **table
expression** is one of:

- `get(…)`, `post(…)`, `put(…)`, `patch(…)` or `delete(…)`;
- an array literal of table expressions;
- `t.mount("/literal")`, `t.through(guard)` or `t.flatten()`, where `t`
  is a table expression. The guard can be any expression, since it
  doesn't change paths;
- a call to a function, in any module, whose body is a table
  expression, or a local bound to one.

Anything typed `[Route[S, E]]` that isn't one is an error where it's
built: ``error: a route table is built with `push`; build it from
`get(…)`, `[…]`, `.mount`, `.through` and `.flatten` so its routes are
checked when compiled``. Loops, conditions and `push` can't make a table.

Because patterns and prefixes are literals, the compiler knows every
route in every table. At each table expression, and again at each
`serve` call for the whole table, it reports:

- the same method and path twice: ``error: `GET /tasks/{id}` is routed
  twice``, pointing at both `get(…)` calls, even in different modules;
- two patterns matching the same paths: `/tasks/{id}` and
  `/tasks/{task}`. A literal segment beside a parameter isn't a clash:
  `/tasks/new` and `/tasks/{id}` are both allowed, and the literal wins
  (section 5);
- `mount` producing a path that clashes with one already in the table.

A library's table is checked when the library is compiled, so a package
can't ship a table with duplicates. Nothing is checked at startup.

### 5. Matching

- Routes match on the method and the whole path, segment by segment,
  literal segments before parameters. Percent-escapes in a segment are
  decoded before converting it.
- No route matches the path: `404`. Routes match the path but not the
  method: `405` with an `Allow` header. `HEAD` answers like `GET`
  without a body.
- A parameter that doesn't convert (`/tasks/abc` for an `int`): `404`,
  since no route for that path exists. A body that doesn't decode:
  `400` with the `JsonError` message.
- `/tasks/` and `/tasks` are different paths; neither redirects.

### 6. Serving

```fastc
export fn serve[S, E](routes: [Route[S, E]], state: fn() -> S fails E,
    errors: fn(E) -> Response, port: int = 8080, workers: int = 0) fails
```

- It serves on every core (ADR 0048). Each worker calls `state` once,
  for example to open its own database connection, and keeps it.
- `serve` and `serve_workers` with a plain `fn(Request) -> Response`
  stay as they are. A table is one more way to make such a function,
  not a replacement.

## Consequences

- An app is its domain functions, a table per domain, its guards, and
  one `serve`. The todo server goes from about 140 lines to about 50.
- Route tables are exported, tested and combined like other values. A
  test can call `routes()` and check it without opening a socket.
- The compiler gains route checking and adapter generation for
  `std.http`'s five route functions. User code can't define its own yet.
  If events, queues or command-line tools want the same shape (a table
  of typed handlers over shared state), a later ADR generalizes the
  adapter, so all of them use generics, function values and typed
  failures instead of each having its own registry.
- Tables can't be built by loops or conditions. Routes switched on at
  run time (a feature flag) are written as a guard that answers 404,
  which keeps the table, and its checks, fixed.

Exit checks:

- goldens: each method, path parameters of `str`, `int` and a sized
  integer, a JSON body, a `Request` parameter, each return form, a
  handler error through `errors`, `mount`, `through` changing the state
  type, a guard that fails, 404, 405 with `Allow`, `HEAD`,
  percent-escapes, a parameter that doesn't convert;
- error goldens: each mismatch in section 2; routes needing `Authed`
  served without the guard; a duplicate within one table, across two
  modules and made by `mount`; overlapping parameters; a table built by
  a loop or `push`;
- the HTTP fuzzing (ADR 0046) runs through a table;
- `bench/http` measures a table against today's hand-written routing,
  and it must stay within 5% on one core.

## Rejected alternatives

- **A mutable `Router` with `app.get(…)`** (this ADR's first version):
  tables can't be returned, combined or wrapped without more router API,
  and every other kind of handler table would need its own.
- **Checking duplicates at startup** (this revision's first draft): it
  lets tables be built by any code, but a duplicate then shows up only
  when the server runs. Static tables lose little, since route tables
  are written out by hand anyway.
- **Route blocks** (`routes { GET "/x" => f }`, `group`, `resource`,
  `use`): grammar used only for web code.
- **`resource("/tasks", tasks)`, with a module as the argument:** the
  shortest form, but it needs modules as values checked against a
  contract, which no ADR provides. Five lines of `get`/`post` say the
  same thing. It's worth revisiting after ADR 0058's interfaces, if
  modules can satisfy one.
- **Routes as annotations** on handlers (`@get("/tasks/{id}")`): spreads
  the table across files and needs annotations fastc doesn't have.
- **Run-time route parsing** with untyped parameters (`r.param("id")`):
  every handler converts its own parameters again, and a typo is a 404
  in production.
- **A regex router.** Segments cover REST paths; regex routes are slower
  and ambiguous to order.
