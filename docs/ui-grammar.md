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
  rules at run time.
- **Children.** Children are placed by type: `str` and `int` are escaped
  text; `View` and `Html` are markup. Other types, such as records and money
  amounts, are rejected rather than displayed implicitly. A trailing block
  fills the `children: View` parameter. Giving it twice, or giving a block
  to a void element, is an error.
- **Loops.** `for … by key` evaluates the collection once and panics on a
  duplicate key. The optional `empty` block renders when there are no items.
- **State.** `state` holds `int`, `bool` or `str` for each mounted instance.
  `derive` reads only earlier declarations, so dependencies are acyclic.
  A view with state is a client view: it needs exactly one root element. Its
  state, and the scalar parameters its browser code reads, are serialized
  onto that root as `data-fc-*` attributes.
- **Browser code.** Generated from the IR, it covers state, integer
  `+ - * // %` with Fastc's floor semantics and overflow checks (within
  ±2^53−1), comparisons, `and`/`or`/`not`, `if … then … else …`, and
  interpolation without format specs. Handlers assign state, bind
  immutable locals and use `if`. Each update is a transaction: if anything
  fails, nothing changes. Only targets whose read mask intersects the
  changed state are updated, via `textContent`, attribute toggles or control
  properties, never `innerHTML`.

## Current limitations

- `if`, `for` and `match` over client state are rejected. Use a reactive
  `hidden:` property instead.
- State can't be passed to child views, and child views can't take
  handlers or bindings.
- Views used as components must be in the same file.
- No server actions, `Draft[T]`, `load`/`Async` or routing yet (UI6–UI7).
- No dev server or hot reload.
- The purity of server-side `derive` expressions is not verified, and facts
  report it under `unknown`.

## Tools

```bash
fastc ui facts views.fc --view SavingsPlanner --select state,events,targets,boundary
fastc ui client views.fc -o fastc-ui.js     # generated browser module
fastc ui classes views.fc -o classes.txt   # complete class inventory
fastc ui assets --out-dir public/assets --url-prefix /assets/ --module ui_assets.fc \
  --client views.fc --css tailwind.css --css site.css
```

Facts use the schema `fastc-ui-facts-1` and are deterministic.
`website/vercel-native/build.sh` is a complete pipeline that uses pinned
Tailwind 4.3.5.
