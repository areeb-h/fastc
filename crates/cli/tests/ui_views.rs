//! Views end to end: lowering, type checking, native server-side
//! rendering, interactive round trips through the page request, the
//! enhancement script, facts and the asset pipeline, through the `fastc`
//! binary. Negative cases pin the checker's rejections that only
//! appear after lowering (types of properties, children and slots).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fastc-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fastc(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc"))
        .args(args)
        .current_dir(root)
        .env("FASTC_CACHE", root.join("cache"))
        .output()
        .unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

const APP: &str = r#"type Account(id: int, name: str, balance: str)

view Card(title: str, children: View) {
    article(class: "card") {
        h2 { title }
        children
    }
}

view Counter(step: int = 1) {
    state count = 0
    div(class: "counter") {
        button(on.click: { count -= step }, aria.label: "Decrease") { "-" }
        span { count }
        button(on.click: { count += step }, aria.label: "Increase") { "+" }
    }
}

view Dashboard(items: [Account]) {
    main {
        Card(title: "Accounts") {
            for a in items by a.id {
                p { "{a.name}: {a.balance}" }
            } empty {
                p { "No accounts" }
            }
        }
        Counter(step: 5)
    }
}

fn main() {
    print(html.render_view(Dashboard([Account(id: 1, name: "</p><script>x</script>", balance: "10"), Account(id: 2, name: "Biz", balance: "20")])))
    print(html.render_view(Dashboard([])))
}
"#;

#[test]
fn views_render_natively_with_escaping_and_slots() {
    let root = dir("render");
    std::fs::write(root.join("app.fc"), APP).unwrap();
    let out = fastc(&root, &["run", "app.fc"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let html = text(&out.stdout);
    let mut lines = html.lines();
    let first = lines.next().unwrap();
    assert!(first.starts_with("<main><article class=\"card\"><h2>Accounts</h2><p>&lt;/p&gt;&lt;script&gt;x&lt;/script&gt;: 10</p><p>Biz: 20</p></article>"), "{first}");
    assert!(first.contains("<div id=\"fc-Counter\" data-fc-view=\"Counter\"><input type=\"hidden\" form=\"fc-state\" name=\"Counter.count\" value=\"0\"><div class=\"counter\"><button aria-label=\"Decrease\" type=\"submit\" form=\"fc-state\" name=\"fc-event\" value=\"Counter.h0\" formaction=\"#fc-Counter\">-</button><span>0</span>"), "{first}");
    assert!(!first.contains("<script>"), "untrusted text stays escaped");
    assert!(lines.next().unwrap().contains("<p>No accounts</p>"));
}

#[test]
fn duplicate_loop_keys_are_rejected_at_run_time() {
    let root = dir("keys");
    std::fs::write(root.join("app.fc"), "view L(xs: [int]) {\n    ul {\n        for x in xs by x {\n            li { x }\n        }\n    }\n}\n\nfn main() {\n    print(html.render_view(L([1, 2, 1])))\n}\n").unwrap();
    let out = fastc(&root, &["run", "app.fc"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("duplicate key"), "{}", text(&out.stderr));
}

#[test]
fn checker_rejects_ill_typed_views_after_lowering() {
    let root = dir("types");
    for (src, needle) in [
        // A record has no display contract, so it is not implicitly shown.
        ("type Money(minor: int, currency: str)\nview V(m: Money) {\n    p { m }\n}\nfn main() {\n    print(html.render_view(V(Money(minor: 1, currency: \"MVR\"))))\n}\n", "ui_put"),
        // Properties are typed by the web schema.
        ("view V {\n    button(disabled: \"yes\") { \"x\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "bool"),
        // URLs must be checked local URLs, never strings.
        ("view V {\n    a(href: \"javascript:alert(1)\") { \"x\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "LocalUrl"),
        // Without a block, `iframe()` is a call of an unknown function.
        ("view V {\n    div {\n        iframe()\n    }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "iframe"),
        // State is decoded by type; its initial value must match.
        ("view V {\n    state n: int = \"zero\"\n    p { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "expected int, found str"),
        // A handler is type checked like any statement.
        ("view V {\n    state n = 0\n    button(on.click: { n += \"one\" }) { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "don't support `+`"),
        // Handlers run on GET requests: no output, transitively...
        ("fn noisy(n: int) -> int {\n    print(n)\n    n + 1\n}\nview V {\n    state n = 0\n    button(on.click: { n = noisy(n) }) { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "runs on a GET request, but it writes output"),
        // ...and no C calls (files, network, databases, processes).
        ("import std.crypto\nview V {\n    state same = false\n    button(on.click: { same = crypto.same(\"a\", \"b\") }) { \"x\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "effects can't be established"),
        // Browser-local execution is reserved, not silently served.
        ("client view V {\n    state n = 0\n    button(on.click: { n += 1 }) { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "not implemented yet"),
        // Guards are type checked too: `disabled` is a bool.
        ("view V {\n    state n = 0\n    button(disabled: n, on.click: { n += 1 }) { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "needs a bool"),
    ] {
        std::fs::write(root.join("bad.fc"), src).unwrap();
        let out = fastc(&root, &["check", "bad.fc"]);
        let err = text(&out.stderr) + &text(&out.stdout);
        assert!(!out.status.success(), "accepted:\n{src}");
        assert!(err.contains(needle), "{src}\nexpected `{needle}` in:\n{err}");
    }
}

const ROUND_TRIP: &str = r#"fn next(amount: int, step: int) -> int = amount + step

view Planner(step: int = 500) {
    state deposit = 1500
    state memo = ""
    state open = false
    derive amount = if deposit < 0 then 0 else deposit
    section {
        span(id: "deposit") { amount }
        button(id: "down", disabled: amount <= 0, on.click: { deposit = amount - step }) { "-" }
        button(id: "up", on.click: { deposit = next(amount, step) }) { "+" }
        input(type: "checkbox", checked: bind open)
        if open {
            input(value: bind memo)
            button(id: "clear", on.click: { memo = "" }) { "clear" }
        }
        p(id: "memo") { memo }
    }
}

view Search(names: [str]) {
    state q = ""
    derive shown = names.filter(n => n.contains(q))
    input(type: "search", value: bind q)
    ul {
        for n in shown by n {
            li { n }
        } empty {
            li { "none" }
        }
    }
}

view Page {
    Search(names: ["alpha", "beta", "alphabet"])
    Planner()
}

fn show(query: str) {
    r = html.ui_request(query)
    body = Page(request: r)
    print(html.render_view(body))
    path = html.local_url("/app") catch panic("path")
    print(html.ui_settled_url(path, r, body) catch "-")
}

fn main() {
    show("")
    show("Planner.deposit=1500&fc-event=Planner.h1&Search.q=alpha")
    show("Planner.deposit=0&fc-event=Planner.h0")
    show("Planner.deposit=oops&Planner.memo=%3Cb%3E+x&Planner.open=false&Planner.open=true")
    show("Planner.memo=keep&Planner.open=false&fc-event=Planner.h2")
    show("Planner.memo=gone&Planner.open=true&fc-event=Planner.h2")
    print(html.render(html.ui_document("t", [], [], Page())).contains("<body><form id=\"fc-state\""))
    print(html.render(html.ui_document("t", [], [], Search(names: []))).contains("fc-state"))
}
"#;

#[test]
fn interactive_views_round_trip_through_the_request() {
    let root = dir("round");
    std::fs::write(root.join("app.fc"), ROUND_TRIP).unwrap();
    let out = fastc(&root, &["run", "app.fc"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let o = text(&out.stdout);
    let lines: Vec<&str> = o.lines().collect();
    assert_eq!(lines.len(), 14, "{o}");
    // Initial render: defaults, all three names, no event.
    assert!(lines[0].contains("<span id=\"deposit\">1500</span>") && lines[0].contains("<li>alphabet</li>"), "{}", lines[0]);
    assert!(lines[0].contains("<input type=\"hidden\" form=\"fc-state\" name=\"Planner.open\" value=\"false\"><input type=\"checkbox\" form=\"fc-state\" name=\"Planner.open\" value=\"true\">"), "{}", lines[0]);
    assert!(!lines[0].contains("name=\"Search.q\" value=\"\"><input type=\"search\""), "an always-rendered field needs no hidden copy: {}", lines[0]);
    assert_eq!(lines[1], "-");
    // `+` ran natively; the other view's state is kept and filters the loop.
    assert!(lines[2].contains("<span id=\"deposit\">2000</span>") && lines[2].contains("<li>alpha</li><li>alphabet</li>") && !lines[2].contains("<li>beta</li>"), "{}", lines[2]);
    assert_eq!(lines[3], "/app?Search.q=alpha&Planner.deposit=2000&Planner.memo=&Planner.open=false#fc-Planner");
    // A disabled button's event is ignored, whatever the URL says.
    assert!(lines[4].contains("<span id=\"deposit\">0</span>") && lines[4].contains("id=\"down\" disabled"), "{}", lines[4]);
    assert!(lines[5].contains("Planner.deposit=0&"), "{}", lines[5]);
    // Invalid input falls back to the initial value; the last value wins;
    // text is escaped.
    assert!(lines[6].contains("<span id=\"deposit\">1500</span>") && lines[6].contains("<p id=\"memo\">&lt;b&gt; x</p>") && lines[6].contains("value=\"&lt;b&gt; x\""), "{}", lines[6]);
    // `clear` is inside `if open`: with the box unchecked it can't fire.
    assert!(lines[8].contains("<p id=\"memo\">keep</p>") && !lines[8].contains("id=\"clear\""), "{}", lines[8]);
    assert!(lines[10].contains("<p id=\"memo\"></p>"), "{}", lines[10]);
    assert_eq!(lines[12], "true", "the state form comes first when the page is interactive");
    assert_eq!(lines[13], "true");
}

#[test]
fn facts_script_and_assets_come_from_checked_views() {
    let root = dir("tools");
    std::fs::write(root.join("app.fc"), APP).unwrap();
    let facts = fastc(&root, &["ui", "facts", "app.fc", "--view", "Counter", "--select", "state,events,boundary"]);
    assert!(facts.status.success(), "{}", text(&facts.stderr));
    let f = text(&facts.stdout);
    assert!(f.starts_with("{\"schema\":\"fastc-ui-facts-2\""), "{f}");
    assert!(f.contains("\"execution\":\"server\",\"interactive\":true,\"declared_execution\":null") && f.contains("\"function\":\"ui__handler_Counter_0\",\"allowed_effects\":\"view_state_only\"") && f.contains("\"writes\":[\"count\"]") && f.contains("\"query_field\":\"Counter.count\"") && f.contains("\"transport\":\"form_get\""), "{f}");
    assert_eq!(f, text(&fastc(&root, &["ui", "facts", "app.fc", "--view", "Counter", "--select", "state,events,boundary"]).stdout), "deterministic");

    let classes = fastc(&root, &["ui", "classes", "app.fc"]);
    assert_eq!(text(&classes.stdout), "card\ncounter\n");

    std::fs::write(root.join("site.css"), "body{margin:0}\n").unwrap();
    let assets = fastc(&root, &["ui", "assets", "--out-dir", "public/assets", "--url-prefix", "/assets/", "--module", "ui_assets.fc", "--client", "app.fc", "--css", "site.css"]);
    assert!(assets.status.success(), "{}", text(&assets.stderr));
    let module = std::fs::read_to_string(root.join("ui_assets.fc")).unwrap();
    assert!(module.contains("export fn stylesheet_urls() -> [str] = [\"/assets/site.") && module.contains("export fn script_urls() -> [str] = [\"/assets/fastc-ui."), "{module}");
    let names: Vec<String> = std::fs::read_dir(root.join("public/assets")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().any(|n| n.starts_with("fastc-ui.") && n.ends_with(".js")), "{names:?}");
    assert!(names.contains(&"manifest.json".to_string()));
    let js_name = names.iter().find(|n| n.ends_with(".js")).unwrap();
    let js = std::fs::read_to_string(root.join("public/assets").join(js_name)).unwrap();
    assert!(js.contains("fastc-ui-enhance-1") && !js.contains("Counter") && !js.contains("eval(") && !js.contains("innerHTML"), "{js}");

    // The generated module is ordinary Fastc that the app imports.
    std::fs::write(root.join("page.fc"), "import ui_assets\n\nfn main() {\n    print(ui_assets.script_urls().count())\n}\n").unwrap();
    let run = fastc(&root, &["run", "page.fc"]);
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(text(&run.stdout), "1\n");

    let bad = fastc(&root, &["ui", "assets", "--out-dir", "x", "--url-prefix", "//evil/", "--module", "m.fc"]);
    assert_eq!(bad.status.code(), Some(2));
}
