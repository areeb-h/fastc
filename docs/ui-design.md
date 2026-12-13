# Fastc UI design v0.1

Status: experimental design contract. Implemented so far: the view grammar and ambiguity corpus (UI0), the typed UI IR and facts (UI1), static SSR with slots, components and escaping (UI2), interactive state answered by native server handlers, with an optional compiler-generated enhancement script and no required browser code, and browser-local `client view`s compiled from the same program to WebAssembly (UI3, partial; ADR 0068), the typed web schema `fastc-html-1` (UI4, partial) and the CSS and Tailwind asset pipeline (UI5). See [ui-grammar.md](ui-grammar.md) for the accepted grammar, its semantics and its limitations. Server actions, Draft, routing and later phases are not implemented.

## Principles
One language, ordinary Fastc types and expressions, server-first rendering, explicit security boundaries, open web standards, compiler-derived facts. No mandatory JS framework or Tailwind dependency. Optimize only with measured evidence.

## Syntax contract
```fastc
view Card(title: str, children: View) {
    article(class: "rounded-xl border p-6") {
        h2 { title }
        children
    }
}

view Counter {
    state count = 0
    div(class: "flex gap-4") {
        button(on.click: { count -= 1 }, aria.label: "Decrease") { "−" }
        span { count }
        button(on.click: { count += 1 }, aria.label: "Increase") { "+" }
    }
}
```
Properties in parentheses, comma separated with optional trailing comma; children in trailing braces. Bare identifiers are expressions, never tags. Names resolve through the checked symbol table and web schema, not capitalization. Calls without trailing blocks use normal expression resolution. A trailing block supplies the children slot; duplicate explicit children is an error. Native void elements reject children. Property paths are dotted identifiers, not evaluated member access. Duplicate properties are errors. Punning is allowed only for a uniquely matching named property; otherwise existing positional argument rules apply. No implicit arbitrary HTML. Strings use existing Fastc interpolation and escaping rules. Generics use [T]. 

Grammar sketch (extends existing expression grammar, not a standalone parser):
```ebnf
view_decl = "view" identifier [ parameters ] ui_block ;
ui_block = "{" { ui_item } "}" ;
ui_item = state_decl | derive_decl | ui_if | ui_for | ui_match | expression_or_node ;
node = identifier [ arguments ] [ ui_block ] ;
arguments = "(" [ argument { "," argument } [ "," ] ] ")" ;
argument = property_path ":" value | expression ;
property_path = identifier { "." identifier } ;
```
A node requires arguments or a block; parse ordinary calls once and classify after resolution. In control headers disable trailing UI blocks. Handler block values are permitted only in expected handler/slot contexts; parser represents them without assuming type. Existing statement termination rules apply; ambiguity corpus must verify this before grammar freeze.

## Semantics
View is an abstract typed render value distinct from Html. Text children use existing display contracts and context-aware escaping; sensitive values and unformatted Money are not implicitly displayed. Slots are View or optional View properties. State is per mounted instance; derive is pure, acyclic and tracked. Handlers use on.click; bindings use value: bind query (Binding[str]), not a second binding namespace. Keyed loops use for item in items by item.id with optional empty block; evaluate collection once, reject duplicate keys, no inferred IDs initially. Match follows existing exhaustive sum rules. Client/server annotations are checked constraints; server-first default, selective client compilation only for proven serializable dependencies.

## Security and data
Server actions have typed input, typed fails, server-injected context session: Session, and declared uses effects checked against inferred effects. Context never enters wire schema. Draft[T] stores raw input, parsed values and validation errors; server repeats validation. Secret and server-only fields cannot cross client boundary, including nested aggregates. Authentication, resource authorization, CSRF, request limits and durable idempotency are distinct requirements. No raw HTML escape hatch in initial release. Later privileged raw markup must be explicit and reported. Async[T,E] has Pending, Failed, Ready; page/load integrates with existing typed HTTP routes, explicit cache and invalidation policy. Errors must be public-safe projections.

## Styles and web evolution
Ordinary sum types and match define typed style variants; static class inventory emitted from checked IR, dynamic classes require explicit finite inventory or diagnostic. Use official Tailwind adapter with pinned version and integrity hash; no silent downloads or automatic class merging. Native CSS remains unrestricted as a separate asset. Versioned HTML/DOM schema and independently versioned adapters; custom elements require declared schema. Future APIs are not promised until qualified.

## Semantic tooling
Emit versioned facts from checked IR from day one: resolved symbols, types, source spans, state reads/writes, event targets, effects, boundaries, styles and dependencies. Unknown facts explicitly marked. Revision-aware identities and bounded context packets; edits require revision checks and explicit apply. Proposed commands: fastc agent facts NAME --select state,events,effects,boundary; fastc agent impact SYMBOL; fastc agent context NAME --budget BYTES. Reuse existing agent tooling.

## Roadmap and gates
- UI0: design and ambiguity corpus; parser tests before grammar freeze.
- UI1: typed UI IR and deterministic fact emission.
- UI2: static SSR, slots, components, escaping and negative security tests.
- UI3: counter end-to-end, direct DOM updates, no mandatory hydration.
- UI4: versioned web schema, typed attributes, custom elements.
- UI5: CSS assets and official Tailwind adapter.
- UI6: server context, actions, Draft and boundary enforcement.
- UI7: typed routes, load, streaming, caching.
- UI8: browser bindings and interoperability.
- UI9: dev server, hot reload and editor integration.
- UI10: bounded semantic editing.
- UI11: qualification against React/TypeScript and Svelte on identical tasks.

Each phase requires docs, discoverability, positive and negative tests, GCC/Clang where native, sanitizer checks, and explicit limitations. Measure build time, RSS, bundle bytes, rendering/update latency, AI tokens, invented APIs and task correctness. No performance claim before measurement. Keep experimental branch separate from main until full gate passes.

## Ambiguity acceptance corpus (executable: crates/syntax/tests/ui_views.rs, crates/cli/tests/ui_views.rs)
- label alone is a value; label { "Name" } is an element.
- if ready { p { "Ready" } } parses as conditional, not ready node.
- button(disabled: flag) { label } separates properties and children.
- button(on.click: { count += 1 }) { "+" } distinguishes handler and children.
- Card(title: "x", children: body) { p { "duplicate" } } rejects duplicate slot.
- input() { "invalid" } rejects void children.
- button(unknown: true) rejects unknown property.
- for item in items by item.id { Card(item) } empty { p { "Empty" } } evaluates once.
- Secret nested in client props rejects boundary crossing.
- Untrusted text containing closing tags remains escaped.
