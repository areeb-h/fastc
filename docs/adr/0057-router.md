# ADR 0057 — Routes as values in `std.http`

- **Status:** Accepted 2026-12-12, as revised: routes are values, and
  duplicates are checked when compiled because tables are static. The
  first version,
  accepted earlier that day, registered routes on a mutable `Router`. A
  review argued that this, and any route-block syntax, makes fastc look
  like a configuration language. This version keeps its compile-time
  checks and makes routes ordinary immutable values. Amended and
  accepted the same day: sections 2a to 2d (query strings, headers,
  cookies, bodies, responses, `QUERY`), 3a (browser protections), 5a
  and section 6's `handle` and `files`, after reviewing current HTTP
  standards.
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
- `get`, `post`, `put`, `patch`, `delete` and `query` take a pattern and a
  handler. The pattern is a string literal: segments, and `{name}` for a
  parameter taking one whole segment.
- The handler's parameters, in order:
  1. the state, as `S`;
  2. one parameter per `{name}`, **with the same name**, of `str` or a
     type `str.to(T)` converts to (ADR 0056);
  3. any of the request's other parts, by name and type (section 2a).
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

### 2a. Everything else a request carries, by parameter

A handler reads the whole request through its parameters. After the
state, each parameter says where its value comes from by its name and
type, in any order:

| Parameter | Comes from |
| --- | --- |
| named in the pattern (`{id}`) | that path segment |
| of type `Header` or `Header?` | the header of that name: `user_agent` reads `User-Agent`, case ignored |
| of type `Cookie` or `Cookie?` | the cookie of exactly that name |
| of type `Request` | the raw request |
| a record type, last | the body (section 2b) |
| `str`, a number, `bool`, an optional or an array of these | the query string, by name |

```fastc
get("/tasks/search", search)
get("/me", me)

fn search(db: Db, q: str, page: int = 1, done: bool? = none, tag: [str] = []) -> [Task] fails SqlError
fn me(db: Db, authorization: Header, session: Cookie?) -> User fails SqlError
```

- `/tasks/search?q=milk&page=2&tag=a&tag=b` gives `tag == ["a", "b"]`.
  Query values are percent-decoded and `+` is a space. A `bool` is
  `true` or `false`. Keys the handler doesn't name are ignored.
- A parameter with a default, or an optional, may be missing. A required
  query parameter, header or cookie that's missing, or a query value
  that doesn't convert, is `400` with a problem response naming it
  (section 2c). A path segment that doesn't convert is still `404`.
- `Header` and `Cookie` are `std.http` types holding a `str` (`.value`),
  so a plain `str` always means the query: where a value comes from is
  visible in the signature.
- Compile errors at the `get(…)` call: a parameter whose type none of
  these rows accept; a `Header` or `Cookie` parameter named in the
  pattern; two parameters reading the same header; a record anywhere
  but last; a body on `get`, `delete` or `head`.

### 2b. Bodies by content type (after ADR 0056)

- `post`, `put`, `patch` and `query` (section 2d) may take a record type
  last. It's decoded from `application/json`, or from
  `application/x-www-form-urlencoded` with each field read like a query
  parameter. A `str` or `[byte]` parameter named `body` takes the raw
  body.
- A body that doesn't decode: `400` with the decoder's message. Any other
  content type: `415` with `Accept-Post` (or `Accept-Patch`, or
  `Accept-Query`) listing the two.

### 2c. Responses

A handler returns a `Response`, a data value (200 JSON), or nothing
(204), as in section 2. `std.http` gains:

```fastc
status(201, task)                              # JSON with a status
created("/tasks/{task.id}", task)              # 201 with Location
redirect("/tasks/{task.id}")                   # 303 See Other
problem(409, "Title taken", detail: "a task is called {t}")
file("static/app.css")                         # type from the extension; 404 if missing
text(200, "ok").header("cache-control", "no-store")
ok.cookie("session", token, max_age: 3600)
```

- `res.header(name, value)` adds a header; one that has a single value
  (`content-type`, `location`, `etag` and the like) is replaced, so a
  response never has two. `set-cookie`, `vary`, `cache-control` and
  headers std.http doesn't know can be added again.
- `problem` writes RFC 9457 problem details:
  `application/problem+json` with `type`, `title`, `status` and
  `detail`. The router's own errors (400, 404, 405, 415) are problem
  responses, so an API's clients see one error format.
- `.cookie` sets `HttpOnly`, `Secure`, `SameSite=Lax` and `Path=/`
  unless named arguments say otherwise. A literal name starting
  `__Host-` is checked when compiled: no `domain`, `path` stays `/`,
  `secure` stays on. `partitioned: true` (CHIPS) requires `secure`.
  (Amended 2026-12-21.) The name is a token; the value is cookie octets
  (RFC 6265, section 4.1.1: visible ASCII but `"`, `,`, `;` and `\`),
  perhaps in double quotes; a path, domain or `same_site` holds no `;`
  or control character. A response with any other cookie can't be sent
  and is answered 500, as one with a control character other than HTAB
  in any header value or a name that isn't a token is (RFC 9110,
  section 5.5), and a `304` is never
  made from it. Text from elsewhere goes in a cookie encoded, as
  base64url or percent-encoding. (Amended 2026-12-24.) A header the
  server writes itself, `content-length`, `transfer-encoding`,
  `connection`, `keep-alive`, `upgrade`, `te` or `trailer`, can't be
  sent either, and the access log gives the 500 actually sent.
- `redirect(location)` (amended 2026-12-24) takes a path on this site,
  as `html.local_url` checks: one `/` first, not `//`, and no
  backslash, space or control character. Any other location is
  answered 500, so a target read from the request (`?next=…`) can't
  send the browser elsewhere. `redirect(url, external: true)` allows
  another site; an application checks such a URL against its own list.
- `.etag(tag)` sets `ETag`. On `GET` and `HEAD`, a request whose
  `If-None-Match` lists it gets `304` without the body.
- A `file` response answers `Range` requests with `206`, and gets
  `ETag` and `Last-Modified` from the file.

### 2d. Methods

`get`, `post`, `put`, `patch`, `delete` and `query`. `QUERY` (RFC 10008,
June 2026) is a safe, idempotent request with a body, for searches too
large or structured for a URL; its handler takes a body like `post`, and
the router advertises `Accept-Query`. `HEAD` answers as `GET` without
the body, and `OPTIONS` answers `204` with `Allow`, for every path in
the table, with no route written.

### 3. Composition is functions on arrays

```fastc
export fn mount[S, E](routes: [Route[S, E]], prefix: str) -> [Route[S, E]]
export fn through[S, T, E, F](routes: [Route[T, E]], guard: fn(S, Request) -> T fails F) -> [Route[S, E | F]]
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

- A guard usually adds an error (`AuthError`) that the routes don't
  have, so `through` returns `[Route[S, E | F]]`: error sets as type
  parameters (ADR 0058, slice 4) join the two. A handler failing with
  fewer errors than its table's set is widened to it where its route is
  made.
- Since ADR 0061 (slice 2), a guard passed by name is checked as a
  handler is: its parameters after the state come from the request
  (`session: Cookie`, `token: Bearer`, a `Header`, the query or the
  `Request`), and std.http's `AuthError` it fails with is answered where
  it's raised, 401 or 403, so tables don't list it. A guard passed as a
  function value is still `fn(S, Request) -> T fails F`.

### 3a. Browser protections as table functions

Two table functions answer requests themselves, so they don't add
errors to `E`, and are table expressions like `mount`:

```fastc
api.routes().same_origin()
api.routes().cors(origins: ["https://app.example"], credentials: true)
```

- `same_origin()` refuses unsafe methods (`POST`, `PUT`, `PATCH`,
  `DELETE`) from other sites with `403`, using `Sec-Fetch-Site` and,
  when a client doesn't send it, `Origin` against `Host`. MDN's CSRF
  guide describes this check; Go 1.25 ships it as
  `CrossOriginProtection`. Requests with neither header are allowed,
  since they don't come from browsers.
- `cors(…)` answers preflight `OPTIONS` requests for the table's paths
  and adds `Access-Control-Allow-*` to its responses. Origins are
  literals, checked when compiled; `"*"` with `credentials: true` is a
  compile error, as browsers refuse it.

### 4. Tables are static, so the whole table is checked when compiled

A table is a value, but its shape is fixed when compiled. A **table
expression** is one of:

- `get(…)`, `post(…)`, `put(…)`, `patch(…)`, `delete(…)`, `query(…)` or
  `files(…)`;
- an array literal of table expressions;
- `t.mount("/literal")`, `t.through(guard)`, `t.flatten()`,
  `t.same_origin()` or `t.cors(…)`, where `t`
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
- a table too large to check: more than 4096 routes, or more work
  following it (routes and path segments made or copied, counting every
  mount and every use of a local) than about a million steps. It is
  reported once, at its first route, so a table built by mounting the
  same table many times or under a very long prefix is refused, not
  followed without end. Every table of a program together may do
  about sixteen million steps; past either limit the program is refused
  with that one error and the tables after it aren't followed (amended
  2026-12-19).

Each route is reported once, against the first route it clashes with;
past 32 in a table the rest are counted in one error. Routes are grouped
by method and segments, so finding them takes time in proportion to the
table, and only `files`' routes are compared with every other.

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

### 5a. Not in this ADR

Each needs something this ADR doesn't provide, so it's left to later
ADRs: streaming responses (server-sent events, WebSockets) and
`103 Early Hints`, which need informational and streamed writes;
`zstd` and dictionary compression (RFC 9842); digest headers
(`Content-Digest`, `Repr-Digest`); parsing structured header values
(RFC 9651, used by `Priority`); `Idempotency-Key`, still an IETF draft
in November 2026; and content negotiation beyond JSON and forms.

### 6. Serving

```fastc
export fn serve[S, E](routes: [Route[S, E]], state: fn() -> S fails E,
    errors: fn(E) -> Response, port: int = 8080, workers: int = 0) fails
```

- It serves on every core (ADR 0048). Each worker calls `state` once,
  for example to open its own database connection, and keeps it.
- `handle(routes, state, request) -> Response` answers one request
  through a table without a socket, for tests:
  `handle(api.routes(), db, Request.get("/tasks/search?q=a"))`.
- `files("/static", "public/")` is a route serving a directory as
  `file` responses. It is a table expression; its prefix can't overlap
  another route.
- `serve` and `serve_workers` with a plain `fn(Request) -> Response`
  stay as they are. A table is one more way to make such a function,
  not a replacement.

### Order of implementation

1. Error sets as type parameters (ADR 0058), since `through` needs them.
2. R1: sections 2, 2a, 2c without data values, 2d, 3, 3a, 4, 5 and 6,
   with `str`, number and `bool` parameters, `Header`, `Cookie`,
   `Request`, and a `str` or `[byte]` `body`.
3. R2, after ADR 0056: record bodies (2b), data responses, `status`
   and `created` with data values.

## Implementation

Router R1, slice 1, implemented 2026-12-12, experimental (`routes`):

- `get`, `post`, `put`, `patch`, `delete` and `query` are checked
  against their handlers where they're called (sections 2, 2a and 2d):
  the state, path parameters of `str` or `int`, query parameters
  (`str`, `int`, `float`, `bool`, optionals, defaults, arrays of `str`
  or `int`), `Header`, `Cookie` and `Request`. A handler returns a
  `Response`, or nothing for 204. A pattern is written as a string, and
  its holes name the parameters: `"/tasks/{id}"`.
- The compiler builds each route's adapter and calls `std.http`'s
  `route_value` or `route_unit`. Matching, `mount`, `through`,
  `flatten`, `handle` and `serve` are ordinary `std.http` code.
  `serve` also takes `address`.
- 404 and 405 with `Allow`, `OPTIONS`, `HEAD` (through the server),
  percent-decoding, 400 for a missing or malformed query parameter,
  header or cookie, and 404 for a path parameter that doesn't convert.
  (Amended 2026-12-16: 404 for a path parameter, `{name}` or a segment of
  `*`, whose decoded value has a `.` or `..` segment, starts with `/`, or
  holds `\` or a control character, so a parameter never climbs out of
  the folder a handler puts it in. `%2F` still decodes to `/` below it.)
  The router's own errors are RFC 9457 problem responses. `problem`,
  `redirect` and `Response.header` are in.
- A table's type names every error its routes can fail with:
  `[Route[Db, Missing | Unauthorized]]`. A route's handler may fail with
  fewer.
- Goldens `routes` and `err_routes`.

Slice 2, implemented 2026-12-12: section 4's checks of each table. Every
table expression (`[…]`, `.mount`, `.through`, `.flatten()`, a local, or
a call to a function returning one, in any module) is followed to its
routes. The same method and path twice, or two patterns matching the
same paths, is an error at the second route, naming where the first is;
a literal segment beside a parameter is allowed. Golden
`err_route_clash`, with `modlib/task_routes.fc`.

Slice 3, implemented 2026-12-12: responses (2c), browser protections
(3a), `files` (6) and the rest of section 4.

- `created(location)` (201), `.cookie(…)` with the safe defaults,
  `.etag(tag)`, and `file(path)`: typed by extension, with `ETag` and
  `Last-Modified`. `handle` answers 304 for a matching `If-None-Match`
  and 206 or 416 for a single `bytes` range of a response with
  `Accept-Ranges: bytes`.
- `files("/static", "public")` is a route for `GET /static/…`. The path
  after the prefix may not climb out of the folder, have an empty
  segment or name a hidden file (404). Its prefix clashes with any
  route under it. (Amended 2026-12-24: each name below the folder is
  opened in the one before it without following a symbolic link, and
  only a regular file is served, read from the descriptor opened, so
  a link out of the folder, a FIFO or a device is 404 however the
  folder changes meanwhile. Amended again 2026-12-24: the answer is
  `Response.file`, a `FileBody` naming the file opened, its identity,
  an offset and the length `fstat` gave, with `body` empty; the
  connection sending it takes the descriptor opened and sends the file
  from it as the peer reads (ADR 0046, "Files are sent from the file");
  `file(path)` answers the same way.
  A range answers 206 with that part of the file, HEAD the head alone,
  and a matching `If-None-Match` 304, the file then closed unread.
  Code reading an answer's body, as a test of `handle` does, reads
  `res.body_bytes()`, which reads a file part whole; `res.body` of a
  file answer is empty.) Query parameters aren't confined as path
  parameters are: they are the client's text, and a file path built
  from one is the application's to check.
- `same_origin()` and `cors(origins, credentials)` are table functions.
  Their rules ride in each route's specs, so `handle` applies them with
  the route. CORS is applied to every route on a path that has a rule.
- Checked when compiled: `__Host-` cookie names with `domain`, another
  path or `secure: false`; `partitioned: true` with `secure: false`;
  origins that aren't written out or aren't `scheme://host[:port]`;
  `"*"` with `credentials: true`. A `mut` local holding a table is an
  error, which refuses tables built by loops and `push`.
- Goldens `http_responses` (with `static/`) and `err_http_responses`.

R2 in part, implemented 2026-12-12 with ADR 0060 section 6,
experimental:

- A data-typed last parameter of a `post`, `put`, `patch` or `query`
  handler is the body, decoded from `application/json` (parameters after
  `;` ignored) with the type's `json(…)` options. Another content type
  is `415` with `Accept-Post` (`Accept-Patch`, `Accept-Query`) naming
  `application/json`; a body that doesn't decode, or isn't UTF-8, is
  `400` with the decoder's offset and message. `body: str` and
  `body: [byte]` take the raw body. A body in a `get` or `delete` route,
  or not last, is an error when compiled.
- A handler returning a data value sends it as 200 JSON; a float with
  no JSON form is a 500. A handler returning nothing with a body still
  answers 204.
- Golden `bodies`; `err_routes` gains the refusals.

Not yet: `application/x-www-form-urlencoded` bodies (2b answers them
415 for now); `status(code, value)`, `created(location, value)` with
data values; sized integer path parameters; the HTTP fuzzing through a
table and the `bench/http` comparison.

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
  percent-escapes, a parameter that doesn't convert; query parameters
  of each kind, missing and malformed; `Header` and `Cookie`; `QUERY`;
  `OPTIONS`; problem responses; cookie defaults; `304` from an ETag;
  `206` from a file; `same_origin` refusing a cross-site `POST`; `cors`
  preflight; `handle` in a test;
- error goldens: each mismatch in section 2; routes needing `Authed`
  served without the guard; a duplicate within one table, across two
  modules and made by `mount`; overlapping parameters; a table built by
  a loop or `push`; each compile error in sections 2a and 2c; `"*"`
  with credentials;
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
- **Header and cookie parameters as plain `str`, told apart by name**
  (`user_agent: str`): shorter, but a signature wouldn't say where a
  value comes from, and a query key named like a header would be
  ambiguous.
- **CSRF tokens built into forms:** `same_origin()` covers browsers
  that send `Sec-Fetch-Site` or `Origin`, which every current one does,
  without state; tokens remain possible in user code.
- **A regex router.** Segments cover REST paths; regex routes are slower
  and ambiguous to order.
