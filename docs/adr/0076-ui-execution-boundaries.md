# ADR 0076: UI execution boundaries, handler effects and server actions

- **Status:** Sections 1–3 accepted and implemented 2026-12-14. Section 4
  (browser-local execution) and the scalar subset of section 5 accepted
  and implemented 2026-12-14, replacing the earlier plan to restore a
  Fastc-to-JavaScript generator. Section 6 (server actions) accepted and
  implemented 2026-12-14 as standard-library functions rather than new
  syntax. Sections 7–9 are accepted as direction only: each is accepted
  in its own revision of this ADR, with measurements where it says so,
  before its code.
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
| `client view` | server for the first rendering, then the browser (section 4) |

The compiler never moves a view across the boundary:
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

### 4. Browser-local execution

A `client view` runs the program's own compiled code in the browser. The
first attempt translated a subset of Fastc to JavaScript per view (commit
`dc69984`). That was a second implementation of the language, with its
own integer, string and formatting semantics to keep equal, and a subset
the checker had to police. It is not restored. Instead:

- **One implementation.** The browser build is the native backend's C for
  the same checked program, compiled for wasm32 (`fastc ui wasm`, and
  `fastc ui assets --client`). Integers are 64-bit, overflow is checked
  and panics, strings are the runtime's UTF-8 strings, and floats print
  through the same code, exactly as on the server. No precision is lost:
  no value passes through a JavaScript number.
- **A freestanding C library.** `runtime/wasm` replaces the system libc:
  a bump allocator in linear memory, buffered standard output and error,
  and `printf`-family formatting whose floats are the exact decimal value
  rounded half to even, with a correctly rounded `strtod`. A test builds
  an oracle program natively and for wasm32 and requires the same bytes
  (about 50,000 random and edge-case doubles, long decimal strings,
  integers and strings). There is no file, network, clock or process.
- **A generated entry.** The build replaces `main` with one that reads a
  client view's name and its local request from standard input, decodes
  the parameters by declared type (a missing or malformed one is an
  error), renders the view and prints its markup.
- **A fresh instance per event.** The enhancement script instantiates the
  module for each event, writes the request into it, runs it, and reads
  the markup back. Nothing outlives an event, so memory is not reused
  across interactions and a failure can't leave state behind. A trap, a
  panic, a non-zero status, oversized output or markup that is not exactly
  the named view's root changes nothing on the page; the error goes to
  the console. Successful output updates the view's root in place (the
  same morph as server views; no virtual DOM).
- **Local state, never the URL.** The server renders a client view with an
  empty local request, so its state starts at the initial values. The root
  (`data-fc-client`, `data-fc-params`) holds the parameters; state lives
  in fields marked `data-fc-field`, outside the page's state form, and
  buttons are `type="button"` with `data-fc-event`. Guards (`if`,
  `disabled`) are re-checked inside the module, as on the server.
- **Checked effects.** The whole view, handlers included, compiles into one
  generated function (`ui__client_<View>`) that the checker holds to the
  handler rule of section 2: no output and no call whose effects can't be
  established, transitively. C functions don't exist in the browser build.
- **Boundary rules.** Parameters must be `int`, `bool` or `str`: they are
  written into the page in the open (facts list them under
  `public_in_page`). `Secret` and records can't cross. A client view must
  have state; it can't render a view that keeps server state or another
  client view; it may be rendered any number of times, each root separate.
- **Without JavaScript** a client view shows its server rendering and does
  not react. Pages that must work without JavaScript use server views.
- **Content Security Policy.** Compiling WebAssembly needs
  `script-src 'wasm-unsafe-eval'`; no `unsafe-eval` and no inline script.
- **Toolchain.** Building client views needs a C compiler and linker for
  wasm32: `clang --target=wasm32` and `wasm-ld` by default, or those that
  `FASTC_WASM_CC` and `FASTC_WASM_LD` name (the site's build falls back to
  zig's, pinned by hash). Builds are reproducible and name source files
  relative to the program's directory.

The size of the module is a cost to measure (section 8 and the
benchmarks below): the site's dashboard module is about 86 KB before
compression, nearly all of it the runtime and std.html, shared by every
client view of a file.

### 5. Hybrid composition (scalar subset implemented)

A server view may contain client views; the opposite is not allowed (a
client view can't run server code). Implemented: values of `int`, `bool`
and `str` cross into a client view as a query string in its root. A
server re-render of the page leaves each client view's subtree and local
state alone when its root's view and parameters are unchanged; when the
parameters change, the view renders again locally from the new
parameters and its current state (if that fails, the server's rendering
is used and local state resets). Identity is the root's position among
its siblings and its view name. No implicit network calls.

Direction: records of scalars, not `Secret`, not marked by a visibility
rule and not `Money` without an explicit format, serialized as typed JSON
and checked again by facts; identity by the view's path plus loop keys.

### 6. Server actions (implemented in the standard library)

The earlier direction was a new declaration, `action Name(input: T) -> R
fails E`. Fastc doesn't add it. Typed routes, guards, `allow` rules,
`writable:` rules and typed errors already cover most of an action; the
missing pieces are small, independent library functions that any route
can use. A developer gets them by importing std.http, std.action and
std.sqlite, and the compiler gains no syntax. An action is an ordinary
POST route:

```fastc
type Transfer(to: str, amount: int, once: str) sealed json(check: valid)

fn send(app: App, r: Request, session: Cookie) -> Response {
    input: Transfer = action.read(r, app.key, session.value) catch e => return form_again(e)
    transaction(app.db, d => apply(d, input)?) catch e => return form_again(failed(e))
    redirect("/accounts")
}
```

| Concern | Where | How |
|---|---|---|
| Typed input | std.json `decode_form`, std.http `form`, `form_for`, `form_fields` | An `application/x-www-form-urlencoded` body is read as the type it goes to, by the same compiler-written decoders JSON uses. `check` functions and `writable:` rules apply. Numbers use JSON's grammar (no `+`, `inf`, `nan`). An unchecked box is `false`, a repeated name is an array, and an empty optional is none. A nested record can't be read from a form. A form holds at most 1000 fields, and each error names its field (`FormError(field, message)`). |
| Mass assignment | the checker's existing viewer check | `form`, `decode_form` and `action.read` refuse a type with `writable:` rules unless they are given the viewer (`form_for`, `decode_form_for`, `action.read_for`). This is the rule `decode` already follows, extended to the new readers through the same registry of known std functions (`crates/check/src/builtins.rs`, `viewer.rs`). A type holding a `Secret` can't be read from a form at all. |
| Forged requests | std.action `read`, `allowed`, `token`, `field` | A form from another site is refused (`Sec-Fetch-Site`, else `Origin`), as `same_origin` refuses one. The form must also carry `fc-token`: std.auth `sign` over a MAC of the session, made with a key derived from the application's key, for a limited time (two hours by default). The page never shows the session id. A missing, expired, forged or other-session token is a `FormError` on `fc-token`: nothing changes, and the form is shown again with a fresh token. |
| Authorization | std.http `through`, `allow` | Unchanged. Guards and rules run before the handler. Whether a page shows something never decides what an action may do. |
| All or nothing | std.sqlite `transaction` | `BEGIN IMMEDIATE`, then the body, then `COMMIT`. A failure passed up with `?` drops a guard value whose drop rolls back, so no path leaves a transaction open, and the body's typed errors pass through unchanged. |
| Once only | std.sqlite `claim` | A key the form carries (std.auth `token`) is recorded in `fastc_claims` inside the same transaction. A repeat (a double click, a reload, a retry after a timeout) finds it and does nothing. A failed action records nothing. |
| Errors | std.http `problem`, `FormError` | A JSON client gets RFC 9457 problems; a browser gets the form again with each field's message. |
| No repeats on reload | std.http `redirect` (303) | After success the browser loads the result with GET. |
| Limits | std.http | Body and header sizes and per-request time are bounded by the server; forms by their field count. |

Actions work with JavaScript turned off: the browser posts the form and
follows the redirect. The enhancement script intercepts only the page's
state form, so an action's form is never sent as an event.

Not done yet: actions submitted in place by the enhancement script,
session storage (state tier 3), and signing-key rotation for action
tokens (`auth.unsign` already takes several keys).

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

As implemented: a server view can't `bind` the `value` of a
`type: "password"` input, or of one whose `autocomplete:` literal is
`"current-password"`, `"new-password"` or `"one-time-code"` ("a server
view can't bind `value` of a password field: its state travels in the
page's URL"). A client view may: its fields stay in the page's DOM and
reach only its WebAssembly build, never a URL or the state form. The check
reads the field's declared type, not where values flow. It does not see a
secret revealed into a `str` parameter and copied into state (as an initial
value or by a handler), which then travels in the URL, or a password field
named by hand inside a `form(method: "get")`, which the browser submits in
the query string.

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
- Client views add a build-time dependency on a wasm32 C toolchain and a
  `'wasm-unsafe-eval'` CSP source; files without client views need
  neither.
- The browser runs exactly the code the server runs, so a client view
  can't diverge from its server rendering, and a fix to the runtime fixes
  both.
- Benchmarks against React, Svelte, SolidJS, HTMX and LiveView are a
  qualification step (page size, compressed JS, browser and server
  CPU/memory, latency at several RTTs, throughput, failed and repeated
  interactions, JavaScript disabled). No performance claim is made until
  they exist.
