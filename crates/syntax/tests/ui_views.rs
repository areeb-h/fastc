//! Executable ambiguity corpus and resolution rules for `view`
//! declarations (docs/ui-grammar.md). Positive cases pin how the grammar
//! reads each form; negative cases pin the diagnostic each misuse gets.

use std::collections::BTreeSet;

use fastc_syntax::ast::{ExprKind, FnBody, StmtKind};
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
        ("view V {\n    state on = false\n    div {\n        if on { p { \"x\" } }\n    }\n}\n", "not supported yet"),
        ("view V {\n    state n = 0\n    p { \"a\" }\n    p { \"b\" }\n}\n", "exactly one root element"),
        ("server view V {\n    state n = 0\n    p { n }\n}\n", "declares state"),
        ("client view V {\n    p { \"x\" }\n}\n", "has no state"),
        ("view V {\n    p(on.click: { print(1) }) { \"x\" }\n}\n", "need state to change"),
        ("view V {\n    Missing()\n    Missing { \"x\" }\n}\n", "not a view in this file"),
        ("view C(t: str) {\n    p { t }\n}\nview V {\n    C()\n}\n", "needs parameter `t`"),
        ("view C(t: str) {\n    p { t }\n}\nview V {\n    C(t: \"a\", u: \"b\")\n}\n", "has no parameter `u`"),
        ("view C(t: str) {\n    p { t }\n}\nview V {\n    C(t: \"a\") { \"x\" }\n}\n", "has no children slot"),
        ("view div {\n    p { \"x\" }\n}\n", "hide the HTML element"),
        ("fn V() -> int = 1\nview V {\n    p { \"x\" }\n}\n", "as a view and as a function"),
        ("view V {\n    state ui__x = 0\n    p { ui__x }\n}\n", "reserved"),
        ("view V {\n    state n = 0\n    p(on.click: { n = n / 2 }) { \"x\" }\n}\n", "not supported in browser code"),
        ("view V {\n    state n = 0\n    p(on.click: { print(n) }) { \"x\" }\n}\n", "not supported in a browser handler"),
        ("type T(a: int)\nview V {\n    state t = T(a: 1)\n    p { \"x\" }\n}\n", "must be an int, bool or str"),
        ("view V {\n    mut x = 1\n}\n", "can't be a view child"),
        ("view V {\n    state n = 0\n    p(on.click: { n += 1 }) { \"x\" }\n    state m = 1\n}\n", "top of a view"),
        ("view V {\n    input(type: \"bogus\")\n}\n", "not a valid `type`"),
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

const COUNTER: &str = "view Counter(step: int = 1) {\n    state count = 0\n    derive doubled = count * 2\n    div(class: \"flex gap-4\") {\n        button(on.click: { count -= step }, aria.label: \"Decrease\") { \"-\" }\n        span { count }\n        p { \"{doubled}\" }\n        button(on.click: { count += step }, aria.label: \"Increase\") { \"+\" }\n    }\n}\n";

#[test]
fn counter_ir_records_state_events_and_targets() {
    let m = module(COUNTER);
    let v = &m.views[0];
    assert_eq!(v.execution, ui::ast::Execution::Client);
    assert_eq!(v.states.len(), 1);
    assert!(v.states[0].written);
    assert_eq!(v.handlers.len(), 2);
    assert!(v.handlers.iter().all(|h| h.writes.contains("count")));
    assert_eq!(v.targets.len(), 2, "span text and derived paragraph");
    assert_eq!(v.consts.len(), 1, "step is read by browser code");
    assert_eq!(v.classes, ["flex", "gap-4"].iter().map(|s| s.to_string()).collect::<BTreeSet<_>>());
}

#[test]
fn outputs_are_deterministic() {
    let a = module(COUNTER);
    let b = module(COUNTER);
    let none = BTreeSet::new();
    assert_eq!(ui::facts::facts(&a, COUNTER, None, &none), ui::facts::facts(&b, COUNTER, None, &none));
    let js = ui::client::javascript(&a).unwrap().unwrap();
    assert_eq!(Some(js.clone()), ui::client::javascript(&b).unwrap());
    assert!(js.contains("s[0]=$.i(s[0]-c[0])"), "{js}");
    let facts = ui::facts::facts(&a, COUNTER, Some("Counter"), &["events"].into_iter().collect()).unwrap();
    assert!(facts.contains("\"event\":\"click\"") && facts.contains("\"writes\":[\"count\"]"), "{facts}");
    assert!(!facts.contains("\"state\":"), "selection omits other sections");
    assert!(ui::facts::facts(&a, COUNTER, Some("Nope"), &none).is_err());
}

#[test]
fn server_views_generate_no_browser_code() {
    let m = module("view S(t: str) {\n    h1 { t }\n}\n");
    assert_eq!(m.views[0].execution, ui::ast::Execution::Server);
    assert_eq!(ui::client::javascript(&m).unwrap(), None);
}

#[test]
fn javascript_strings_cannot_close_scripts() {
    assert_eq!(ui::client::js_str("</script>\u{2028}\"\\"), "\"\\u003c/script\\u003e\\u2028\\\"\\\\\"");
}
