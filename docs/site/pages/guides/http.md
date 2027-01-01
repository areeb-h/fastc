---
title: HTTP servers and route tests
description: Build a JSON API with a route table, typed handlers, guards and SQLite, serve it from worker processes, and test it in process.
status: routes, guards, std:http
---
:::warning Experimental
std.http and route tables are experimental.
:::

This guide builds a small JSON API: a route table over SQLite, served by one worker process per core, with tests that call the routes without a server. The fastest way to start your own is the checked recipe: `fastc agent recipe library_api > main.fc`.

## A whole API

@example guides/todo_api.fc check

`fastc test` runs its tests, which answer requests in process:

@example guides/todo_api.fc test

Run it with `fastc run todo_api.fc --port 8080 --db todos.db`; it serves until SIGTERM or Ctrl-C.

## Route tables

- `get(pattern, handler)`, `post`, `put`, `patch`, `delete` and `query` make routes; a table is an array of them, `[Route[State, Error]]`.
- A handler takes the state first. Each other parameter comes from the path (named in the pattern: `str` or `int`), the query (`str`, `int`, `float`, `decimal[P, S]`, `bool`, optional, default or array), a `Header`, a `Cookie`, the `Request`, or, last in a `post`, `put`, `patch` or `query` route, the body: a data type decoded from JSON (415 for another content type, 400 when it doesn't decode), or `body: str` / `body: [byte]` raw. Each is checked when compiling.
- A handler returns a `Response`, a data value (200 JSON), or nothing (204).
- `.mount("/p")` prefixes a table, `[a, b].flatten()` joins tables, `.through(guard)` puts them behind a guard. A method and path routed twice, or two patterns matching the same paths, is an error when compiling.
- A table's type lists every error its routes can fail with; `errors: respond` turns each into a response.

## Responses

`text(status, s)`, `json(status, value)`, `created("/tasks/7")`, `redirect(path)` (303; a path on this site only, else 500, and `redirect(url, external: true)` for another site), `problem(409, "Title taken", detail: …)` (RFC 9457 problem details), `file("static/app.css")`, and `files("/static", "public")`, a route serving a folder with ranges. Both send the file from disk as the client reads it, so a large file isn't held in memory; the response's `file` names the file opened and its `body` is empty, so a test reads `res.body_bytes()`. Chain `.header(name, value)`, `.cookie("session", token, max_age: 3600)` (`Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/` unless named arguments say otherwise) and `.etag("v1")` (304 when `If-None-Match` lists it).

A path parameter that could climb (`..`, a leading `/`, a `\`) is answered 404, so `file("public/{name}")` stays in `public`; `files` also answers 404 for a symbolic link or anything but a regular file. A query parameter isn't confined: it is the client's text (`?name=../secret` gives `"../secret"`), so don't build a file path from one; take a path parameter, or check that `fs.canonical(path)` starts with the folder's canonical path and `/`. A response header that can't be sent (a control character other than tab, or a name the server writes itself, such as `content-length`, `transfer-encoding` or `connection`) is answered 500.

## Route tests

@example std/http.fc run

`handle(routes(), state, errors, Request(…))` answers one request through the table: no socket, no server. In a test, decode the body into the record it should be and compare with `==`, `got: Book = decode(res.body.to_str()?)?`; send JSON bodies as raw strings with a `content-type: application/json` header. A test can open SQLite at `":memory:"`. Don't start a server or compare JSON text.

## Guards and roles

@status guards

@example guides/guards.fc run

A guard passed to `.through` is checked like a handler: after the state, its parameters come from the request (`token: Bearer` reads `Authorization: Bearer …`, `session: Cookie`, a `Header`, the query), and a missing one is 401. It returns the state its routes take. `AuthError` (`Unauthorized`, `Forbidden(reason:)`) from a guard or handler is answered where it's raised, 401 with `WWW-Authenticate` or 403. `routes.allow(v => v.admin)` answers 403 when the rule fails. A `Bearer`'s token and a `Cookie`'s value are `Secret[str]`.

Every answer of a guarded route gets `Cache-Control: no-store` and `Vary`, whether your handler, your `errors` function or the server makes it, unless your program set them, and `serve` refuses to start if a cookie-guarded `POST`, `PUT`, `PATCH` or `DELETE` route isn't under `.same_origin()`, which refuses unsafe requests from other sites with 403. `.cors(origins: ["https://app.example"], credentials: true)` answers preflights.

## Serving

`serve(routes: routes(), state: () => open_db(path)?, errors: respond, port: o.port)`:

- `workers: 0` (the default) is one process per core, each making its own state; workers share no application state. Keep 0 unless you've measured on the target machine with the load generator on other cores.
- Read the port with `process.options()` rather than writing it into the program; `address: "0.0.0.0"` is the default.
- Set SQLite's WAL mode once before serving, so workers read while one writes (recipe `library_api`).
- SIGTERM or SIGINT stops the workers and `serve` returns.
- A panic in a handler answers that request 500, ends its worker and starts a new one; its other connections are closed. A worker that keeps crashing waits up to a second before it starts again. Fail with an error, not a panic, for bad input.
- A worker holds at most 64 MiB of requests read and answers not yet sent, for all its connections. Past that, a request is answered 503 with `retry-after: 1`, also when its answer (a large JSON body) wouldn't fit (files are sent from disk and don't count); while the budget is mostly held, clients that stop reading or sending are dropped first. Serve large downloads from a proxy or CDN in front.
- `max_in_flight` (1–1024 parked handlers per worker, default 1024) and `handler_timeout_ms` (default 30000) bound handlers that sleep. A public server sets a short timeout and limits clients in front of it.
- A port in use fails with `AddressInUse`. `listen_workers(address, port, workers: 0)?` binds first (learn the port chosen for port 0), then `serve(…, listener: w)`.

Lower-level forms: `serve(listener, handler)`, `serve_count(l, n, handler)`, and `serve_workers(address, port, workers, setup)` with a plain `fn(Request) -> Response`.

## OpenAPI, without running

`openapi(routes, title: "Tasks")` is the OpenAPI 3.1 description of a table, written when compiling. `fastc docs --openapi app.fc` prints it for the routes `app.fc` passes to `serve`, from checking alone:

@cmd docs --openapi guides/todo_api.fc --pretty --lines=40

## Forms and actions

`input: NewTodo = r.form()?` reads an `application/x-www-form-urlencoded` body as the type, with the decoders JSON uses. [std.action](../std/action.html) ties a form to a session: put `action.field(action.token(key, session.value))` in the form, and `action.read(r, key, session.value)` refuses another site's form and a missing, expired or other-session token.
