# ADR 0062: Foundations before libraries

- **Status:** Accepted 2026-12-13, after review. Slices 1 to 5
  implemented (experimental). Slice 2 (`without_constraints`) Preview
  since ADR 0070; slices 1 and 3 (`sealed_and_opaque`,
  `literal_types`) Preview since ADR 0070 batch 4, 2026-12-18, with
  ADR 0113's module contract.
- **Date:** 2026-12-13

## Context

ADRs 0056 to 0061 built a web stack quickly, and each step taught the
compiler about one library by name:

- `Secret` is recognised by name in the checker
  (`crates/check/src/extern_fn.rs` `is_secret_type`, `record.rs`), so
  another type that mustn't be sent or printed needs another exception.
- `viewer:` calls are redirected by function name (`viewer.rs`'s
  `WRITERS`), route handlers, guards and `allow` are found through
  std.http's names (`http_fn`, eleven call sites), and std.json's
  generated functions are templates whose bodies say "written by the
  compiler".
- `fastc docs --openapi` builds the program and runs it with
  `FASTC_OPENAPI=1` so that `serve` prints the document: anything before
  `serve` runs too, opening databases, reading secrets, migrating.
- OpenAPI's version is the literal `"3.1.0"` in `std/http.fc`; the other
  formats fastc speaks have their versions in comments or nowhere.
- A check that std.sqlite's SQL is constant text, written after ADR 0061
  and set aside, named `exec`, `run` and `query`, and tracked text
  through helpers by analysis. It caught interpolated SQL, SQL passed
  through helpers and SQL functions passed as values, but `std.postgres`
  or process commands would each need it again.
- Anyone can construct any type, so a handler taking a `Viewer` proves a
  guard ran only by convention (ADR 0061, Hardening).

Each works and is tested. Together they mean every library costs
compiler changes and every security rule is one module's special case.

## Decision

Five mechanisms, each replacing special cases that exist today, with
the syntax below. A type's options follow its fields, where `json(…)`
already goes, so a declaration still reads left to right: name, fields,
who may build and read it, what it can't do, how it's sent.

```fastc
export type Money(minor: int, currency: Currency) sealed
export type SigningKey(bytes: [byte]) sealed opaque without(Encode, Decode, Eq, Hash)
export type Secret[T](value: T) opaque without(Data, Eq, Hash)
export type Sql(text: str) sealed opaque literal
export type Viewer(user: User, role: Role) sealed without(Encode, Decode)
```

### 1. `sealed` and `opaque`: who may build a type and who may look inside

Two independent words, each meaning "only in the module that declares
it". Neither costs anything at run time: they are checks.

| Outside the module | `sealed` | `opaque` |
|---|---|---|
| `T(…)`, positional or named | refused | allowed |
| `T(...other)`, a spread into `T` | refused | allowed |
| `t with (field: …)` | refused | refused |
| decoding a `T` (`decode`, a body, later a row) | refused unless `json(check: f)` | refused |
| encoding a `T` (`encode`, a result) | allowed | refused |
| `t.field`, `T(field:)` patterns, spreading from `t` | allowed | refused |
| passing, returning, storing, `==` if `Eq` | allowed | allowed |
| `print(t)`, `"{t}"` | its fields | `T(…)` |

- `sealed` keeps an invariant: every `Money` was made by a function of
  its module, so it was checked there. `with` would make one without the
  check, so it is refused too; the module exports the changes it allows
  (`fn plus(a: Money, b: Money) -> Money fails MoneyError`).
- A sealed type can still come from JSON when its clause names a
  function of its module that checks a decoded value:
  `json(check: valid)` with `fn valid(m: Money) -> str?`, giving the
  reason one is refused. Decoding calls it on every value, nested ones
  too, and its reason is the decoder's `JsonError`, so a body's 400.
  (Amended 2026-12-19, below: it may give std.json's `Refusal` instead,
  naming the field.)
- `opaque` hides the representation: fields, patterns, printing, and
  JSON both ways: outside its module an opaque type isn't data, so a
  generic `[T: Data]` function refuses it too.
  `Secret` is opaque but not sealed: anyone may make one, only std.auth
  reads it, through `reveal`.
- Generic code obeys the same rules for the type it's copied with:
  outside its module an opaque type lacks `Encode` and `Decode`, and a
  sealed type without a check lacks `Decode` (section 2), so a generic
  `[T: Decode]` or `[T: Data]` function of another module refuses it.
- A sealed `Viewer` proves the value came from a guard's module, not
  that it belongs to this request; keeping it from outliving the request
  is section 6's.

### 2. `without(…)`: what a type can't do, named by its constraints

Fastc's constraints already name what types can do: `Eq`, `Ordered`,
`Hash`, `Show`, `Data`. A type gives some up with `without(…)`:

- `Data` splits into `Encode` (written as JSON) and `Decode` (read from
  JSON); `[T: Data]` stays and means both. `Store` (written to and read
  from a database column) joins when rows do (ADR 0056 section 3), so a
  password hash can be stored but never sent: `without(Encode, Decode)`.
- A type without `Eq` refuses `==` and can't be a map key without
  `Hash`; a generic function needing what a type gave up refuses it, with
  the same message as any missing constraint.
- **It spreads outward.** A record, variant, tuple, array, optional, map
  or generic copy holding a type without `Encode` has no `Encode` either:
  `[Secret[str]]`, `Page[Secret[str]]` and `{str: Secret[str]}` can't be
  sent, as a record holding a `Secret` can't be today.
- `Secret` becomes ordinary std.auth code with the line shown above, and
  `is_secret_type` and its uses are deleted in the same change.

### 3. `literal`: text that came from the source, as a type

A sealed type marked `literal`, with one `str` field (amended: first, with
defaults for any others), accepts a string
literal without holes where it's expected, from any module:

```fastc
rows = db.query("SELECT id FROM users WHERE email = ?", [Text(v: email)])?   # a literal: an Sql
rows = db.query("SELECT id FROM users WHERE email = '{email}'", [])?          # refused: it has a hole
sql: Sql = if newest then "… ORDER BY id DESC" else "… ORDER BY id"           # both literals: an Sql
fn find(db: Db, sql: Sql) -> [[Value]] fails SqlError = db.query(sql, [])?    # helpers just take an Sql
```

- The guarantee is carried by the type, so helpers, function values
  (`fn(Db, Sql, [Value])`) and generics keep it with no analysis. The
  set-aside check, which needed whole-program tracking and refused
  function values, is replaced, not revived.
- Text built at run time isn't an `Sql`. The module that owns the type
  exports the one door, named for what it trusts:
  `fn trusted(text: str, reason: str) -> Sql` in std.sqlite. Trusting SQL
  doesn't trust a shell command or HTML: each is its own type
  (`Command`, `Html`), with its own door, found with a search.
- Safe composition is the owning module's functions over its type
  (`where`, `order_by` taking columns from a sealed list), written in
  fastc when std.postgres needs them, not in the compiler.
- A later ADR may let a literal type take holes as bound parameters
  (`"… WHERE id = {id}"` becoming `?` and a value); until then a hole is
  refused. [ADR 0083](0083-native-data.md) (proposed) keeps holes refused
  and binds values in `sql { … }` blocks with `$x` instead.

### 4. Built-ins declared in std, and an API model the compiler builds

- **Built-ins** (amended 2026-12-13, before slice 4). Two forms, both
  allowed only in std modules:

  | Declaration | Implementation | The compiler |
  |---|---|---|
  | `fn f(…) { … }` | fastc | treats it as any function |
  | `builtin fn f(…) { … }` | fastc | knows it: calls it from code it writes, or checks calls to it |
  | `fn f(…) = builtin` | the compiler | writes it, per type |
  | `extern … { fn f(…) }` | C | calls it |

  ```fastc
  export fn encode[T: Encode](value: T) -> str fails JsonError = builtin
  builtin fn route_body[T: Data, V](r: Request, method: str, viewer: V) -> Body[T] { … }
  export builtin type Response(status: int, headers: [(str, str)] = [], body: [byte] = [])
  ```

  The amendment: most of what the compiler recognises are std.http and
  std.json helpers with real bodies that generated code calls, which
  `= builtin` couldn't mark; and std.http's types (`Response`,
  `Request`, `Route`, …) are recognised too, so `builtin` also prefixes
  a type. A `builtin fn` compiles exactly as without the word.
- **The registry.** `crates/check/src/builtins.rs` lists each known
  declaration once: a typed identity (`Known::RouteBody`,
  `KnownType::Response`), its std module and name, its parameter
  count, and whether std or the compiler implements it. The checker
  resolves marked declarations to identities once, after modules are
  loaded, and checking, lowering, route analysis and the API model use
  the identities. Refused: `builtin` outside std (a package can't
  claim one, and a user function named `encode` is just a function), a
  marked declaration the registry lacks, the wrong form or parameter
  count, and a registry entry whose std module is loaded without it.
  A unit test reads the embedded std and checks the registry against
  it both ways. The registry exists only in the compiler.
- **The API model.** From route tables it can follow (built from
  function calls and constant expressions, as `route_clash.rs` already
  reads them), the checker builds one model: routes, parameters and
  their sources, bodies, results, schemas, security, field rules,
  errors. Values, not JSON text.
- `fastc docs --openapi` writes the model without running the program,
  so it needs no database or secret. A table it can't follow is an
  error naming where. The OpenAPI writer, a JSON Schema writer, a later
  client generator and security reports are consumers of the same model.

### 5. Every external format has a version, in one place

- `fastc docs --openapi` writes 3.1.0 by default; `--openapi 3.1` names
  it, and each supported version is one writer from the model of section
  4 and one golden. Adding 3.2 adds a writer.
- `capabilities-v1.json` gains `formats`, each with its version and the
  file implementing it: OpenAPI and its JSON Schema dialect, JSON (RFC
  8259), HTTP (RFC 9110, 9112), problem details (RFC 9457), cookies (RFC
  6265), PHC strings with Argon2 `v=19`. Changing one follows ADR 0043,
  as fastc's own versioned contracts (diagnostics JSON, the package
  lock, the capabilities file) already do.

### 6. Scoped values: a requirement, decided in its own ADR

Transactions, cursors, a viewer for one request, revealed secret bytes
and tenant-scoped connections must not outlive their scope: returned,
stored or captured by a function run later. That needs ownership
analysis this ADR doesn't decide. It is recorded as a prerequisite:
no database transactions, tenant-scoped connections or secret memory
before an ADR on scoped values, which should infer scopes where it can
rather than ask for lifetime annotations. ADR 0066 (direction accepted) would meet
this with the shared ownership analysis (ADR 0067, accepted, slice O5)
and regions.

## Slice 1 as implemented

- `sealed` and `opaque` follow a record's fields, in either order, on
  the line or starting the next; elsewhere they are names. A sum type
  takes neither yet: its variants are its construction.
- Every row of section 1's table is refused with its own message, in
  `tests/golden/err_sealed.fc` against `modlib/money.fc`, and
  `sealed.fc` runs the allowed side: reading fields, matching, encoding,
  `json(check:)` refusing a negative amount with its position.
- Printing an opaque value shows `T(…)` in its own module too: the
  printer has no module.
- `Secret` is `opaque` in std.auth; its field and spreading refusals,
  and the name lookup marking it opaque, are gone.

## Slice 2 as implemented

- `Encode` and `Decode` are constraints, and `Data` is both: std.json's
  and std.http's writers take `[T: Encode]`, its readers `[T: Decode]`,
  and a handler's result needs `Encode`, its body `Decode`.
- `without(…)` follows a record's fields or a sum type's variants,
  beside `sealed` and `opaque`, and takes `Encode`, `Decode`, `Data`,
  `Eq` and `Hash`. `Ordered` isn't given up, since records have no
  order. (`Show` wasn't either, at first. ADR 0063 added `Log` and
  `Show`.)
- What a type gives up here is its `without(…)`, and outside its module
  `Data` when opaque and `Decode` when sealed without a check; a type
  holding it through fields, variants, arrays, optionals, maps, tuples
  or type arguments lacks the same, and a message names the type held
  and why (`tests/golden/err_without.fc`, `without.fc`).
- std.auth's `Secret` is `opaque without(Data, Eq, Hash)` (ADR 0063 slice 1 adds `Log`);
  `is_secret_type`, `holds_secret` and the checker's std.auth module
  are deleted, and no compiler code names `Secret`. Its `==` message is
  the general one; the timing reason moved to its declaration's comment.
- The slice 1 call-site JSON checks are replaced by the constraints.
- `Store` waits for rows (ADR 0056 section 3).

## Slice 3 as implemented

- `literal` joins `sealed`, `opaque` and `without(…)`; a literal type
  must be sealed, with one `str` field and no type parameters. Amended
  2026-12-14 (ADR 0083 DB1): the `str` field comes first and every other
  field has a default, which a literal fills; std.sqlite's `Sql` became
  `Sql(text: str, params: [Value] = [], refused: str = "")` so a `sql`
  block carries its bound values.
- Where one is expected (an argument, a declared local, a result, both
  branches of an `if`), a string literal without holes becomes one, in
  any module; a string with holes is refused, naming the module's
  functions making one from a `str`, and so is a `str` value.
- std.sqlite: `export type Sql(text: str) sealed opaque literal`, and
  `exec`, `run` and `query` take it. `trusted(text: str, reason: str)`
  is the one door; its reason isn't checked, only written where a
  search finds it. Every literal call site compiles unchanged; the two
  that built SQL at run time moved, one to a helper taking `Sql`, the
  statement-cache test to `trusted`.
- Function values and helpers keep the guarantee because it is a type:
  `fn(Db, Sql, [Value])` refuses a `str` (`tests/golden/err_literal.fc`,
  `literal.fc`). The set-aside analysis is not revived.
- An `Sql` is a one-field record: the generated C passes a struct where
  it passed a string, with no extra work at run time.

## Slice 4 as implemented

- The parser takes `builtin fn`, `builtin type` (after `export` when
  exported) and `= builtin` alone as a body; `builtin` is a name
  anywhere else, and `= builtin` alone on its line is always the mark.
- `crates/check/src/builtins.rs`: `Known` (97 functions: std.json's
  compiler-written conversions and the pieces they call, std.http's
  route functions, readers, adapters and `json`), `KnownType` (std.http's
  eight types), each entry's module, name, parameter count and
  implementation. Overloads are told apart by parameter count:
  std.http's `json(status, value, only)` is `Known::Json` and `r.json()`
  is `Known::ReadJson`.
- Resolution runs once, after modules are loaded. The checker's
  `http_module` and `json_module`, `http_fn`, `http_type`,
  `http_type_named`, `http_ty_with`, `http_call`, `route_clash`'s
  `http_named`, `viewer.rs`'s name-keyed `WRITERS` and `is_writer`,
  `ROUTE_FUNCTIONS`, and derive's name-keyed helper table are deleted;
  no checker code finds a std declaration by name.
- Found by the change: `http.get(…)` through the module name wasn't a
  checked route, since the name test ran only on unqualified calls; the
  identity is tested on both paths now (`tests/golden/std_qualified.fc`).
- std.json's nine compiler-written functions are `= builtin`; their
  placeholder bodies, which failed with "written by the compiler", are
  gone, and a copy the compiler doesn't write panics saying so.
- The generated C of the HTTP and JSON goldens is byte-identical to the
  previous compiler's apart from source line numbers, which moved with
  the shorter std.json.
- Refused, with tests: `builtin` in a program or a local module
  (`tests/golden/err_builtin.fc`, `modlib/claims.fc` claiming `encode`
  and `Response`), `builtin fn … = builtin` (a parser test), and in
  std a mark the registry lacks, the wrong form or count, or an entry
  left unmarked, the last checked by `the_registry_and_std_agree`
  against the embedded std. Executable caches are keyed by the
  compiler's bytes, which hold std and the registry.
- Not done: a generic function as a value (`write = json.encode`)
  stays refused, as before; wrap it in a lambda.

## Slice 5 as implemented

- `crates/check/src/api.rs`: the model, values not JSON (routes,
  parameters, bodies, responses, schemas, security), each route's
  operation recorded where it's checked, keyed by the call making it.
- `crates/check/src/openapi.rs`: one writer per version
  (`OpenApiVersion::V3_1`); the output of the four OpenAPI goldens is
  byte-identical to the run-time writer it replaces.
- `openapi(routes, title:, version:)` is `= builtin`: the checker
  follows the table with `route_clash.rs`'s reader, now also through
  `through`'s checked form (`route_through`, whose schemes it reads),
  and puts the document in the program as a constant. Refused: a table
  it can't follow, and a title or version that isn't written out
  (`tests/golden/err_openapi.fc`).
- `fastc docs --openapi [3.1] app.fc` checks the program and writes the
  model of the table passed to `serve`; nothing is built or run. std's
  `fastc_http_describe`, `FASTC_OPENAPI` and `serve`'s describing branch
  are gone, and `Route` no longer carries `doc` and `schemas`.
- The table reader now follows guarded tables, so duplicate routes
  behind `through` are refused when compiled too.
- `capabilities-v1.json` lists `formats` with their versions and files;
  a unit test checks the OpenAPI versions against the writers and that
  every file named exists. fastc's own contracts (diagnostics JSON,
  the lock, the capabilities file) keep their existing versions.
- A root route is written as `/`; the run-time writer wrote it as an
  empty path.

## Exit checks (ADR 0070, 2026-12-15)

This ADR had none, so no slice could be promoted. They are written from
each slice's decision, with their state at `3313d0d` and the fixtures
added by ADR 0070. Every slice also has a formatter test in
`crates/syntax/tests/fmt_constructs.rs`.

- **Slice 1, `sealed_and_opaque`:**
  - every row of section 1's table refused outside the module with its
    own message, each refusal pinned to its line
    (`tests/golden/err_sealed.fc` with `modlib/money.fc`): positional,
    named and spread construction of a sealed type; `with` on a sealed
    type and on an opaque one; changing a field; reading, matching and
    spreading an opaque one; decoding and encoding;
  - the allowed side runs, and `json(check:)` refuses a decoded value
    with its reason (`sealed.fc`);
  - an opaque value prints as `T(…)`.
- **Slice 2, `without_constraints`:**
  - `without(…)` takes `Encode`, `Decode`, `Data`, `Eq`, `Hash`, and
    ADR 0063's `Log` and `Show`. Anything else, `Ordered` included, is
    refused;
  - what a type gives up spreads through records, arrays, maps and
    generic copies (`Page[Secret[str]]`), and `==`, `!=` and map keys
    are refused (`err_without.fc`, `without.fc`);
  - `Log` and `Show`: ADR 0063's exit checks.
- **Slice 3, `literal_types`:**
  - a string literal without holes is accepted where a literal type is
    expected: an argument, a result, both branches of an `if`
    (`literal.fc`);
  - its boundaries: the empty literal, and doubled braces, which are
    text (`literal.fc`'s `Tag`);
  - refused: a declaration that isn't sealed with a `str` field first, a
    literal with holes, a `str` value, and a `str` through a function
    value of a literal parameter type (`err_literal.fc`).
- **Slice 4, `std_builtin_declarations`:**
  - `builtin` outside std refused (`err_builtin.fc` with
    `modlib/claims.fc`);
  - the registry and std agree both ways (the unit test
    `the_registry_and_std_agree` in `crates/check/src/builtins.rs`);
  - `builtin` stays an ordinary name elsewhere (a parser unit test in
    `crates/syntax/src/parser.rs`);
  - `http.get` through the module name is checked as a route
    (`std_qualified.fc`).
- **Slice 5, `static_api_model`:**
  - the OpenAPI document written when checking, with no run
    (`openapi.fc`, and `docs_openapi_describes_the_served_table_without_running_it`
    in `crates/cli/tests/std_http.rs`);
  - a table it can't follow, and a title or version that isn't written
    out, refused (`err_openapi.fc`);
  - its boundaries: a table with no routes, and a route at the root,
    written as `/` (`openapi_bounds.fc`).

### Batch 4: slices 1 and 3 without a std module (2026-12-18)

The fixtures above import `std.json`, `std.http`, `std.sqlite` or
`std.sql`, all experimental, so the slices couldn't be Preview by
ADR 0070's rule that no Preview item depends on an experimental one.
`tests/golden/modlib/seal.fc` declares a sealed `Amount`, an opaque
`Badge`, a sealed opaque `Pass` and a sealed literal `Tag`, importing
nothing, and the checks are met again with it:

- **Slice 1:** every refusal outside the module, pinned to its line:
  named, positional, qualified and spread construction, `with`, a
  changed field, reading, matching and spreading an opaque type,
  building a sealed opaque one (`err_sealed_module.fc`); the allowed
  side, an opaque value printed as `T(…)` (`sealed_module.fc`); a
  record of the importer holding both, spread and rebuilt, and a
  `mut` sealed value replaced whole (`sealed_module_bounds.fc`).
  Decoding, encoding and `json(check:)` act through std.json and
  follow its level (`sealed.fc`, `err_sealed.fc`).
- **Slice 3:** a literal as an argument, a declared local, an array
  element, a result and both branches of an `if`, with the empty
  literal, doubled braces and a raw string (`literal_module.fc`); a
  declaration not sealed or without its `str` field first, holes, a
  `str` value, the constructor and `with` refused
  (`err_literal_module.fc`). `Sql`, `trusted` and a `str` through a
  function value follow std.sql and function values (`literal.fc`,
  `err_literal.fc`).

"Its own module" is the file declaring the type (ADR 0113 section 8).

## Amendment (2026-12-19): a check names the field it refuses

A `str` reason refuses the whole value, so its `JsonError` had `field`
empty and a form couldn't say which input was wrong (trial finding,
docs/next-batches.md 6.11). A check may now be `fn f(value: T) ->
Refusal?`, std.json's `export builtin type Refusal(field: str, message:
str)`. Its error is a `JsonError` with that `field` (the key as sent)
and `message`, at the value sent for that key when the body or form
has one, else at the record. `-> str?` is unchanged. The direct path
reruns on a refusal, as before, so both paths give the same error.

- Rejected: field-level checks (`json(check: [qty: positive])`). They
  can't express a rule across fields (an end after a start), and a
  second form of `check:` with its own signatures adds more than one
  std type does.
- Rejected: reading a field name off the front of a `str` reason. A
  message's wording would change its meaning.
- Tests: tests/golden/json_check_field.fc (form through `handle`, JSON
  and `decode_form`, and a `str` check beside it), err_sealed.err (the
  help names both forms).

## Order of implementation

1. `sealed` and `opaque`, every row of section 1's table with a negative
   test, `json(check:)`, and the docs' `Viewer` examples made `sealed`.
2. `without(…)`, `Encode` and `Decode`, outward spreading; `Secret` moved
   onto them and `is_secret_type` removed.
3. `literal`, with std.sqlite's `Sql` and `trusted`.
4. `= builtin` and its table, removing the name lookups listed above.
5. The API model, `fastc docs --openapi` without running, versioned
   writers, and `formats` in the capabilities file.

Each slice deletes the special cases it replaces in the same change,
keeps the goldens of the behaviour it moves passing unchanged, and
shows no change in the generated C of programs that don't use it.

## Not in this ADR

- Scoped values (section 6), PostgreSQL, secret providers, encryption,
  masking, capability types for permissions, crypto providers and
  resource budgets: each a later ADR built on these.
- Worker restarts (ADR 0048): backing off when one slot keeps crashing
  and reporting crash counts are a follow-up there. A panicking request
  isn't recovered from: unwinding through C and std state isn't safe.

## Consequences

- A library can enforce what std.auth and std.sqlite enforce without a
  compiler change, and the guarantees survive helpers and function
  values because they are types.
- Fewer places in the compiler know std's names, and those that do are
  listed in one table.
- `fastc docs --openapi` can run in CI with no secrets.
- Breaking only where a module opts in: a type marked `sealed` or
  `opaque` stops being built or read elsewhere, and std.sqlite's SQL
  parameters become `Sql`, which every literal already is.

## Rejected alternatives

- **Keep adding special cases.** Fastest per feature; the reason for
  this ADR.
- **A `restrict(…)` list separate from constraints.** Two vocabularies
  for what a type can do; `without(…)` reuses the constraint names
  generic code already uses.
- **`private` before the fields.** It reads as if the fields were
  private and doesn't say which of building or reading is meant; two
  words after the fields do.
- **Tracking constant text by analysis** (the set-aside check). It
  worked, but needed whole-program propagation, refused function values
  and lost the guarantee in generic code; a type keeps it everywhere.
- **Annotations on any declaration.** A general attribute system is
  larger than these needs and harder to keep checked.
