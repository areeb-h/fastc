# ADR 0068: UI execution boundaries, handler effects and server actions

- **Status:** Sections 1–3 accepted and implemented 2026-12-14. Section 4
  (browser-local execution) and the scalar subset of section 5 accepted
  and implemented 2026-12-14, replacing the earlier plan to restore a
  Fastc-to-JavaScript generator. Sections 6–9 are accepted as direction
  only: each is accepted in its own revision of this ADR, with
  measurements where it says so, before its code.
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
