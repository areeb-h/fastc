# Fastc view grammar (UI0, experimental)

Status: implemented and tested (`crates/syntax/tests/ui_views.rs`,
`crates/cli/tests/ui_views.rs`). Experimental: the grammar may still change
before it is frozen. The design contract is [ui-design.md](ui-design.md).

## Grammar

The view grammar extends the existing Fastc grammar. Expressions, statements,
patterns and types are the existing ones. `view`, `state`, `derive`, `bind`,
`by`, `empty`, `client` and `server` are contextual words, not keywords.

```ebnf
view_decl   = [ "client" | "server" ] "view" identifier [ "(" parameters ")" ] ui_block ;
ui_block    = "{" { NEWLINE } [ ui_item { NEWLINE { NEWLINE } ui_item } ] { NEWLINE } "}" ;
ui_item     = state_decl | derive_decl | ui_if | ui_for | ui_match | node | expression ;
state_decl  = "state" identifier [ ":" type ] "=" expression ;
derive_decl = "derive" identifier "=" expression ;
node        = identifier ( arguments [ ui_block ] | ui_block ) ;
arguments   = "(" [ argument { "," argument } [ "," ] ] ")" ;
argument    = property_path ":" value | property_path ":" | expression ;
property_path = name { "." name } ;         (* name: identifier, or a keyword before ":" or "." *)
value       = block                         (* handler: only for on.* properties *)
            | "bind" identifier             (* two-way binding to a state variable *)
            | expression ;
ui_if       = "if" expression ui_block [ "else" ( ui_if | ui_block ) ] ;
ui_for      = "for" identifier "in" expression "by" expression ui_block [ "empty" ui_block ] ;
ui_match    = "match" expression "{" { pattern [ "if" expression ] "=>" ( ui_block | ui_item ) NEWLINE } "}" ;
```

`export view` exports a view like a function. The existing rules for ending
statements apply: each child goes on its own line, or is the last item
before `}`.

## Disambiguation rules

| Form | Reading |
| --- | --- |
| `label` | always an expression (a value) |
| `label { … }`, `label(…)` + block | a node |
| `f(x)` without a block | a node if `f` is a view or element; otherwise an ordinary call |
| `f(x) + 1`, `f(x).g()` | an expression: the child is reparsed when more expression follows |
| `if ready { … }` | a conditional: control headers never take trailing UI blocks, because Fastc has no brace literals |
| `if done then "☑" else "☐"` | an expression child: with `then`, the whole `if` is an ordinary conditional expression, placed by type |
| `button(on.click: { … })` | a handler block, allowed only for `on.*` |
| `type:`, `for:` | property names even though they are keywords, because a `:` follows |
| `button(disabled)` | punning: `disabled: disabled`, when the property exists |
| `Card(account)` | punning when exactly one parameter has that name; otherwise by position |

Names resolve in this order: views in the file, then elements of the
versioned web schema (`fastc-html-1`), then ordinary calls. Capitalization
plays no part. A view may not hide an element name.

## Semantics (implemented)

- **Lowering.** Each view lowers to a function `Name(params) -> html.View` that
  builds markup through std.html's balanced, schema-checked builder. The
  existing checker then type checks every property, child and handler.
- **Typed properties.** Attribute kinds are `str`, `bool` (present when true),
  `int`, `LocalUrl` and fixed enums (string literals checked at compile time).
  There are no `style`, `on*` or raw attributes, no script, style or iframe
  elements, and no raw HTML. `std/html.fc` repeats the tag and attribute
  rules at run time. An empty `class` is left out of the markup.
- **String URLs.** A URL property (`href`, `action`, `src`) takes an
  `html.LocalUrl`, or a string literal such as `"/todos/{todo.id}/edit"`.
  The literal's text is checked at compile time: it must start with one
  `/` and hold no space, control character or backslash. Each `{…}` hole
  is shown, then percent-encoded (every byte except `A-Z a-z 0-9 - . _ ~`),
  so a value can't add a path segment, query or fragment: a title
  `a b/c` in `"/find?q={title}"` becomes `/find?q=a%20b%2Fc`. Any other
  `str` is refused; check it with `html.local_url`.
- **Children.** Children are placed by type: `str` and `int` are escaped
  text; `View` and `Html` are markup. Other types, such as records and money
  amounts, are rejected rather than displayed implicitly. A trailing block
  fills the `children: View` parameter. Giving it twice, or giving a block
  to a void element, is an error.
- **Loops.** `for … by key` evaluates the collection once and panics on a
  duplicate key. The optional `empty` block renders when there are no items.
- **State.** `state` holds `int`, `bool` or `str`. `derive` reads only
  earlier declarations, so dependencies are acyclic. A state's initial value
  reads parameters and earlier state.

## Interactive views (implemented)

A view with `state` is interactive. Every view renders natively on the
server first. Execution boundaries are explicit (ADR 0076): `view` and
`server view` run on the server, and need no JavaScript in the browser;
a `client view` then runs in the browser (see "Client views" below). A view
never moves across the boundary implicitly.

- **State in the URL.** Each state variable is the query field
  `View.name`. On each request the view decodes its state from the page
  request (`html.ui_request(query)`, passed as the hidden `request`
  parameter), falling back to the initial value when the field is missing
  or invalid. The last value given for a field wins. Query input is
  untrusted and bounded (16 KiB, 128 pairs, 4096-byte strings): handlers
  and derived values must validate what they read.
- **One state form per page.** `html.ui_document` puts an empty
  `<form id="fc-state" method="get">` first in the body when the page has an
  interactive view. Every interactive view writes its state as hidden fields
  that belong to that form through the `form` attribute, after its own
  handler has run, so every submission carries the current state of every
  view. Interactive views may nest, and may sit inside any markup.
- **Events.** `on.click` on a `button` becomes a submit button of the state
  form sending `fc-event=View.hN`. The server runs that handler as ordinary
  native code, then computes derived values and renders. A handler runs
  only when its button would have been rendered and enabled: the
  conditions of the enclosing `if` branches and `not disabled` guard it, so
  a crafted URL can't press a hidden or disabled button. The state form's
  first button does nothing, so Enter in a field submits the fields without
  firing a handler. Other events (`on.input`, `on.change`, …) would need
  browser code and are rejected; use `bind`.
- **Handler effects are checked.** Each handler compiles to its own
  function, `ui__handler_<View>_<n>`, from the state it reads to the state
  it writes. Because handlers run on GET requests, the checker refuses one
  that may, transitively, write output, call C (files, network, databases,
  processes) or call a function value it can't resolve. Pure Fastc
  functions and lambdas are fine. Changes to stored data belong in server
  actions: ordinary POST routes (see Current limitations and ADR 0076
  section 6).
- **Bindings.** `bind state` names a field after its state, so submitting
  sends the edited value: `value` of text-like inputs and textareas,
  `checked` of `type: "checkbox"` inputs (a hidden `false` precedes the
  box). A field that may not be submitted (inside `if`, a view's children,
  or with `disabled:`) is backed by a hidden copy of the value.
  Because a server view's state travels in the URL, it can't bind `value`
  of a `type: "password"` input, or of one whose `autocomplete:` is
  `"current-password"`, `"new-password"` or `"one-time-code"`: the typed
  secret would reach the address bar, history, server logs and `Referer`
  headers. Bind it in a client view, or send it in a POST form or action.
- **Structure over state.** `if`, `for` and `match` may read state and
  derived values: the server renders them again on every interaction.
- **Settled URLs.** After a request that fired an event,
  `html.ui_settled_url(path, request, body)` gives the URL of the new state
  without the event, so the app can answer with a 303 redirect. Reloading or
  going back then never repeats the event.
- **Enhancement (optional).** `fastc ui client` (and `fastc ui assets
  --client`) emits a fixed, versioned script (`fastc-ui-enhance-3`). It
  performs the same GET in the background and updates the page in place
  from the server's HTML, keeping element identity, focus and the caret.
  Clicks are queued, so each event applies to the state the previous one
  produced, and text fields update 250 ms after typing stops. No view logic
  or data is compiled into the script: the server's response is the only
  source of truth, and any failure falls back to ordinary navigation. The
  script never uses `innerHTML` or `eval`, and works under
  `script-src 'self'` (plus `'wasm-unsafe-eval'` when the page has client
  views).

## Client views (implemented)

```
client view BillSplitter(currency: str = "MVR", max_people: int = 12) {
    state people = 3
    derive count = if people < 1 then 1 else if people > max_people then max_people else people
    button(disabled: count >= max_people, on.click: { people = count + 1 }) { "+" }
    p { "{count} people" }
}
```

A `client view` is rendered by the server, then runs in the browser: the
compiler builds the program's own C for wasm32 (`fastc ui wasm`, or
`fastc ui assets --client`, which names the module by its content hash and
gives its URL to the script). Each event runs the view's compiled code
locally, from the view's parameters and local state, and updates its root
in place. The same language semantics apply as on the server, because it
is the same code: 64-bit integers with checked overflow, the runtime's
strings, identical float formatting.

- **Local state.** State starts at its initial values in the server's
  rendering and then lives in the page, in fields of the view's root; it
  never enters the URL or the page's state form. It is still user input:
  validate it as with URL state.
- **Events and bindings.** As in server views: `on.click` on buttons (no
  form submission; guards are re-checked), `bind` on inputs and textareas,
  which re-render the view on each keystroke without a request. A client
  view may bind a password field: its fields never leave the page.
- **Parameters** must be `int`, `bool` or `str`. They are written into the
  page in the open (`data-fc-params`), so never pass anything secret.
- **Effects.** The whole view, handlers included, may not write output or
  call C or unresolved function values, transitively: the browser has no
  files, network, database or process.
- **Composition.** A server view may render client views, any number of
  times. When the server renders the page again, client views keep their
  local state; if their parameters changed they render again locally with
  the new ones. A client view can't render a view that keeps server state,
  or another client view, and must have state.
- **Failure.** A panic or trap in the browser changes nothing on the page
  and is reported in the console. Without JavaScript a client view shows
  its first rendering and does not react.
- **Build.** A C compiler and linker for wasm32 are needed:
  `clang --target=wasm32` and `wasm-ld` by default, or absolute paths in
  `FASTC_WASM_CC` (which must target wasm32 itself) and `FASTC_WASM_LD`.
  The page's Content Security Policy needs `script-src 'wasm-unsafe-eval'`.

## Current limitations

[ADR 0130](adr/0130-view-syntax.md) (proposed, not implemented) would lift
the first five: handlers in loops, views used more than once, state and
events shared with child views, `select` binding and browser events in
client views.

- Handlers and bindings can't be inside `for` or `match` (the loop's or
  arm's names don't exist when the next request runs the handler). Keep a
  selection in state and act on it from outside the loop.
- A view with state (or one that renders one) is used at most once per
  page and not inside `for`/`match`, since its fields are named after it.
- `select` can't be bound yet. Event handlers are on buttons only.
- Each interaction with a server view is a server round trip. Client
  views answer locally, but handle only clicks and bindings: pointer
  interactions such as dragging are not supported.
- A client view's request (parameters and state) is at most 16 KiB, and
  the module is instantiated afresh for each event.
- The page's other query parameters are not carried across interactions.
- State can't be passed to child views, and child views can't take
  handlers or bindings.
- Views used as components must be in the same file.
- Server actions are ordinary POST routes using std.http's `form`,
  std.action and std.sqlite's `transaction` and `claim` (ADR 0076 section
  6). In a view, a `form(action: url, method: "post")` holding the
  token's field (`action.field`, passed in as a parameter) posts natively.
  The enhancement script doesn't submit actions in place yet.
- No `Draft[T]`, `load`/`Async` or routing yet (UI6–UI7).
- No dev server or hot reload.
- The purity of `derive` expressions is not verified, and facts report it
  under `unknown`. Handlers can't call pure C functions until `extern`
  declarations state their effects.

## Tools

```bash
fastc ui facts views.fc --view SavingsPlanner --select state,events,fields,boundary
fastc ui client views.fc -o fastc-ui.js     # optional enhancement script
fastc ui wasm views.fc -o views.wasm       # browser build of client views
fastc ui classes views.fc -o classes.txt   # complete class inventory
fastc ui assets --out-dir public/assets --url-prefix /assets/ --module ui_assets.fc \
  --client views.fc --css tailwind.css --css site.css
```

Facts use the schema `fastc-ui-facts-3` and are deterministic. A client
view reports `execution: "client"`, `local_field` instead of `query_field`,
`runs: "browser"` for events, and a `boundary` with transport `local_wasm`,
an empty `state_in_url` and the values it exposes under `public_in_page`.
`website/vercel-native/build.sh` is a complete pipeline that uses pinned
Tailwind 4.3.5.
