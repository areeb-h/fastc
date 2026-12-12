# ADR 0061 — Identity and authorization: who asks, and what they may see and do

- **Status:** Accepted 2026-12-12. Slices 1 to 3 implemented, experimental.
- **Date:** 2026-12-12
- **Builds on:** ADR 0057 (routes, guards with `through`, cookies,
  `same_origin`), ADR 0058 (generics, error sets), ADR 0060 (views, its
  section 9).

## Context

An API decides three things about every request: who is asking
(authentication), whether they may do what they ask (authorization), and
what of the answer they may see. Frameworks spread these across
middleware, policy classes, attributes and serializer hooks, joined by
convention: Laravel's `auth` middleware, Gates and Policies, and
`when()` in API Resources; ASP.NET's `[Authorize(Roles = …)]`; Spring
Security's filter chain and `@PreAuthorize` expressions.

What goes wrong in practice, and what each costs:

- **A route served without its check.** The middleware is a list beside
  the route; leaving it out compiles and runs (broken access control is
  first in the OWASP Top 10, 2021).
- **A field sent to the wrong person.** Visibility is decided in
  serializer code that nothing ties to the viewer, so a new field, or a
  view reused on another route, sends what it shouldn't.
- **Mass assignment.** Input binding fills every field the client sends,
  so a user sets their own `role`.
- **Secrets in responses and logs.** A record holding a password hash or
  a token is printed or encoded whole.
- **Weak primitives.** Tokens from a non-cryptographic random source,
  `==` on secrets (a timing leak), passwords hashed with a fast hash.
- **A shared cache serves one person's answer to another,** because a
  response that depends on who asked doesn't say so.

fastc already has the pieces that make most of these type errors rather
than conventions. ADR 0057's guards change a table's state type, so a
handler taking `Authed` can't be served without the guard that makes one.
ADR 0060's views are the only shape a response has. This ADR adds what is
missing: the cryptographic primitives, a typed identity, policies, field
rules that need a viewer to encode, input rules that refuse, and secrets
that can't leave.

Nothing here names a user, a role or a permission. Those are the app's
types. The compiler checks that rules are applied; what the rules say is
ordinary code.

## Decision

### 1. `std.crypto` and `std.auth`: the primitives, done once and right

```fastc
import std.auth.{token, hash_password, verify_password, sign, unsign, Secret}
import std.crypto.{same, sha256, hmac_sha256, blake2b, argon2id, hex}

t = token()                                   # 32 random bytes, base64url
h = hash_password(input.password)             # Argon2id, PHC string
ok = verify_password(input.password, user.password_hash)
cookie = sign(key, "user:42", lasts: 86400)  # seconds
value = unsign(key, cookie)                   # str?, none if forged or expired
```

- `std.crypto` holds the algorithms as functions of their own, for any
  use: `random_bytes(n)`, `same`, `sha256`, `hmac_sha256`,
  `blake2b(data, size:)`, `argon2id(password, salt, memory_kib:, passes:,
  lanes:, size:, secret:, data:)`, with `hex` and `unhex` for digests.
  The byte functions also take a `str`. Parameters an algorithm can't
  work with fail with `CryptoError`. `std.auth` is built on it.
- `token(bytes: int = 32) -> str`: from the operating system's
  cryptographic source (`getrandom`), base64url without padding.
- `hash_password(p: str) -> str` and `verify_password(p: str, hash: str)
  -> bool`: Argon2id (RFC 9106) with OWASP's minimum parameters
  (19 MiB, 2 passes, 1 lane), written as a PHC string so the parameters
  travel with the hash. `needs_rehash(hash) -> bool` says when they have
  changed, so a login can upgrade the stored hash.
- `sign(key, value, lasts:)` and `unsign(key, signed) -> str?`:
  HMAC-SHA256 over the value and its expiry, for stateless session
  cookies and links. A key is a `Secret[[byte]]` (section 5) of at
  least 32 bytes, checked when it is made.
- `same(a: str, b: str) -> bool`: comparison in constant time, for
  anything secret. Comparing a `Secret` with `==` is a compile error
  pointing at `same`.
- These are in the C shim (`std/crypto.c`), with SHA-256, HMAC, BLAKE2b and
  Argon2id implemented from their specifications and tested against the
  RFC and NIST vectors. No library is linked: the compiler and its std
  stay self-contained, as with std.http.

Rate limiting login attempts, multi-factor authentication, OAuth and
OpenID Connect are left for later ADRs; they are built on these.

### 2. An identity is a type the app defines, made by a guard

```fastc
type Role = Member | Officer | Compliance | Admin

type Viewer(db: Db, user: User, role: Role)

fn signed_in(db: Db, session: Cookie) -> Viewer fails AuthError | SqlError {
    if let id = unsign(key(), session.value) {
        user = users.find(db, id.to_int() catch 0)?
        return Viewer(db: db, user: user, role: user.role)
    }
    fail Unauthorized
}

fn routes() -> [Route[Db, SqlError]] = [
    auth.routes().mount("/auth"),
    tasks.routes().mount("/tasks").through(signed_in),
].flatten()
```

- **Guards read the request like handlers.** A guard's parameters after
  the state come from the request by the same rules as a handler's (ADR
  0057 section 2a): `session: Cookie`, `authorization: Header`, or the
  new `token: Bearer`, which reads `Authorization: Bearer …`. The
  compiler checks a `through(guard)` call as it checks `get(…)`, and
  writes its adapter. A guard taking `(S, Request)` still works. A
  guard's missing required credential is answered with 401, not 400. A
  guard that can't fail refuses nothing, and is an error.
- **`AuthError = Unauthorized | Forbidden(reason: str)`** in std.http,
  beside `Bearer` and `through`. The adapter the compiler writes for a
  guard or a handler answers it where it's raised: `Unauthorized` with
  401 and a `WWW-Authenticate` header naming the scheme the guard reads
  (`Bearer`, `Cookie name="session"` or `Header name="x-api-key"`), as
  RFC 9110 requires, and `Forbidden` with 403, both problem responses.
  Its other errors go on to the table's `errors` as before, so tables
  and `errors` functions don't list `AuthError`. (Answering it in
  `handle` was the first plan, but `handle` is generic over the error
  set and can't pick one member out of it.) A guard passed as a
  function value isn't checked, and its `AuthError` goes to `errors`.
- **Handlers that need an identity take it as their state**, so serving
  one without the guard is a type error (already true by ADR 0057).
  Nothing marks routes public: a route outside `through` is public, and
  that is visible in the table.

### 3. Policies are functions; `allow` applies one to routes

```fastc
fn can(v: Viewer, p: Permission) -> bool = match v.role {
    Admin => true
    Compliance => p == ReadRisk or p == ReadAudit
    Officer => p == ReadRisk
    Member => false
}

fn admin_routes() -> [Route[Viewer, SqlError]] = [get("/users", users.list), delete("/users/{id}", users.remove)]

fn routes() -> [Route[Viewer, SqlError]] = admin_routes().mount("/admin").allow(v => v.can(ManageUsers))
```

- Roles and permissions are the app's sum types, and the mapping between
  them is a `match`, checked for exhaustiveness. Ownership, tenancy and
  attributes are more parameters: `fn can_edit(v: Viewer, t: Task) ->
  bool = t.owner == v.user.id or v.can(EditAny)`.
- `allow(routes, rule: fn(S) -> bool) -> [Route[S, E]]` in std.http
  refuses requests whose identity fails the rule with 403 before the
  handler runs. The rules are kept on the route (`Route.rules`) and
  checked by `handle`, or after the guard that makes the state.
- A check that needs the resource stays in the handler, where the
  resource is: `if not v.can_edit(task) { fail Forbidden(reason: "not yours") }`.
  A policy that can only be enforced after a lookup is not hidden in a
  route attribute that can't see it.

### 4. Field rules: a view with rules can't be sent without its viewer

```fastc
type UserView(id: int, name: str, email: str, risk_score: int, note: str)
    json(case: camel, visible: [email: owner_or_admin, risk_score: reads_risk, note: admin])

fn owner_or_admin(v: Viewer, u: UserView) -> bool = v.user.id == u.id or v.role == Admin
fn reads_risk(v: Viewer) -> bool = v.can(ReadRisk)
fn admin(v: Viewer) -> bool = v.role == Admin

fn show(v: Viewer, id: int) -> Response fails SqlError = json(200, view(users.find(v.db, id)?), viewer: v)
```

- `visible: [field: rule]` names a function per field, taking the viewer,
  or the viewer and the view itself (for ownership). Every rule in a type
  takes the same viewer type, checked where the type is declared.
- The encoder of a type with rules, or holding one, takes the viewer:
  `json(status, value, viewer: v)`, `encode(value, viewer: v)`. Sending
  one without `viewer:` is a compile error naming the field and its
  rule. A handler returning such a view as data is sent with its state as
  the viewer, so its state must be the viewer type, again checked.
- A field the rule refuses is left out, as `omit_none` leaves out an
  empty optional. Its type is unchanged: the view still says what the
  field is when present, and the OpenAPI schema marks it not required,
  with `x-visible` naming the rule.
- `only:` (ADR 0060 section 7) treats a hidden field as unknown, with
  the same 400 message, so a client can't learn what it isn't shown.
- A `json(…)` clause may start on the line after the fields, indented,
  which long rule lists need. The parser and formatter learned that in
  this slice.
- For `only:`, a field whose rule takes the value too is a key the
  viewer can name, since it is shown for some values; a rule taking the
  viewer alone decides it. Generic code can't name a viewer, so a view
  with rules reaching `encode` through it sends none of its ruled
  fields.
- Fields decided while building the view (ADR 0060 section 3) remain
  the way to compute a value per viewer; `visible:` is for hiding, and
  can't be forgotten when the view is reused.

### 5. Input rules refuse; secrets can't leave

```fastc
type UpdateUser(name: str?, email: str?, role: Role?) json(deny_unknown, writable: [role: admin])

fn update(v: Viewer, id: int, input: UpdateUser) -> UserView fails SqlError
```

- `writable: [field: rule]` on an input view: a body setting a field
  whose rule refuses the viewer is answered 403 naming the field, not
  quietly ignored. The viewer is the handler's state, checked as in
  section 4. `decode(text, viewer: v)` does the same outside a route.
- `Secret[T]` in std.auth holds a value that can't be sent, printed or
  compared with `==`. It isn't `Data` (ADR 0056), so a record holding
  one can't be encoded, and so neither can a view spreading it by
  mistake (spreading takes fields by name and type: a `Secret[str]`
  doesn't become a `str`). `print` and interpolation show `Secret(…)`.
  `.reveal()` gives the value, so each use is visible in the code. Rows
  (ADR 0056) read a column into a `Secret` like any other type.

```fastc
type User(id: int, email: str, password_hash: Secret[str], role: Role)
```

### 6. Answers that depend on who asks say so

- A response encoded with `viewer:`, or answered by a route behind a
  guard reading a `Cookie`, `Header` or `Bearer` credential, gets
  `Cache-Control: private` and `Vary` naming that credential's header,
  unless the handler set them. A shared cache then can't serve one
  viewer's response to another.
- `serve` refuses to start, with a message naming the routes, if a guard
  reads a cookie credential for routes taking `POST`, `PUT`, `PATCH` or
  `DELETE` that aren't under `same_origin()` (ADR 0057), since cookies
  are sent with other sites' requests. It is checked when serving, the
  first point where the composed table is known.

### 7. The API's description includes its security

A route behind a guard carries the guard's scheme into its OpenAPI
operation (ADR 0060 section 8): `Bearer` as an HTTP bearer scheme, a
cookie or header as an API key there, with 401 and 403 responses. `through`
adds them at run time, so `openapi(routes)` describes the table as
served, as it does for `mount`. A handler failing with `AuthError` lists
401 and 403 itself.

## Order of implementation

1. `std.auth` primitives: `token`, `same`, SHA-256 and HMAC with
   `sign`/`unsign`, Argon2id with `hash_password`/`verify_password`/
   `needs_rehash`, each against published test vectors; `Secret[T]`.
2. Guards checked like handlers, `Bearer`, `AuthError` answered 401/403
   with `WWW-Authenticate`, `allow`, the OpenAPI security of section 7.
3. `visible:` with `viewer:`, its compile errors, `only:` and OpenAPI;
   the clause on its own line.
4. `writable:`, and section 6's headers and `serve` check.

## Implementation

Slice 1, implemented 2026-12-12, experimental (`std_modules.auth` in
`capabilities-v1.json`):

- `std/crypto.c`: `getentropy` in chunks, comparison in constant time,
  SHA-256, HMAC-SHA256, BLAKE2b and Argon2id (version 0x13, any lanes,
  computed one after another), the Argon2id memory cleared before it is
  freed. `std/crypto.fc` exports them (`random_bytes`, `same`, `sha256`,
  `hmac_sha256`, `blake2b`, `argon2id`, `hex`, `unhex`, `CryptoError`).
  Checked against FIPS 180-4's three examples, RFC 4231 cases 2 and 6,
  RFC 7693's `abc`, the empty input and BLAKE2b-256 of `abc`, and RFC
  9106's Argon2id vector with its secret and associated data, in golden
  `crypto`; the same vectors pass under ASan and UBSan in a C harness.
  19 MiB and 2 passes take about 19 ms (WSL2, GCC 13, -O2).
- `std/auth.fc`: `token`, `new_key`, `key_of` (base64url text
  of at least 32 bytes, else `KeyError`), `key_text`, `sign(key, value,
  lasts:)` and `unsign` (base64url value, expiry, HMAC; a key shorter
  than 32 bytes panics), `hash_password`, `verify_password` and
  `needs_rehash` over PHC strings. Parsing is strict, so each value has
  one spelling: canonical unpadded base64 only, and the parameters
  exactly `m=…,t=…,p=…` within 1 GiB, 16 passes and 16 lanes.
- `Secret[T]`: not data (so `encode`, `json` and data routes refuse
  what holds one), refused by `==` and `!=` and by the `Eq` constraint,
  its field read only inside std.auth (`.reveal()` elsewhere), not spread
  into another record, and printed as `Secret(…)` wherever it is, by the
  runtime's opaque-type printing. Golden `auth`.
- Golden `std_auth_fuzz`: 3000 edited signed values and 400 edited
  password hashes, each refused or unchanged. Golden `err_auth`.

Slice 2, implemented 2026-12-12, experimental:

- `crates/check/src/guard.rs`: a `through` call with a guard named is
  checked as a route is, its parameters read by the rules of ADR 0057
  section 2a (a body refused), and its adapter takes the route's `run`
  and `allow` rules and passes the state on through `route_pass`. An
  `AuthError` from a guard or handler is caught in the adapter, where its
  members are known: returned as `denied`'s 401 or 403, the other
  members raised again. The result is `[Route[S, E | F]]`, `F` the
  guard's errors without `AuthError`.
- std.http: `Bearer` (missing: 401), `AuthError`, `allow`, `Route`'s
  `security` and `rules` fields, `openapi`'s `security`,
  `securitySchemes` and 401 and 403 responses. Percent-decoding and
  media types moved to std/http.c to keep std/http.fc under 1000 lines.
- Golden `guards`: bearer and cookie guards, a guard failing with
  another error, a handler and `allow` answering 403, the OpenAPI
  document; under ASan and UBSan in its debug run. Golden `err_guards`.

Slice 3, implemented 2026-12-12, experimental (`field_rules` in
`capabilities-v1.json`):

- The parser reads `visible: [field: rule]` and a clause on the next
  line, which the formatter indents. `crates/check/src/json_options.rs`
  resolves each rule in the type's module and checks it takes the viewer,
  or the viewer and the type, and returns `bool`, every rule one viewer
  type; a skipped field, an unknown field and two rules for a field are
  errors.
- `crates/check/src/viewer.rs`: `encode`, `encode_only`, `json_keys` and
  std.http's `json` with `viewer:` call their copies `encode_for`,
  `encode_only_for`, `json_keys_for` and `json_for`; a type with rules,
  or holding one, sent without a viewer or with a viewer of another type
  is an error naming the field and its rule. A data handler's view is
  sent with its state, which must be the viewer type.
- `crates/check/src/derive.rs` writes the copies taking the viewer: a
  field with a rule is a member only when the rule accepts, parts holding
  rules get the viewer through std.json's `_for` pieces, and without a
  viewer a field with a rule is left out.
- OpenAPI: a field with a rule isn't required and carries `x-visible`
  naming its rule.
- Golden `visible`: three viewers over a view and a page of views,
  ownership, `only:`, the generic path, a guarded data handler, the
  OpenAPI schema. Golden `err_visible`.

## Consequences

- An app's access rules are its guards, its policy functions and its
  view rules: ordinary code, each checked to be applied where it must
  be. Forgetting a guard, a viewer or a rule's refusal is a compile
  error; what a rule decides is tested like any function.
- std gains its first cryptography. It is small (hashes, a MAC, a
  password hash, a random source) and tested against vectors, but it is
  security code: its slice gets its own review, fuzzing of `unsign` and
  `verify_password` on hostile input, and a sanitizer run. As of slice 3
  the vectors, the fuzzing and the sanitizer runs are done; an
  independent review and a measurement of the constant-time comparison
  are not, so std.crypto is not yet for production secrets. Login rate
  limits, session revocation and TLS are an app's or a proxy's, outside
  this ADR.
- Argon2id costs about 19 MiB and tens of milliseconds per login by
  design; `serve_workers` bounds how many run at once by core count.
- Exit checks: vector tests for SHA-256, HMAC-SHA256, BLAKE2b and
  Argon2id; goldens for a guard reading a cookie and a bearer token, 401
  with `WWW-Authenticate`, 403 from `allow` and from a handler, a view
  with rules for two viewers, `only:` naming a hidden field, a refused
  `writable:` field, a `Secret` refused by `encode` and `==`, the cache
  headers, the `serve` check; error goldens for a view sent without
  `viewer:`, rules taking different viewer types, a rule naming no
  function.

## Rejected alternatives

- **Role annotations on handlers** (`@authorize(Admin)`): a second
  language beside the code, unable to see the resource, and checked only
  if the framework remembers to read it. Guards and `allow` are values
  the type checker follows.
- **Roles built into the compiler**: every app's model differs (roles,
  permissions, tenants, relationships). Rules as functions cover all of
  them; the compiler checks that they are applied, not what they mean.
- **Ignoring unwritable fields in input**: the client is told nothing,
  and a bug looks like success. Refusing is visible and testable.
- **Hiding fields by building a different view per role only**: still
  supported, and right when shapes differ a lot, but a single view with
  rules can't be sent to the wrong viewer by reusing it on another route.
- **Linking OpenSSL or libsodium**: both are excellent, but a link
  dependency for four primitives goes against std's self-contained
  build; the primitives are small and specified exactly.
- **A query language for authorization (Rego, Cedar)**: powerful for
  organizations with central policy; an app's rules in its own language
  are checked by its own compiler. An external engine can still be
  called from a guard or policy function.
