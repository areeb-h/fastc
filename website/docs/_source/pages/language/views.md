---
title: Declarative views
description: Experimental view declarations that render HTML on the server, with state, events and client views.
status: views, cmd:ui
---
:::warning Experimental
Views (`view Name(params) { … }`) are experimental, and the grammar may change before it is frozen. The authority is [docs/ui-grammar.md](https://github.com/areeb-h/fastc/blob/main/docs/ui-grammar.md).
:::

@example views/todos.fc run

## What a view is

- `view Name(params) { … }` lowers to a function returning `html.View`, built through std.html's schema-checked builder. Properties go in parentheses and children in a trailing block, one per line.
- Children are placed by type: `str` and `int` are escaped text, `View` and `Html` are markup; other types are refused rather than displayed.
- A URL property (`href`, `action`, `src`) takes an `html.LocalUrl` or a string literal starting with one `/`; each `{…}` hole is percent-encoded so it can't add a path segment, query or fragment.
- `for x in xs by key { … } empty { … }` renders a list, panicking on a duplicate key.
- There are no `style`, `on*` or raw attributes, no script, style or iframe elements, and no raw HTML.

## State and events

Interactive views declare `state` (an `int`, `bool` or `str`), handle `on.click: { … }` on buttons and `bind` fields. Their state travels in the URL and every handler runs natively on the server, so pages work without JavaScript. Render pages with `html.ui_document`, pass `request: html.ui_request(query)` to the top view, and redirect to `html.ui_settled_url(…)` after an event. A server view refuses to `bind` a password input's value.

## Client views

A `client view` runs in the browser after the server's first rendering: the same program built for WebAssembly (`fastc ui assets --client FILE`, needing clang and wasm-ld for wasm32), with local state that never enters the URL and no output or C calls. `fastc ui facts FILE --view NAME` prints the compiler's facts about state, events, guards, bound fields and the boundary.
