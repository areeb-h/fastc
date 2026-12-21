# ADR 0130: The view syntax, completed and frozen

- **Status:** Proposed 2026-12-21. Nothing here is implemented; the forms
  marked *new* are proposed and no compiler accepts them. The rest is
  the experimental view grammar as shipped (`docs/ui-grammar.md`).
- **Date:** 2026-12-21
- **Builds on:**
  - [ui-design.md](../ui-design.md) (UI0–UI11) and
    [ui-grammar.md](../ui-grammar.md): the grammar, its disambiguation
    rules, its ambiguity corpus and its *Current limitations*;
  - ADR 0076 (execution boundaries, handler effects, server actions);
  - ADR 0073 (`name: mut T` parameters), ADR 0057 (routes),
    ADR 0061 (field visibility), ADR 0062 (`Secret`, typed registries),
    ADR 0120 (operators), ADR 0127 (type aliases, proposed).
- **Security review:** required for slices U1 (events in loops carry a
  key from the URL) and U3 (state shared with child views).

## Summary

Fastc's views already have the right shape, and this ADR keeps it:

```fastc
view Counter {
    state count = 0
    div(class: "flex gap-4") {
        button(on.click: { count -= 1 }, aria.label: "Decrease") { "−" }
        span { count }
        button(on.click: { count += 1 }, aria.label: "Increase") { "+" }
    }
}
```

A node is `name(properties) { children }`. Properties are typed against a
versioned web schema. Children are placed by type and escaped. `state`,
`derive`, `if`, `for … by … empty` and `match` are ordinary Fastc. Pages
work without JavaScript, and `client view` runs the same compiled code in
the browser.

What it lacks is the syntax real applications hit first, all listed today
as limitations. This ADR adds six forms, all built from words Fastc
already has, and then freezes the grammar:

1. **Handlers inside `for`**, identified by the loop's key.
2. **The same stateful view more than once**, identified by the loop's
   key or a `key:` property.
3. **State shared with a child view** through a `mut` view parameter,
   exactly like ADR 0073's `mut` function parameters.
4. **Events from a child view** through `on.NAME` parameters.
5. **Conditional classes** as `class.NAME: bool`, so every class is known
   when compiling.
6. **Browser events in client views** (`on.input`, `on.change`,
   `on.submit`, `on.key.enter`), refused in server views with the
   alternative named.

No new keyword is added. `event` is a new contextual word, valid only as a
view parameter's type.

## Context

### Why keep this shape

Five shapes were weighed (section *Alternatives considered*). The current
one wins on what matters most for Fastc:

- **One grammar.** Views are Fastc expressions and blocks. JSX and HTML
  templates add a second grammar with its own escaping, its own
  expressions and its own errors. Agents mix the two up, and a second
  grammar is a second place for injection bugs.
- **Typed all the way.** Every property, child and handler is checked by
  the ordinary checker after lowering (`Name(params) -> html.View`).
  String templates (Go's `html/template`, Jinja) check nothing until
  they run.
- **Server first, explicit boundary.** A `view` runs on the server, a
  `client view` in the browser, and the compiler never moves one across
  (ADR 0076). Reactive client frameworks decide that implicitly.
- **Few tokens and no invented API.** `p { "{n} people" }` is the whole
  syntax for a paragraph. UI11 measures this against React and Svelte;
  the shape stays only if those measurements hold.

### What blocks real applications

From `docs/ui-grammar.md`'s *Current limitations*:

- handlers and bindings can't be inside `for` or `match`;
- a stateful view is used at most once per page, and never in a loop;
- state can't be passed to child views, and child views can't take
  handlers or bindings;
- events are clicks on buttons only, and `select` can't be bound;
- conditional classes need string building, which hides them from
  `fastc ui classes` and the Tailwind inventory.

A to-do list, a table with a selected row, a tab bar and a settings form
each hit at least two of these.

## Decision

### 1. What stays (frozen as is)

The node form, property paths (`aria.label`, `on.click`), punning,
trailing-block children, placement by type, `state`, `derive`, `bind`,
`if`, `for … by … empty`, `match`, `client view` and `server view`, the
name resolution order (views, then `fastc-html-1` elements, then calls)
and every refusal in *Semantics*: no raw HTML, no `style` or `on*`
strings, no script, style or iframe elements, no implicit display of
records or money.

### 2. Handlers and bindings inside `for` (*new*)

```fastc
ul {
    for todo in todos by todo.id {
        li(class.selected: selected == todo.id) {
            button(on.click: { selected = todo.id }) { todo.title }
        }
    }
    empty { p { "Nothing yet" } }
}
```

- An event inside `for` sends its loop key with it
  (`fc-event=TodoList.h2`, `fc-key=17`). Nested loops send each key in
  order. Keys must be `int` or `str`, which the `by` clause already
  requires to be unique.
- On the next request the server evaluates the collection again, finds
  the item with that key, binds the loop variable to it, and runs the
  handler only if its button would be rendered and enabled for that item
  (the existing guard rule, now per item).
- **A key that no longer exists runs nothing.** The page renders again
  from the current data. That covers a row deleted by someone else
  between the render and the click: the click can't land on a different
  row, because rows are found by key, never by position.
- The key comes from the URL, so it's untrusted input. It is decoded
  with the same bounds as state, and only compared with the keys the
  collection produces. A crafted key can only select an item the view
  would have rendered.
- `bind` inside `for` names its field after the view, the handler and
  the key path, so each row's field is distinct.
- **Keys are not authorization.** Matching a key proves only that the
  page showed that item. An action that changes stored data still checks
  who may do it and whether the record is still in the state the user
  saw (ADR 0076 section 6: tokens, `claim`, the action's own checks), as
  guards already are not authorization (ADR 0076 section 3).
- `match` arms get handlers on the same rule: the arm's pattern is
  evaluated again, and a handler runs only if the same arm matches.

### 3. The same stateful view more than once (*new*)

A stateful view's fields are named after the view (`Counter.count`). A
view used twice needs an identity:

```fastc
for account in accounts by account.id {
    Statement(account)                     # identity: the loop's key
}
Counter(key: "left")
Counter(key: "right")
```

- Inside `for`, the loop's key path is the identity
  (`Statement[17].page`). Nothing is written.
- Elsewhere, `key:` is a reserved property of every view, taking an
  `int` or `str` (owner decision, below). On a stateful view it names
  its fields, and the checker refuses a second use of a stateful view on
  a page without a distinct `key:`, naming both lines. On a stateless
  view it changes no markup's meaning: it gives the view's root a stable
  identity, so the enhancement script keeps the same elements, focus and
  caret when the page renders again.
- Client views use the same identity for their local fields.

### 4. State shared with a child view: `mut` parameters (*new*)

```fastc
view Stepper(value: mut int, min: int = 0, max: int = 99) {
    button(disabled: value <= min, on.click: { value -= 1 }) { "−" }
    span { value }
    button(disabled: value >= max, on.click: { value += 1 }) { "+" }
}

view Order {
    state quantity = 1
    Stepper(quantity, max: 10)
    p { "{quantity} items" }
}
```

- A view parameter declared `name: mut T` is the caller's state, changed
  in place, with exactly ADR 0073's rules for function parameters: the
  caller passes the plain name of one of its `state` variables (or its
  own `mut` parameter), never an expression.
- The child's handlers change the caller's field. Nothing is copied, and
  there is one source of truth, so there's nothing to synchronize.
- The checker refuses passing a `derive` value, a parameter that isn't
  `mut`, or the same state to two `mut` parameters of one call.
- **A client view takes no `mut` parameters.** Its state lives in the
  browser and its parent's state in the URL or on the server, so sharing
  one variable would move server state across the boundary that ADR 0076
  section 1 keeps explicit. The checker refuses it, naming the boundary;
  pass the value as an ordinary parameter instead.
- `bind` on an element stays as it is (`input(value: bind query)`): an
  element's property has no declared parameter to mark `mut`, so `bind`
  is the call-site word there. They stay two words (owner decision,
  below): `mut` is a parameter's contract, `bind` connects an element's
  property to state.

### 5. Events from a child view: `on.NAME` parameters (*new*)

```fastc
view Row(todo: Todo, on.select: event) {
    li {
        button(on.click: on.select) { todo.title }
    }
}

view Board(todos: [Todo]) {
    state selected = 0
    for todo in todos by todo.id {
        Row(todo, on.select: { selected = todo.id })
    }
}
```

- A parameter named `on.NAME` declares an event. Its type is `event`, or
  `event(T, …)` when it carries values; the child fires it as
  `on.NAME(values)` inside one of its own handlers, or passes it straight
  to an element (`on.click: on.select`). The caller passes a handler
  block, or a lambda (`v => { … }`) for one with values.
- Event parameters belong to server views in this ADR. A client view's
  handlers run in the browser and only a server view can render a client
  view (ADR 0076 section 5), so an event from a client view to its server
  parent would need a server round trip. A client view may not declare
  `on.NAME` parameters until the actions ADR (section 8) defines that
  trip.
- The handler runs in the **caller's** scope and changes the caller's
  state. The child decides when it fires; the parent decides what it
  does.
- Lowering inlines the handler into the child's event site, so it is a
  resolved call, never an unknown function value, and ADR 0076 section
  2's effect check applies to it unchanged: a handler that writes output
  or calls C is refused, naming the caller's line.
- An event parameter may be optional (`on.close: event? = none`); firing
  `none` does nothing.

### 6. Conditional classes: `class.NAME: bool` (*new*)

```fastc
button(class: "tab", class.active: current == tab, class.muted: not ready) { tab }
```

- `class.NAME: condition` adds `NAME` when the condition is true, after
  `class:`'s fixed text. `NAME` is any class name the schema allows,
  written as a property path (`class.text-red-600` is one path; a name
  that isn't a valid path segment uses `class: "…"`).
- Every class is known when compiling, so `fastc ui classes` lists them
  all and the Tailwind inventory (UI5) stays complete. String-built
  classes (`class: "btn-{kind}"`) stay refused unless `kind` comes from a
  finite inventory, as ui-design.md already says.
- Style variants beyond on/off are a sum type and a `match`:
  `class: match size { Small => "text-sm", Large => "text-lg" }`.

### 7. Browser events (*new*, client views only)

| Event | Element | Handler receives |
| --- | --- | --- |
| `on.input` | `input`, `textarea` | the new `str` value, on each keystroke |
| `on.change` | `input`, `textarea`, `select` | the committed value (`str`, or `bool` for a checkbox) |
| `on.submit` | `form` | nothing; the default submission is prevented |
| `on.key.NAME` | focusable elements | nothing; `NAME` is a key from the schema (`enter`, `escape`, `arrow-up`, …) |
| `on.focus`, `on.blur` | focusable elements | nothing |

- Their handlers change the client view's own state, as in this
  search box that commits on Enter:

  ```fastc
  client view Search(initial: str = "") {
      state draft = initial
      state query = initial
      input(value: bind draft, on.key.enter: { query = draft }, on.key.escape: { draft = query })
      p { "Searching for {query}" }
  }
  ```

- They need browser code, so a server view refuses them, naming the
  alternative: `bind` for a field, a button for an action, or making the
  view a `client view`.
- `select` gains `bind`, in server and client views, with the existing
  rules for fields that may not be submitted.
- Pointer events (drag, hover) stay out until a measured need; CSS
  covers hover.

### 8. Pages and data: no new syntax

A server view renders natively, so loading data is ordinary code in the
route handler, and the view receives values:

```fastc
fn board(db: Db, r: Request) -> Response fails SqlError =
    page(r, "Board", Board(todos: all_todos(db)?))
```

There's no `load` keyword, no `Async[T]` in server views and no
client-side data fetching: data in, view out. `page` (*new*, std.html)
wraps `html.ui_document` and settles event URLs with a 303 as the
current `html.ui_settled_url` pattern does by hand. Typed forms and
actions (`Draft[T]`, UI6) get their own ADR.

### 9. The grammar, frozen

After slices U1–U5 the grammar in `docs/ui-grammar.md` is updated with
sections 2–7 and **frozen**: further changes need an ADR revision with
migration notes, as for Preview features (ADR 0065). The ambiguity corpus
gains a case per new form, including:

- `Row(todo, on.select: { … })` with no trailing block is a node, and the
  block is a handler, not children;
- `class.active: x` is a property path, never member access on `class`;
- `Stepper(quantity)` with a `mut` parameter is a node, and `quantity`
  must name state;
- `on.key.enter` in a server view is refused with the alternative named.

### 10. Not in this ADR

Each of these is real, and each belongs elsewhere:

- **Typed forms and actions** (`Draft[T]`, UI6): their own ADR. Forged
  requests and repeats are already handled by std.action's tokens and
  std.sqlite's `claim` (ADR 0076 section 6).
- **Where state lives** (URL, browser, server session, database): ADR
  0076 section 7's tiers, which already keep `Secret` out of state and
  password fields out of URLs.
- **Accessibility checks:** a revision of the `fastc-html-1` schema, for
  example refusing an `img` without `alt` (std.html's `image` already
  requires one), a button whose only child is an icon without
  `aria.label`, and an `input` with no label.
- **Rules on state** (`state count = 1 where count >= 1`): ADR 0128
  section 5a, slice K5, which uses ADR 0128's `where` and makes button
  guards facts inside their handlers.
- **Updating only what changed in a client view:** docs/next-batches.md
  12.2, measured after U1–U5.
- **File uploads, very large lists and drag interactions:** each waits
  for an application that needs it.

## Slices

| Slice | Content | Done when |
| --- | --- | --- |
| U1 | Handlers and bindings in `for` and `match` (section 2) | A to-do list with per-row buttons works without JavaScript, with the enhancement script and as a client view; a deleted key runs nothing; a crafted key can't select an unrendered or disabled item (negative tests); security review |
| U2 | View identity (section 3) | The same stateful view twice on a page and in a loop; missing `key:` refused naming both lines; `key:` on a stateless view keeps its elements and focus across a re-render with the enhancement script |
| U3 | `mut` view parameters (section 4) | `Stepper` shared by two parents; every refusal in section 4 tested, including a client view with a `mut` parameter; security review |
| U4 | `on.NAME` event parameters (section 5) | Events with and without values; an effectful handler refused at the caller's line |
| U5 | `class.NAME` (section 6), `select` binding, browser events (section 7) | `fastc ui classes` lists conditional classes; each client event in a wasm test; each refused in a server view with its message |
| U6 | Freeze: grammar doc, ambiguity corpus, formatter, VS Code grammar, LSP completions, agent guide, a `ui_app` recipe, `fastc-ui-facts-4` | The language change contract's checklist; UI11's comparison run on the same tasks before and after |

## Alternatives considered

- **JSX or HTML in code** (`<li class="row">{todo.title}</li>`). Familiar,
  but a second grammar inside Fastc, closing tags to balance, and
  attribute strings that resist typing. Rejected.
- **String templates** (Go `html/template`, Jinja, Handlebars). Untyped
  until run, and a second expression language. Rejected.
- **Plain builder calls with no blocks** (Elm's `div [] [ text "…" ]`).
  One grammar, but deeply nested argument lists are hard to read and to
  edit. The trailing block is the readable version of the same idea.
- **Indentation-based markup** (Pug, Haml). Fastc uses braces everywhere
  else.
- **Fine-grained signals** (Solid, Svelte 5). Fast updates in the
  browser, but they need a client runtime for every view and make the
  execution boundary implicit. Server views render again instead; client
  views compute locally. Measured, not assumed, in UI11.
- **Annotations for state** (`@State var count`). `state` is one word
  and already shipped.
- **`bind` for child views instead of `mut`.** Two words for one idea.
  `mut` already means "the caller's variable, changed in place".

## Risks

- **URL-borne keys.** Section 2 widens what a crafted URL can name. The
  rule that keys are matched only against rendered items is what keeps
  it safe, and it is what U1's security review checks.
- **State in URLs grows** with keyed loops and views used many times. The
  existing 16 KiB bound stays; a page that needs more should use client
  views or server-side state (ADR 0076 section 7).
- **Freezing too early.** U6 freezes only after U1–U5 and the UI11
  comparison; a measured problem reopens the grammar by revision.

## Owner decisions (2026-12-21)

1. **`mut` and `bind` stay separate.** `mut` on a view parameter is the
   caller's state, changed in place (ADR 0073's contract); `bind` on an
   element's property connects it to state. Related, but not the same
   thing, so not one word.
2. **`key:` is allowed on every view**, stateful or not. Stable identity
   helps the enhancement script keep elements, focus and the caret,
   whether or not the view has state; reserving it for stateful views
   would be a limit to lift later.

## Consequences

- The common applications (lists with row actions, tabs, steppers,
  forms, tables with selection) fit without workarounds.
- Every class, event, key and binding remains visible to the compiler,
  so facts, the class inventory and the security checks stay complete.
- Views gain no new keyword, and their grammar stops changing after U6.
