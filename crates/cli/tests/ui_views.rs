//! Views end to end: lowering, type checking, native server-side
//! rendering, browser code, facts and the asset pipeline, through the
//! `fastc` binary. Negative cases pin the checker's rejections that only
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
    assert!(first.contains("<div class=\"counter\" data-fc-view=\"Counter\" data-fc-s0=\"0\" data-fc-c0=\"5\">"), "{first}");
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
        // A secret never crosses into browser code: browser text that
        // reads it would serialize it onto the page.
        ("import std.secret.{Secret}\nview V(token: Secret[str]) {\n    state n = 0\n    p(on.click: { n += 1 }) { \"{n} {token}\" }\n}\nfn main() {\n}\n", "not int, bool or str"),
        // A handler is type checked like any statement.
        ("view V {\n    state n = 0\n    p(on.click: { n += \"one\" }) { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "int state `n`"),
    ] {
        std::fs::write(root.join("bad.fc"), src).unwrap();
        let out = fastc(&root, &["check", "bad.fc"]);
        let err = text(&out.stderr) + &text(&out.stdout);
        assert!(!out.status.success(), "accepted:\n{src}");
        assert!(err.contains(needle), "{src}\nexpected `{needle}` in:\n{err}");
    }
}

#[test]
fn facts_client_code_and_assets_come_from_checked_views() {
    let root = dir("tools");
    std::fs::write(root.join("app.fc"), APP).unwrap();
    let facts = fastc(&root, &["ui", "facts", "app.fc", "--view", "Counter", "--select", "state,events,boundary"]);
    assert!(facts.status.success(), "{}", text(&facts.stderr));
    let f = text(&facts.stdout);
    assert!(f.starts_with("{\"schema\":\"fastc-ui-facts-1\""), "{f}");
    assert!(f.contains("\"execution\":\"client\"") && f.contains("\"writes\":[\"count\"]") && f.contains("\"source\":\"param\""), "{f}");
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
    assert!(js.contains("\"Counter\":{s:[\"int\"]") && !js.contains("eval(") && !js.contains("innerHTML"), "{js}");

    // The generated module is ordinary Fastc that the app imports.
    std::fs::write(root.join("page.fc"), "import ui_assets\n\nfn main() {\n    print(ui_assets.script_urls().count())\n}\n").unwrap();
    let run = fastc(&root, &["run", "page.fc"]);
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(text(&run.stdout), "1\n");

    let bad = fastc(&root, &["ui", "assets", "--out-dir", "x", "--url-prefix", "//evil/", "--module", "m.fc"]);
    assert_eq!(bad.status.code(), Some(2));
}
