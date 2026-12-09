# HTTP application foundation

Design direction approved; APIs below are proposed, not executable today.
No HTTP keywords. Routes are immutable typed values composed using ordinary
functions. Start with explicit bindings, not handler-name conventions.

    import std.http.{routes, get, post, resource, serve}
    import app.users
    import app.auth
    import app.pages
    import app.config

    fn main() -> ! {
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

Named ordinary arguments, stored handlers and resource expansion are future
features. Resource expansion exposes only explicitly supplied operations.
Handler adapters must explicitly identify path, body, query and dependency
sources; never infer authority from a parameter name. A middleware provider
must establish the exact required nominal capability; authentication is not
authorization. Middleware order is outer-to-inner in declared order; no
effectful reordering. Error-to-status mapping is explicit and exhaustive.

## First route subset (implemented analysis helper, not wired into compiler)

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
