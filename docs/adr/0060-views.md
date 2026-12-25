# ADR 0060 — Views: the shape of what an API sends and takes

- **Status:** Accepted 2026-12-12. Implemented, experimental (steps 1 to 5).
- **Date:** 2026-12-12
- **Builds on:** ADR 0055 (defaults, `with`, spreading), ADR 0056 (data
  types, `std.json`), ADR 0057 (routes, responses), ADR 0058 (generic
  types).

## Context

ADR 0056 encodes any data value, so a handler can send a domain record as
it is. That is the mistake APIs make most: the record gains a
`password_hash` or an internal flag, and the API sends it. Frameworks
answer with a transformation layer. Laravel's API Resources are the best
known: a class per model whose `toArray()` builds the response, with
`when()` for conditional fields, `whenLoaded()`, `mergeWhen()`, resource
collections with pagination metadata, and `additional()` for extra
top-level keys.

What that layer gets right: the response shape is written once, apart
from the model, and conditional fields are explicit. What it gets wrong,
and what a compiler can do better:

- **Nothing checks it.** `toArray()` returns an array; a typo in a key, a
  field renamed in the model, or a value of the wrong type is found by a
  client. The response shape is a convention, not a type.
- **It is easy to bypass.** Returning the model instead of the resource
  sends every attribute that isn't in `$hidden`: safety is opt-out.
- **It only goes one way.** Input needs a second layer (Form Requests)
  with its own rules, which can disagree with the output shape.
- **Its shape is invisible to tools.** API documentation is written by
  hand or recovered by reflection at run time.
- **It costs a pass per field at run time:** arrays built, then encoded.

ADR 0056 rejected attributes on fields for its first version ("renaming
and skipping fields are real needs; they come after the defaults are
settled"). Defaults are settled; this is that follow-up, and more.

## Decision

### 1. A view is a record

```fastc
type User(id: int, email: str, password_hash: str, admin: bool, created: int)

type UserView(id: int, email: str, created: int)
```

A view is an ordinary data type, so everything ADR 0056 does applies: it
encodes and decodes, and its encoder is generated straight-line code.
What it sends is exactly its fields: a field that isn't in the type can't
be sent, so safety is opt-in. There is no view keyword or base class.

### 2. Building a view from a record: spreading across types

```fastc
fn view(u: User) -> UserView = UserView(...u)
fn view(t: Task) -> TaskView = TaskView(...t, url: "/tasks/{t.id}", owner: view(t.owner))
```

`T(...value, fields)` today copies a record of the same type. It is
extended to any record: each field of `T` not written out is taken from
the field of `value` with the same name, which must exist and have the
same type, or the error names the field. Fields of `value` that `T`
doesn't have are left behind. A field with a `visible:` rule is taken
only by a type with a rule for it (ADR 0061 section 4). Written-out fields compute, rename or
convert (`created: u.created.to_iso()`).

The check is at compile time, so renaming a field of `User` that a view
uses is an error at the view, not a missing key in a client.

### 3. Conditional fields are optionals

```fastc
type UserView(id: int, email: str, admin: bool?) json(omit_none)

fn view(u: User, me: User) -> UserView = UserView(...u, admin: if me.admin then u.admin else none)
```

Laravel's `when(cond, value)` is `if cond then value else none` into an
optional field, typed and visible in the view's declaration, with the
type option `omit_none` leaving such fields out instead of writing
`null`. Nested views (`whenLoaded`) are optional views.

### 4. Field and type options for JSON

Options follow the type, in one `json(…)` clause, so the declaration is
the whole contract:

```fastc
type TaskView(id: int, title: str, created_at: str, internal_note: str = "") json(case: camel, omit_none, skip: [internal_note], rename: [title: "name"])
```

- `case: camel` (or `kebab`, `pascal`; `snake` is the default, as
  written) changes every key; `rename` names one key exactly.
- `omit_none` leaves out optional fields that are `none`; without it
  they are `null`. Absent and `null` both decode as `none`.
- `skip` leaves a field out of encoding; decoding gives it its default,
  so a skipped field must have one.
- `deny_unknown` makes decoding refuse keys the type doesn't have
  (useful for input; the default ignores them).
- Every option is checked when compiled: an unknown field in `skip` or
  `rename`, two keys that end up the same, or a skipped field without a
  default is an error at the clause.
- Options change only the generated code, never run-time checks of a
  description.

### 5. Collections and envelopes are generic types

```fastc
type Page[T](data: [T], next: str?, total: int) json(omit_none)

fn list(db: Db, cursor: str = "") -> Page[TaskView] fails SqlError {
    rows: [Task] = db.all("SELECT … WHERE id > ? LIMIT 50", cursor)?
    Page(data: rows.map(view), next: next_cursor(rows), total: db.one("SELECT count(*) FROM tasks")?)
}
```

Laravel's resource collections, `additional()` and pagination wrapping
are one generic record (ADR 0058); an API defines its envelope once, in
its own vocabulary, and every endpoint's type says it uses it.

### 6. The same type takes input

A handler parameter of a data type is read from the JSON body (ADR 0057
section 2b), with the same options. An input view lists what a client may
set: `type NewTask(title: str, due: str?) json(deny_unknown)`. Mass
assignment can't happen, because fields not in the view aren't read.
Validation beyond types (lengths, ranges) is a later ADR.

### 7. Sparse fieldsets, checked

```fastc
fn show(db: Db, id: int, fields: [str] = []) -> Response fails Missing = json(200, find(db, id)?, only: fields)
```

`only:` limits encoding to the named keys at run time (JSON:API's
`?fields=`). A name the type doesn't have is a 400 problem response; a
field outside the view still can't be sent, so run-time flexibility
can't widen what is exposed.

### 8. The API's description comes from the types

`fastc docs --openapi app.fc` writes an OpenAPI 3.1 document from the
route table (ADR 0057: methods, paths, parameters and their types,
headers, cookies) and the views each handler takes and returns, with the
JSON options applied. It can't drift from the code, because it is
generated from what the compiler checked.

### 9. Roles, later

Views already vary by viewer: an optional field filled for some roles
(section 3), or one view per audience (`UserView`, `AdminUserView`)
chosen by the handler. When an authentication and authorization ADR
gives requests an identity with roles, a field may say who sees it,
`json(visible: [admin_note: admin])`, and the generated encoder takes
the identity and leaves the field out for others. The compiler can
then check that every role named exists and that a route's guard
provides the identity a view needs. Nothing here depends on that ADR:
it adds an option to the clause, not a new kind of type.

[ADR 0061](0061-authorization.md) is that ADR (accepted; `visible:` and
`writable:`, its slices 3 and 4, implemented; it chose `no-store` over
`private`). It was to
weigh, as proposals rather than decisions:
permissions rather than roles alone (`visible: [risk_score:
can(ReadRisk)]`), so ownership, tenant and attribute rules are ordinary
functions of the identity and the value; the same for input views
(`writable:`), refusing a field the caller may not set rather than
ignoring it; a way to keep domain records that hold secrets from being
sent whole by mistake; and `Vary` or `Cache-Control: private` on
responses whose fields depend on who asks, so a shared cache doesn't
serve one viewer's response to another.

## Order of implementation

1. Spreading across types (section 2), with its errors.
2. `json(…)` options (section 4) and `omit_none` (section 3), in the
   generated encoders and decoders.
3. `only:` (section 7).
4. Body parameters by type, with ADR 0057 section 2b (section 6).
5. `fastc docs --openapi` (section 8).

## Implementation

Steps 1 and 2, implemented 2026-12-12, experimental (`views` in
`capabilities-v1.json`):

- `T(...value, fields)` with `value` of another record type takes each
  field not written out from `value`'s field of that name; a missing
  field falls back to `T`'s default, else it is an error naming the
  field, as is a field of another type. The value is made once, first.
- The `json(…)` clause follows a record's fields or a sum type's
  variants: `case`, `rename`, `skip`, `omit_none`, `deny_unknown`, and
  since ADR 0061 `visible`, each checked where the type is declared
  (`crates/check/src/json_options.rs`). It may start on the next line.
  The generated encoders and decoders use each field's key; a skipped
  field decodes as its default. `json` stays an ordinary name elsewhere.
- Goldens `views` (a role-dependent field, a nested view, every option
  both ways, a sum type) and `err_views`.
- `deny_unknown` reports the offset of the unknown member's value.

Step 4, implemented 2026-12-12: a data-typed last parameter of a
`post`, `put`, `patch` or `query` handler is its JSON body, decoded with
its type's options, and a handler may return a data value, sent as 200
JSON (ADR 0057's implementation section, golden `bodies`).

Step 3, implemented 2026-12-12: std.json's `encode_only(value, names)`
and `json_keys(value)` are written by the compiler, for a record, or an
array or optional of records, per item; `json(status, value, only:
fields)` refuses a name that isn't one of the type's keys (its JSON key,
after `case` and `rename`; skipped fields aren't keys) with 400, and
takes names repeated (`?fields=id&fields=title`) or comma-separated
(`?fields=id,title`). No names sends the whole value. Golden
`sparse_fields`.

Step 5, implemented 2026-12-12: each checked route carries its OpenAPI
operation, written by the compiler from the handler (parameters with
their places and types, the body, the result, 400 and 415 when they can
happen) and the JSON Schemas of its types with their `json(…)` options
(`crates/check/src/openapi.rs`). std.http's `openapi(routes, title:,
version:)` puts them under the paths the table serves, so `mount` and
`through` are included and the description is of what is served.
`fastc docs --openapi app.fc` runs the program with `FASTC_OPENAPI` set,
and `serve` prints `openapi(routes)` instead of serving; code before
`serve` runs as usual. `QUERY` routes appear as `x-query`, which OpenAPI
3.1 has no operation for. A handler returning a `Response` is described
as `default`; the errors a table's `errors` function turns into
responses aren't described. Golden `openapi`.

Amended 2026-12-13 by [ADR 0062](0062-foundations.md) slice 5: the
compiler follows the table and writes the document when compiling.
`openapi(routes, title:, version:)` is a constant, and a table it can't
follow (filtered, built in a loop) is refused. `fastc docs --openapi
[3.1] app.fc` checks the program and nothing runs, not even what comes
before `serve`. Routes no longer carry `doc` and `schemas` at run time.

## Consequences

- An API's contract is its view types: reviewed in one place, checked at
  every use, and documented by the compiler.
- Sending a domain record directly still works (it is data); a project
  that wants the rule can lint for routes returning non-view types later.
- Exit checks: goldens for spreading across types (missing field, wrong
  type, extra field left behind), each JSON option both ways, conditional
  fields, a generic envelope, `only:` with an unknown name; error
  goldens for each refused option; the OpenAPI output validated against
  the 3.1 schema for the router golden.

## Rejected alternatives

- **A resource class with a method building a map** (Laravel): unchecked
  keys and types, opt-out safety, one direction only.
- **Annotations on the domain record** (`#[serde(skip)]` on `User`):
  one record then serves storage and every API at once; separate views
  let `/admin` and `/public` send different shapes of the same record.
- **Structural "pick" types** (`Pick<User, "id" | "email">`): shorter,
  but a view usually also renames and computes, and a named type is what
  the API documentation and error messages should show.
- **Run-time field selection without a view** (GraphQL-style): the
  flexibility of section 7 is enough for REST APIs, without a query
  language or its cost.
