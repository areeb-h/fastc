# HTTP application foundation

The design direction this records was approved; the APIs below are its
proposal, not what runs. What runs is `std.http`
([ADR 0046](../adr/0046-std-http.md)), served from one process or one per
core ([ADR 0048](../adr/0048-http-workers.md)), with typed route values
(`get`, `post`, `Route[S, E]`) from
[ADR 0057](../adr/0057-router.md), guards from ADR 0061 and views
from ADR 0060, all experimental. Where this document and those ADRs
differ, the ADRs hold.
No HTTP keywords. Routes are immutable typed values composed using ordinary
functions. Start with explicit bindings, not handler-name conventions.

    import std.http.{routes, get, post, resource, serve}
    import app.users
    import app.auth
    import app.pages
    import app.config

    fn main() fails {
        app = routes([
            get("/", pages.home),
            routes([
                resource("/users",
                    list: users.list,
                    find: users.find,
                    create: users.create
                ).use(auth.required)
            ]).prefix("/api/v1")
        ])
        serve(app, port: config.port)?
    }

Named ordinary arguments, route values in `std.http` and resource expansion
are future features. Resource expansion exposes only explicitly supplied operations.
Handler adapters must explicitly identify path, body, query and dependency
sources; never infer authority from a parameter name. A middleware provider
must establish the exact required nominal capability; authentication is not
authorization. Middleware order is outer-to-inner in declared order; no
effectful reordering. Error-to-status mapping is explicit and exhaustive.

## First route subset (historical: the analysis helper this describes was replaced by the compiler's route checks, ADR 0057)

Absolute ASCII paths, root / or nonempty slash-separated segments. Literal
segments contain ASCII alphanumeric, underscore, hyphen, dot or tilde, excluding
dot and dot-dot segments. A whole segment :name binds one nonempty segment;
names are ASCII identifiers, unique within a pattern. No wildcard, percent
escape, query, fragment, trailing slash or implicit normalization. Limit 4096
bytes and 64 segments. Exact method and segment count determine overlap;
two patterns overlap if every pair of segments can match the same value.
Reject overlapping same-method routes rather than silently choosing precedence.
This deliberately restrictive subset can expand via a versioned contract.
Runtime request normalization and decoding are not implemented by this helper.
Reject unsupported targets until their semantics are specified.

## Delivery

1. Route pattern analysis and conflict tests; integrate with resolved typed
   route graph only after function identity and module contracts are validated.
2. Bounded TCP and HTTP/1.1 runtime, initially loopback only, explicit limits,
   deadlines, close-on-exec, strict framing, no ambiguous lengths, no TLS
   implementation from scratch. Reject unsupported protocol features.
3. Typed handler adapters, explicit dependency and error mapping, static route
   dispatch, bounded JSON decoding, static assets confined to a declared root.
4. Structured I/O concurrency, cancellation, backpressure, TLS via reviewed
   library, deployment and observability. No implicit external authority.
5. Generate route inspection and OpenAPI from the same resolved graph; bounded
   revision-bound machine output. Specialize only verified static plans.

Exit milestone: serve a real frontend and typed API, with malformed-input,
resource-limit, cross-module, authorization and integration tests. Compare
equivalent workloads with Go/Rust/Helix and Laravel, including CPU, RSS,
latency, binary size, build time and agent task success. No performance or
security superiority claim until measured. Testing remains deferred per owner.

## Modern HTTP research baseline (2026-12-09)

- RFC 10008 (June 2026), https://www.rfc-editor.org/info/rfc10008/:
  QUERY is safe and idempotent, with typed request content. Support QUERY
  alongside GET and POST; require valid Content-Type, advertise Accept-Query,
  and implement its cache rules before enabling caching. No automatic POST
  fallback; compatibility must be tested across clients and intermediaries.
  Enforce safe business effects transitively, allowing specified incidental
  effects. Unknown foreign effects are not proof of safety.
- RFC 9112 and RFC 9931 (March 2026), https://www.rfc-editor.org/info/rfc9112/
  and https://www.rfc-editor.org/info/rfc9931/: strict framing, reject ambiguous
  lengths, close on framing errors, reject unsupported upgrades and CONNECT.
  Review errata and updates before protocol implementation.
- RFC 9111, https://www.rfc-editor.org/info/rfc9111/: explicit cache policies,
  Vary, validators and conditional requests; no shared caching of private
  responses by default. QUERY keys must account for content and media type.
- RFC 9113/9114: transport-neutral handler model; HTTP/2 and HTTP/3 via
  reviewed implementations after HTTP/1.1. No homegrown TLS or QUIC.
- RFC 9457, https://www.rfc-editor.org/info/rfc9457/: typed public problem
  responses, redact internal errors and secrets.
- OpenAPI 3.2.1 (September 2026), https://spec.openapis.org/oas/v3.2:
  generate QUERY, querystring and streaming contracts from resolved endpoints.
  Explicit compatibility exports; never silently omit unsupported operations.

## Framework research and proposed extensions

FastAPI https://fastapi.tiangolo.com/tutorial/query-params-str-validations/
and ASP.NET https://learn.microsoft.com/en-us/aspnet/core/fundamentals/minimal-apis:
typed extraction with explicit source wrappers (proposed Path[T], Query[T],
Body[T], Headers[T], Cookies[T], Form[T]). Reject duplicate scalar fields,
malformed encoding and ambiguous source bindings; distinguish missing from
empty; bound decoded bytes, fields and nesting. Specify list repetition and
unknown-field policies. No new HTTP grammar. Generic syntax is provisional.

Axum https://github.com/tokio-rs/axum/blob/main/axum/CHANGELOG.md:
typed state; use explicit providers with lifetime and authority contracts.
Laravel 13 https://laravel.com/php/docs/routing and
https://laravel.com/php/docs/13.x/pagination: resource composition, QUERY,
cursor pagination with unique stable ordering. Bind opaque authenticated
cursors to tenant, filters and ordering; no arbitrary client SQL.
SQLx https://docs.rs/sqlx/latest/sqlx/macro.query.html: checked SQL and offline
metadata. Explicit schema refresh, no build-time network by default, bound
parameters, explicit execution and transaction boundaries; preserve SQL null
and collation semantics. No hidden lazy loading or N+1 queries.

Future streams: SSE, WebSocket, NDJSON, upload/download with bounded queues,
deadlines, cancellation and cleanup. Generated clients and compact agent
endpoint descriptions share the same versioned resolved graph. No new syntax
or runtime support is claimed by this research addition.

## Static route table slice

The checker helper route_table validates explicit path binding names, same-method
conflicts and aggregate budgets (1024 routes, 1 MiB text, 64 bindings per route).
Methods are case-sensitive GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS, QUERY.
Other methods are unsupported in this subset; no implicit HEAD or OPTIONS
registration yet. Protocol safety/idempotence metadata is not evidence of
handler behavior. Handler IDs remain opaque until integration with resolved HIR.
No request parser, dispatch, effect enforcement or networking is provided here.
Pairwise conflict detection is bounded but quadratic; measure before replacing
with an indexed algorithm. Tests added, execution deferred.
