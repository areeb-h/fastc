# ADR 0068: UI execution boundaries, handler effects and server actions

- **Status:** Sections 1–3 accepted and implemented 2026-12-14. Sections
  4–9 are accepted as direction only: each is accepted in its own revision
  of this ADR, with measurements where it says so, before its code.
- **Date:** 2026-12-14
- **Builds on:** [ui-design.md](../ui-design.md) (UI0–UI7),
  [ui-grammar.md](../ui-grammar.md), the conservative transitive effects of
  `crates/check/src/effects.rs` (`function_effects`), ADR 0053
  (capabilities), ADR 0061 (visibility rules for API views).

## Context

Interactive views first ran in the browser: the compiler translated a
checked subset of Fastc to JavaScript per view. They now run on the
native server: state travels in the URL through one page-wide GET form,
each `on.click` names a handler, and the server runs it and renders again
(ui-grammar.md, "Interactive views"). Pages work without JavaScript, and an
optional fixed script updates them in place.

A review accepted that direction and asked for two things before more
features: execution semantics that never change implicitly, and handler
safety that does not rest on documentation. Fastc has no compatibility
obligations yet, so they are fixed now.

## Decision

### 1. Execution boundaries are explicit and permanent

| Declaration | Where its code runs |
|---|---|
| `view` | server: native rendering; with `state`, native handlers |
| `server view` | server, stated explicitly (may hold state) |
| `client view` | browser-local execution (reserved) |

`client view` is rejected with a precise diagnostic until browser-local
execution exists. The compiler never moves a view across the boundary:
where code runs decides latency, determinism, failure modes and which
data can be exposed. Facts report `execution` and `interactive`
separately.

### 2. Handlers are checked to compute view state only

Handlers run on GET requests, which browsers, crawlers and prefetchers
repeat and which carry no CSRF protection. Each handler is lowered to its
own function, `ui__handler_<View>_<n>`, from the parameters, state and
derived values it reads to the state it writes. After defunctionalization
the checker runs the existing transitive analysis (`function_effects`)
and refuses a handler that may:

- write output (`print`, logging);
- call C (`extern`: files, network, SQLite, processes, clocks, randomness);
- call a function value the analysis can't resolve.

Pure Fastc functions, string and array operations, and lambdas resolved by
defunctionalization are allowed, transitively. Unknown effects are
refused, never trusted. Fastc has no global mutable state, so a handler's
only writes are its own locals, which become the returned state.

This is deliberately conservative: a pure C function (a hash) is refused
until C functions declare effects (section 9). Changes to stored data
belong in server actions (section 5).

### 3. Guards are not authorization

A handler runs only when its button would be rendered and enabled (the
enclosing `if` conditions and `not disabled`). That stops crafted URLs
from pressing buttons the user can't see; it does not authorize anything.
Authorization is a server action's own explicit check.

### 4. Browser-local execution (direction)

Restore the generator of commit `dc69984` behind `client view`, sharing
the typed UI IR, the `fastc-html-1` schema, component semantics and
security validation with server views. Keep transactional updates and
targeted DOM operations; no virtual DOM. Integers: browser code checks
every result against ±(2^53−1) and fails the transaction rather than
lose precision; a view whose initial values or parameters exceed that
range is a compile error or a run-time refusal, never a rounding.

### 5. Hybrid composition (direction)

A server view may contain client views; the opposite is not allowed (a
client view can't run server code). Only values of scalar types and
records of them that are not `Secret`, not marked by a visibility rule
and not `Money` without an explicit format cross into a client view. They
are serialized into the client view's root as typed JSON and checked
again by the compiler's facts. Component identity is the view's path plus
loop keys. A server re-render keeps a client view's local state when its
identity and serialized parameters are unchanged, and resets it
otherwise, in both cases visibly in facts. No implicit network calls.

### 6. Server actions (UI6, direction)

`action Name(input: T) -> R fails E` declares a POST endpoint: typed
JSON or form input, validated before the body runs; CSRF tokens bound to
the session; explicit authorization through std.http's route guards
(a `Viewer` value), never UI visibility; idempotency keys for operations
that must not repeat; structured errors; one database transaction per
action where it touches one; request size and time limits. Actions are
the only UI path to stored data.

### 7. State tiers (direction)

| Tier | Carried by | For |
|---|---|---|
| URL state (today) | query fields | filters, pagination, shareable UI |
| browser-local | client views | ephemeral, instant interactions |
| server session | an authenticated store keyed by session | wizard steps, drafts |
| application data | the database, through actions | everything that matters |

Signed state is not confidential state. Secrets never appear in URLs,
HTML attributes, generated JavaScript, logs or facts; `Secret` can't be
state.

### 8. Transport (direction)

Measure before changing: full pages (today), fragments of the views whose
inputs changed (the IR has the dependency information), and structured
patches. Choose by measured latency, bandwidth, CPU, memory and
complexity. No persistent connection or virtual DOM by default.

### 9. Effects beyond UI (direction)

Let `extern` declarations state their effects (`pure`, `reads`, `writes`,
`network`), so the same analysis can admit pure C functions in handlers,
check server actions' declared effects, and give agents and optimizations
the same facts.

## Consequences

- A handler that needs I/O fails to compile, with a diagnostic naming the
  reason and pointing to server actions.
- Generated handler functions appear in HIR and C output; they are
  ordinary, small functions.
- Benchmarks against React, Svelte, SolidJS, HTMX and LiveView are a
  qualification step (page size, compressed JS, browser and server
  CPU/memory, latency at several RTTs, throughput, failed and repeated
  interactions, JavaScript disabled). No performance claim is made until
  they exist.
