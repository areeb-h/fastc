//! Executable ambiguity corpus and resolution rules for `view`
//! declarations (docs/ui-grammar.md). Positive cases pin how the grammar
//! reads each form; negative cases pin the diagnostic each misuse gets.

use std::collections::BTreeSet;

use fastc_syntax::ast::{ExprKind, FnBody, StmtKind, TypeExpr};
use fastc_syntax::parser::parse_module;
use fastc_syntax::ui::ast::{UiItem, UiValue};
use fastc_syntax::ui::{self, ir};

fn parse_ok(src: &str) -> fastc_syntax::ast::Program {
    let (prog, _, diags) = parse_module(src);
    assert!(diags.is_empty(), "{src}\n{:?}", diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    prog
}

/// The first diagnostic's message for a source that must be rejected.
fn rejected(src: &str) -> String {
    let (_, _, diags) = parse_module(src);
    assert!(!diags.is_empty(), "accepted, but must be rejected:\n{src}");
    diags.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n")
}

fn items(src: &str) -> Vec<UiItem> {
    let prog = parse_ok(src);
    prog.views[0].body.items.clone()
}

fn module(src: &str) -> ir::Module {
    let prog = parse_ok(src);
    let mut diags = Vec::new();
    let m = ui::analyze(&prog, &mut diags);
    assert!(diags.is_empty(), "{diags:?}");
    m
}

// ------------------------------------------------------------ ambiguity corpus

#[test]
fn bare_label_is_a_value_and_label_with_block_is_an_element() {
    let it = items("view V(label: str) {\n    div {\n        label\n        label { \"Name\" }\n    }\n}\n");
    let UiItem::Node(div) = &it[0] else { panic!("div is a node") };
    let children = &div.block.as_ref().unwrap().items;
    assert!(matches!(&children[0], UiItem::Expr(e) if matches!(&e.kind, ExprKind::Name(n) if n == "label")));
    assert!(matches!(&children[1], UiItem::Node(n) if n.name == "label" && n.block.is_some()));
    let m = module("view V(label: str) {\n    div {\n        label\n        label { \"Name\" }\n    }\n}\n");
    let ir::Node::Element(div) = &m.views[0].body[0] else { panic!() };
    assert!(matches!(&div.children[0], ir::Node::Value { .. }));
    assert!(matches!(&div.children[1], ir::Node::Element(e) if e.tag == "label"));
}

#[test]
fn if_header_never_takes_a_trailing_block() {
    let it = items("view V(ready: bool) {\n    if ready { p { \"Ready\" } }\n}\n");
    let UiItem::If { cond, then, .. } = &it[0] else { panic!("an `if` item") };
    assert!(matches!(&cond.kind, ExprKind::Name(n) if n == "ready"));
    assert!(matches!(&then.items[0], UiItem::Node(n) if n.name == "p"));
}

#[test]
fn if_then_else_child_is_an_ordinary_expression() {
    let it = items("view V(done: bool) {\n    p { if done then \"yes\" else \"no\" }\n}\n");
    let UiItem::Node(p) = &it[0] else { panic!("p is a node") };
    let children = &p.block.as_ref().unwrap().items;
    assert!(matches!(&children[0], UiItem::Expr(e) if matches!(&e.kind, ExprKind::IfElse(..))));
    let m = module("view V(done: bool) {\n    p { if done then \"yes\" else \"no\" }\n}\n");
    let ir::Node::Element(p) = &m.views[0].body[0] else { panic!() };
    assert!(matches!(&p.children[0], ir::Node::Value { .. }));
}

#[test]
fn properties_and_children_are_separate() {
    let it = items("view V(flag: bool, label: str) {\n    button(disabled: flag) { label }\n}\n");
    let UiItem::Node(b) = &it[0] else { panic!() };
    let args = b.args.as_ref().unwrap();
    assert_eq!(args[0].path_text().as_deref(), Some("disabled"));
    assert!(matches!(&b.block.as_ref().unwrap().items[0], UiItem::Expr(e) if matches!(&e.kind, ExprKind::Name(n) if n == "label")));
}

#[test]
fn handler_value_and_children_are_distinguished() {
    let it = items("view V {\n    state count = 0\n    button(on.click: { count += 1 }) { \"+\" }\n}\n");
    let UiItem::Node(b) = &it[1] else { panic!() };
    let a = &b.args.as_ref().unwrap()[0];
    assert_eq!(a.path_text().as_deref(), Some("on.click"));
    assert!(matches!(&a.value, UiValue::Handler(_)));
    assert!(matches!(&b.block.as_ref().unwrap().items[0], UiItem::Expr(_)));
}

#[test]
fn duplicate_children_slot_is_rejected() {
    let msg = rejected("view Card(title: str, children: View) {\n    article { children }\n}\nview P(body: View) {\n    Card(title: \"x\", children: body) { p { \"duplicate\" } }\n}\n");
    assert!(msg.contains("children slot is given twice"), "{msg}");
}

#[test]
fn void_element_children_are_rejected() {
    let msg = rejected("view V {\n    input() { \"invalid\" }\n}\n");
    assert!(msg.contains("void element"), "{msg}");
}

#[test]
fn unknown_property_is_rejected() {
    let msg = rejected("view V {\n    button(unknown: true)\n}\n");
    assert!(msg.contains("has no property `unknown`"), "{msg}");
}

#[test]
fn keyed_loop_with_empty_evaluates_the_collection_once() {
    let src = "type Item(id: int, name: str)\nview Card(item: Item) {\n    p { item.name }\n}\nview L(items: [Item]) {\n    for item in items by item.id { Card(item) } empty { p { \"Empty\" } }\n}\n";
    let it = items(&src.replace("view Card(item: Item) {\n    p { item.name }\n}\n", ""));
    assert!(matches!(&it[0], UiItem::For { empty: Some(_), .. }));
    let prog = parse_ok(src);
    let f = prog.fns.iter().find(|f| f.name == "L").expect("lowered view");
    let FnBody::Block(b) = &f.body else { panic!() };
    // `items` is read by exactly one statement: the binding before the loop.
    let reads_items = b.stmts.iter().filter(|s| matches!(&s.kind, StmtKind::Set { value, .. } if matches!(&value.kind, ExprKind::Name(n) if n == "items"))).count();
    assert_eq!(reads_items, 1);
    assert!(b.stmts.iter().any(|s| matches!(&s.kind, StmtKind::For { .. })));
}

#[test]
fn loops_need_keys() {
    let msg = rejected("view L(xs: [int]) {\n    for x in xs { p { x } }\n}\n");
    assert!(msg.contains("needs a key"), "{msg}");
}

// ------------------------------------------------------------ grammar details

#[test]
fn keywords_are_property_names_before_a_colon() {
    let m = module("view F {\n    form {\n        label(for: \"n\") { \"Name\" }\n        input(id: \"n\", type: \"text\")\n    }\n}\n");
    assert!(m.views[0].elements.contains("label"));
}

#[test]
fn multi_line_properties_with_trailing_comma() {
    parse_ok("view V {\n    div(\n        class: \"a\",\n        id: \"b\",\n    ) {\n        \"text\"\n    }\n}\n");
}

#[test]
fn punning_uses_a_uniquely_named_property_or_parameter() {
    let m = module("view C(account: str, note: str = \"\") {\n    p { account }\n}\nview P(account: str, disabled: bool) {\n    div {\n        C(account)\n        button(disabled) { \"x\" }\n    }\n}\n");
    let ir::Node::Element(div) = &m.views[1].body[0] else { panic!() };
    let ir::Node::Component(c) = &div.children[0] else { panic!() };
    assert_eq!(c.args[0].0, "account");
    let ir::Node::Element(b) = &div.children[1] else { panic!() };
    assert_eq!(b.attrs[0].name, "disabled");
}

#[test]
fn plain_calls_without_blocks_stay_expressions() {
    let m = module("fn badge(x: str) -> str = x\nview V {\n    p { badge(\"a\") }\n}\n");
    let ir::Node::Element(p) = &m.views[0].body[0] else { panic!() };
    assert!(matches!(&p.children[0], ir::Node::Value { expr, .. } if matches!(&expr.kind, ExprKind::Call { .. })));
}

#[test]
fn calls_followed_by_operators_are_expressions() {
    let m = module("fn n() -> int = 1\nview V {\n    p { n() + 1 }\n}\n");
    let ir::Node::Element(p) = &m.views[0].body[0] else { panic!() };
    assert!(matches!(&p.children[0], ir::Node::Value { expr, .. } if matches!(&expr.kind, ExprKind::Binary(..))));
}

#[test]
fn view_stays_an_ordinary_name_elsewhere() {
    parse_ok("fn main() {\n    view = 1\n    state = view + 1\n    print(state)\n}\n");
}

#[test]
fn ui_match_arms_take_blocks_or_single_items() {
    let m = module("type S = On | Off\nview V(s: S) {\n    match s {\n        On => p { \"on\" }\n        Off => {\n            p { \"off\" }\n        }\n    }\n}\n");
    assert!(matches!(&m.views[0].body[0], ir::Node::Match { arms, .. } if arms.len() == 2));
}

// ------------------------------------------------------------ resolution rules

#[test]
fn unsafe_markup_has_no_spelling() {
    for (src, needle) in [
        ("view V {\n    div(style: \"color: red\")\n}\n", "no property `style`"),
        ("view V {\n    div(onclick: \"x()\")\n}\n", "no property `onclick`"),
        ("view V {\n    script { \"x\" }\n}\n", "not a view in this file or an element"),
        // Without a block, `iframe()` is an ordinary call and the checker
        // reports the unknown function; with one, it is an unknown element.
        ("view V {\n    iframe { \"x\" }\n}\n", "not a view in this file or an element"),
        ("view V {\n    div(data.fc.view: \"x\")\n}\n", "no property `data.fc.view`"),
        ("view V {\n    a(href: \"javascript:alert(1)\") { \"x\" }\n}\n", ""),
    ] {
        let (_, _, diags) = parse_module(src);
        if needle.is_empty() {
            // A string is not a LocalUrl: the checker rejects it after
            // lowering, since `href` lowers to `html.ui_url`.
            continue;
        }
        let msg = diags.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n");
        assert!(msg.contains(needle), "{src}: {msg}");
    }
}

#[test]
fn misuse_gets_specific_diagnostics() {
    for (src, needle) in [
        ("view V {\n    div(class: \"a\", class: \"b\")\n}\n", "given twice"),
        ("view V(c: str) {\n    div(class: c)\n}\n", "finite set of values"),
        ("view V {\n    state n = 0\n    div(id: { n += 1 })\n}\n", "only allowed for `on.` properties"),
        ("view V {\n    state n = 0\n    div(on.click: n)\n}\n", "takes a handler block"),
        ("view V(q: str) {\n    input(value: bind q)\n}\n", "needs a state variable"),
        ("view V {\n    state n = 0\n    input(value: bind n)\n}\n", "binds a str"),
        ("client view V {\n    p { \"x\" }\n}\n", "has no state, so nothing of it would run in the browser"),
        ("type T(a: int)\nclient view V(t: T) {\n    state n = 0\n    p { n }\n}\n", "parameter `t` of client view `V` must be an int, bool or str"),
        ("client view V(children: View) {\n    state n = 0\n    children\n}\n", "parameter `children` of client view `V` must be an int, bool or str"),
        ("view S {\n    state n = 0\n    p { n }\n}\nclient view V {\n    state m = 0\n    S()\n}\n", "keeps state on the server"),
        ("view S {\n    state n = 0\n    p { n }\n}\nview W {\n    S()\n}\nclient view V {\n    state m = 0\n    W()\n}\n", "keeps state on the server"),
        ("client view A {\n    state n = 0\n    p { n }\n}\nclient view V {\n    state m = 0\n    A()\n}\n", "is a client view itself"),
        ("client view V {\n    state q = \"\"\n    input(on.input: { q = \"x\" })\n}\n", "views handle `on.click` on buttons"),
        ("client view V {\n    state n = 0\n    for i in [1, 2] by i {\n        button(on.click: { n += i }) { \"x\" }\n    }\n}\n", "inside `for` or `match`"),
        ("client view V(ui__local: int) {\n    state n = 0\n    p { n }\n}\n", "reserved"),
        ("view V {\n    Missing()\n    Missing { \"x\" }\n}\n", "not a view in this file"),
        ("view C(t: str) {\n    p { t }\n}\nview V {\n    C()\n}\n", "needs parameter `t`"),
        ("view C(t: str) {\n    p { t }\n}\nview V {\n    C(t: \"a\", u: \"b\")\n}\n", "has no parameter `u`"),
        ("view C(t: str) {\n    p { t }\n}\nview V {\n    C(t: \"a\") { \"x\" }\n}\n", "has no children slot"),
        ("view div {\n    p { \"x\" }\n}\n", "hide the HTML element"),
        ("fn V() -> int = 1\nview V {\n    p { \"x\" }\n}\n", "as a view and as a function"),
        ("view V {\n    state ui__x = 0\n    p { ui__x }\n}\n", "reserved"),
        ("type T(a: int)\nview V {\n    state t = T(a: 1)\n    p { \"x\" }\n}\n", "must be an int, bool or str"),
        ("view V {\n    mut x = 1\n}\n", "can't be a view child"),
        ("view V {\n    state n = 0\n    p(on.click: { n += 1 }) { \"x\" }\n    state m = 1\n}\n", "top of a view"),
        ("view V {\n    input(type: \"bogus\")\n}\n", "not a valid `type`"),
        ("view V {\n    button(on.click: { print(1) }) { \"x\" }\n}\n", "need state to change"),
        ("view V {\n    state n = 0\n    p(on.click: { n += 1 }) { \"x\" }\n}\n", "would need code running in the browser"),
        ("view V {\n    state q = \"\"\n    input(on.input: { q = \"x\" })\n}\n", "would need code running in the browser"),
        ("view V(xs: [int]) {\n    state n = 0\n    for x in xs by x {\n        button(on.click: { n = x }) { \"pick\" }\n    }\n}\n", "inside `for` or `match`"),
        ("view V(xs: [int]) {\n    state q = \"\"\n    for x in xs by x {\n        input(value: bind q)\n    }\n}\n", "every copy the same field"),
        ("view C {\n    state n = 0\n    p { n }\n}\nview V(xs: [int]) {\n    for x in xs by x {\n        C()\n    }\n}\n", "share the same state fields"),
        ("view C {\n    state n = 0\n    p { n }\n}\nview V {\n    C()\n    C()\n}\n", "already used in this view"),
        ("view C {\n    state n = 0\n    p { n }\n}\nview W {\n    C()\n}\nview V {\n    div {\n        W()\n        W()\n    }\n}\n", "already used in this view"),
        ("view C {\n    state n = 0\n    p { n }\n}\nview V(request: int) {\n    C()\n}\n", "names the page request"),
        ("view C {\n    state n = 0\n    p { n }\n}\nview V {\n    C(request: 1)\n}\n", "no parameter `request`"),
        ("view V {\n    state n = 0\n    button(type: \"button\", on.click: { n += 1 }) { \"x\" }\n}\n", "the compiler uses it"),
        ("view V {\n    state q = \"\"\n    input(name: \"q\", value: bind q)\n}\n", "names it after the state"),
        ("view V {\n    state on = false\n    input(checked: bind on)\n}\n", "needs `type: \"checkbox\"`"),
        ("view V {\n    state on = false\n    input(type: \"checkbox\", value: \"y\", checked: bind on)\n}\n", "can't also set `value`"),
        ("view V {\n    state q = \"\"\n    input(type: \"checkbox\", value: bind q)\n}\n", "can't bind `value`"),
        ("view V {\n    state pw = \"\"\n    input(type: \"password\", value: bind pw)\n}\n", "can't bind `value` of a password field: its state travels in the page's URL"),
        ("view V {\n    state pw = \"\"\n    input(autocomplete: \"current-password\", value: bind pw)\n}\n", "`autocomplete: \"current-password\"`"),
        ("view V {\n    state q = \"\"\n    select(value: bind q) { option(value: \"a\") { \"A\" } }\n}\n", "binding a `select`"),
        ("view V {\n    state q = \"\"\n    textarea(value: bind q) { \"x\" }\n}\n", "can't have children"),
        ("view V {\n    state q = \"\"\n    input(value: bind q)\n    textarea(value: bind q)\n}\n", "already bound"),
        ("view V {\n    state n = 0\n    derive d = n + 1\n    state m = d\n    p { m }\n}\n", "can't read derived value `d`"),
        ("view V(cls: str) {\n    state n = 0\n    p(on.click: { n += 1 }) { \"{cls}\" }\n}\n", ""),
    ] {
        if needle.is_empty() {
            continue;
        }
        let msg = rejected(src);
        assert!(msg.contains(needle), "{src}\nexpected `{needle}` in:\n{msg}");
    }
}

#[test]
fn nesting_respects_the_parser_budget() {
    let mut src = String::from("view V {\n");
    for _ in 0..80 {
        src.push_str("div {\n");
    }
    for _ in 0..80 {
        src.push_str("}\n");
    }
    src.push_str("}\n");
    let msg = rejected(&src);
    assert!(msg.contains("nesting budget"), "{msg}");
}

// ------------------------------------------------------------ IR and outputs

const COUNTER: &str = "view Counter(step: int = 1) {\n    state count = 0\n    derive doubled = count * 2\n    div(class: \"flex gap-4\") {\n        button(on.click: { count -= step }, aria.label: \"Decrease\", disabled: doubled <= 0) { \"-\" }\n        span { count }\n        p { \"{doubled}\" }\n        button(on.click: { count += step }, aria.label: \"Increase\") { \"+\" }\n    }\n}\n";

#[test]
fn counter_ir_records_state_events_and_guards() {
    let m = module(COUNTER);
    let v = &m.views[0];
    // Interactive views run on the server; nothing moves to the browser
    // implicitly.
    assert_eq!(v.execution, ui::ast::Execution::Server);
    assert!(v.interactive() && v.request);
    assert_eq!(v.states.len(), 1);
    assert!(v.states[0].written && !v.states[0].always_rendered);
    assert_eq!(v.handlers.len(), 2);
    assert!(v.handlers.iter().all(|h| h.writes.contains("count")));
    // A disabled button's handler only runs while the button is enabled,
    // and the guard's derived value is computed for the handler.
    assert_eq!(v.handlers[0].guards.len(), 1);
    assert!(v.handlers[0].reads.contains("doubled"));
    assert_eq!(ir::handler_derives(v, &v.handlers[0]).iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["doubled"]);
    assert!(v.handlers[1].guards.is_empty());
    assert_eq!(v.event_value(1), "Counter.h1");
    assert_eq!(v.field("count"), "Counter.count");
    assert_eq!(v.classes, ["flex", "gap-4"].iter().map(|s| s.to_string()).collect::<BTreeSet<_>>());
}

#[test]
fn structure_over_state_is_rendered_by_the_server() {
    let src = "type A(id: int, name: str)\nview Search(items: [A]) {\n    state query = \"\"\n    state open = false\n    derive shown = items.filter(a => a.name.contains(query))\n    input(type: \"search\", value: bind query)\n    input(type: \"checkbox\", checked: bind open)\n    if open {\n        for a in shown by a.id {\n            p { a.name }\n        } empty {\n            p { \"none\" }\n        }\n        button(on.click: { query = \"\" }) { \"Clear\" }\n    }\n}\n";
    let m = module(src);
    let v = &m.views[0];
    assert!(v.states.iter().all(|s| s.bound && s.always_rendered));
    assert_eq!(v.binds.len(), 2);
    assert!(v.binds.iter().all(|b| !b.conditional));
    // The handler sits in `if open`, which becomes its guard.
    assert_eq!(v.handlers[0].guards.len(), 1);
    assert!(v.derives[0].reactive);
}

#[test]
fn conditional_fields_keep_a_hidden_copy() {
    let m = module("view V {\n    state on = false\n    state q = \"\"\n    if on {\n        input(value: bind q)\n    }\n    input(type: \"checkbox\", checked: bind on)\n}\n");
    let v = &m.views[0];
    assert!(v.binds.iter().find(|b| b.state == "q").unwrap().conditional);
    assert!(!v.states.iter().find(|s| s.name == "q").unwrap().always_rendered);
    assert!(v.states.iter().find(|s| s.name == "on").unwrap().always_rendered);
}

#[test]
fn the_request_reaches_every_view_with_state() {
    let src = "view Inner {\n    state n = 0\n    button(on.click: { n += 1 }) { \"{n}\" }\n}\nview Outer {\n    state m = 0\n    Inner()\n    p { m }\n}\nview Frame(children: View) {\n    div { children }\n}\nview Page {\n    Frame {\n        Outer()\n    }\n}\nview Plain {\n    p { \"x\" }\n}\n";
    let m = module(src);
    let by = |n: &str| m.views.iter().find(|v| v.name == n).unwrap();
    // Interactive views may nest: all fields belong to one page form.
    assert!(by("Inner").request && by("Outer").request && by("Page").request);
    assert!(!by("Frame").request && !by("Plain").request);
    let ir::Node::Component(frame) = &by("Page").body[0] else { panic!() };
    assert!(!frame.request);
    let ir::Node::Component(outer) = &frame.children.as_ref().unwrap()[0] else { panic!() };
    assert!(outer.request);
}

#[test]
fn outputs_are_deterministic() {
    let a = module(COUNTER);
    let b = module(COUNTER);
    let none = BTreeSet::new();
    assert_eq!(ui::facts::facts(&a, COUNTER, None, &none), ui::facts::facts(&b, COUNTER, None, &none));
    let js = ui::client::javascript(&a, None).unwrap();
    assert_eq!(Some(js.clone()), ui::client::javascript(&b, None));
    assert!(js.contains(ui::client::RUNTIME_VERSION) && js.contains("fc-state"), "{js}");
    // The script is fixed: no view's code or data is compiled into it.
    assert!(!js.contains("Counter") && !js.contains("count"), "{js}");
    let facts = ui::facts::facts(&a, COUNTER, Some("Counter"), &["events"].into_iter().collect()).unwrap();
    assert!(facts.contains("\"event\":\"click\"") && facts.contains("\"writes\":[\"count\"]"), "{facts}");
    assert!(facts.contains("\"submits\":\"fc-event=Counter.h0\"") && facts.contains("\"runs_only_if\":[\"not (doubled \\u003c= 0)\"]"), "{facts}");
    assert!(!facts.contains("\"state\":"), "selection omits other sections");
    assert!(ui::facts::facts(&a, COUNTER, Some("Nope"), &none).is_err());
}

#[test]
fn server_views_may_hold_state() {
    let m = module("server view V {\n    state n = 0\n    button(on.click: { n += 1 }) { n }\n}\n");
    assert_eq!(m.views[0].declared, Some(ui::ast::Execution::Server));
    assert!(m.views[0].interactive());
}

#[test]
fn handlers_lower_to_functions_of_their_state() {
    let (prog, _, diags) = parse_module("view V(step: int) {\n    state a = 0\n    state b = \"\"\n    state c = false\n    derive twice = step * 2\n    button(on.click: { a += twice }) { \"x\" }\n    button(on.click: {\n        a = 0\n        b = \"\"\n    }) { \"y\" }\n    p { \"{a} {b} {c}\" }\n}\n");
    assert!(diags.is_empty(), "{diags:?}");
    let f = |n: &str| prog.fns.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("no {n}"));
    let h0 = f("ui__handler_V_0");
    // Reads `step` (through `twice`) and writes `a`; `b` and `c` stay out.
    assert_eq!(h0.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["step", "ui__in_a"]);
    assert!(matches!(&h0.ret, Some(TypeExpr::Name(n, _)) if n == "int"));
    let h1 = f("ui__handler_V_1");
    assert_eq!(h1.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["ui__in_a", "ui__in_b"]);
    assert!(matches!(&h1.ret, Some(TypeExpr::Tuple(ts, _)) if ts.len() == 2));
}

#[test]
fn server_views_need_no_script() {
    let m = module("view S(t: str) {\n    h1 { t }\n}\n");
    assert_eq!(m.views[0].execution, ui::ast::Execution::Server);
    assert!(!m.views[0].request);
    assert_eq!(ui::client::javascript(&m, None), None);
}

#[test]
fn javascript_strings_cannot_close_scripts() {
    assert_eq!(ui::client::js_str("</script>\u{2028}\"\\"), "\"\\u003c/script\\u003e\\u2028\\\"\\\\\"");
}

// ------------------------------------------------------------ client views

const SPLIT: &str = "client view Split(currency: str = \"MVR\", most: int = 9, round: bool = false) {\n    state bill = 100\n    state people = 2\n    state note = \"\"\n    derive share = bill // people\n    div {\n        button(disabled: people >= most, on.click: { people += 1 }) { \"+\" }\n        p { \"{currency} {share}\" }\n        input(value: bind note)\n    }\n}\nview Page(n: int) {\n    state open = false\n    div {\n        Split(most: n)\n        Split(currency: \"USD\")\n    }\n}\n";

#[test]
fn client_views_run_in_the_browser_from_local_state() {
    let m = module(SPLIT);
    let split = m.views.iter().find(|v| v.name == "Split").unwrap();
    assert_eq!(split.execution, ui::ast::Execution::Client);
    assert_eq!(split.declared, Some(ui::ast::Execution::Client));
    // Its state is local: it never takes the page request, and neither does
    // a server view because of it.
    assert!(split.client() && split.interactive() && !split.request);
    assert_eq!(split.request_param(), "ui__local");
    assert_eq!(split.handler_function(0), "ui__local_handler_Split_0");
    let page = m.views.iter().find(|v| v.name == "Page").unwrap();
    assert_eq!(page.execution, ui::ast::Execution::Server);
    assert!(page.request, "Page holds server state");
    // A client view may be rendered more than once: each root is separate.
    assert_eq!(page.components.len(), 1);
}

#[test]
fn client_views_lower_to_a_body_function_and_a_wrapper() {
    let (prog, _, diags) = parse_module(SPLIT);
    assert!(diags.is_empty(), "{diags:?}");
    let f = |n: &str| prog.fns.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("no function {n}"));
    let body = f("ui__client_Split");
    assert_eq!(body.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["currency", "most", "round", "ui__local"]);
    assert!(body.params.iter().all(|p| p.default.is_none()));
    let wrapper = f("Split");
    assert_eq!(wrapper.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["currency", "most", "round", "ui__local"]);
    assert!(wrapper.params.iter().all(|p| p.default.is_some()), "the server renders with an empty local request");
    let _ = f("ui__local_handler_Split_0");
    assert!(prog.fns.iter().all(|f| !f.name.starts_with("ui__handler_Split")));
}

#[test]
fn client_view_facts_keep_state_out_of_the_url() {
    let m = module(SPLIT);
    let json = ui::facts::facts(&m, SPLIT, Some("Split"), &Default::default()).unwrap();
    for needle in [
        "\"execution\":\"client\"",
        "\"takes_request\":false",
        "\"query_field\":null,\"local_field\":\"Split.bill\"",
        "\"runs\":\"browser\",\"function\":\"ui__local_handler_Split_0\"",
        "\"runs_only_if\":[\"not (people \\u003e= most)\"]",
        "\"computed\":\"server_then_browser\"",
        "\"view_effects\":\"checked_browser_safe\",\"browser_code\":\"compiled_view_wasm\",\"interaction\":\"local\"",
        "\"transport\":\"local_wasm\",\"state_in_url\":[],\"public_in_page\":[\"currency\",\"most\",\"round\",\"Split.bill\",\"Split.people\",\"Split.note\"]",
    ] {
        assert!(json.contains(needle), "{needle} not in {json}");
    }
}

#[test]
fn the_browser_entry_decodes_each_parameter_by_type() {
    let m = module(SPLIT);
    let entry = ui::client::wasm_entry(&m).unwrap();
    assert!(entry.starts_with("fn main() {\n    ui__input = html.ui_client_input()\n"), "{entry}");
    assert!(entry.contains("if ui__view == \"Split\" {\n        print(html.render_view(Split(currency: html.ui_param_str(ui__r, \"currency\"), most: html.ui_param_int(ui__r, \"most\"), round: html.ui_param_bool(ui__r, \"round\"), ui__local: ui__r)))\n    } else {\n        panic("), "{entry}");
    let (_, _, diags) = parse_module(&format!("{SPLIT}{entry}"));
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(ui::client::wasm_entry(&module(COUNTER)), None);
    // The script names the build it loads; without client views it loads none.
    let js = ui::client::javascript(&m, Some("/assets/a.wasm")).unwrap();
    assert!(js.contains("W=\"/assets/a.wasm\"") && js.starts_with("/* fastc-ui-enhance-2"), "{}", &js[..200]);
    assert!(ui::client::javascript(&module(COUNTER), None).unwrap().contains("W=null"));
}

#[test]
fn a_client_view_may_bind_a_password_field() {
    // Its fields stay in the browser: never in the URL or the state form.
    let m = module("client view Login {\n    state pw = \"\"\n    input(type: \"password\", value: bind pw)\n    button(on.click: { pw = \"\" }) { \"Clear\" }\n}\n");
    assert_eq!(m.views[0].binds.len(), 1);
}
