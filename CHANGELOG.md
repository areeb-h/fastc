# Fastc changelog

## Unreleased — managed-frames development

Initial consolidated record; not an exhaustive historical changelog.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

- Experimental declarative views (docs/ui-grammar.md): the `view`/`state`/`derive` grammar with an executable ambiguity corpus; a typed UI IR checked against the versioned web schema `fastc-html-1`; lowering to std.html's balanced builder for native SSR; compiler-generated transactional browser code for client views; `fastc ui facts|client|classes|assets`; the native UI lab migrated to views, with pinned Tailwind 4.3.5.
- Interactive views run on the native server: state travels in the page URL through one page-wide state form, each `on.click` is a GET submission naming a handler, handlers run as native code guarded by their button's `if` conditions and `disabled`, and `if`/`for`/`match` may read state. Pages work without JavaScript; the compiler's optional fixed enhancement script (`fastc-ui-enhance-1`) replaces the generated per-view browser code, updating the page in place from the server's HTML. std.html gains `UiRequest`, `ui_request`, typed state decoding, `ui_state_form` and `ui_settled_url`; facts move to `fastc-ui-facts-2`.
- Views: execution boundaries are explicit (ADR 0068). `client view` is reserved for browser-local execution and rejected until it exists; `server view` may hold state. Handlers compile to `ui__handler_*` functions that the checker refuses when they may, transitively, write output, call C or call an unresolved function value, since they run on GET requests.
- Views: `client view` runs in the browser (ADR 0068, section 4). Rather than a second, JavaScript implementation of the language, the browser build is the native backend's C for the same program, compiled for wasm32 against a freestanding C library (`runtime/wasm`: bump allocation, buffered output, exact float formatting and correctly rounded `strtod`, checked byte-for-byte against glibc). `fastc ui wasm` and `fastc ui assets --client` build it reproducibly; the enhancement script (`fastc-ui-enhance-2`) runs it in a fresh instance per event and updates the view's root only when the run succeeds. Client state stays in the page, never the URL; parameters are `int`, `bool` or `str`; the whole view is held to the handler effect rule. Server re-renders keep client views' local state. Facts move to `fastc-ui-facts-3`. The native UI lab gains a client-view bill splitter, and its CSP allows `'wasm-unsafe-eval'`.
- Server actions as standard-library functions, not syntax (ADR 0068 section 6). std.json `decode_form` reads an HTML form's fields as a typed value, with the compiler-written decoders JSON uses, so `check`s and `writable:` rules apply. std.http adds `form`, `form_for`, `form_fields`, `form_field`, `from_other_site` and `FormError`. The new std.action module refuses forms from other sites and checks a signed token bound to a MAC of the session (`token`, `field`, `read`, `read_for`, `allowed`). std.sqlite adds `transaction`, which a drop guard rolls back on any failure, and `claim` for once-only keys. std.html adds `hidden_field`. The checker's viewer rule now covers the new readers, so a type with `writable:` rules can't be read from a form without its viewer.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
