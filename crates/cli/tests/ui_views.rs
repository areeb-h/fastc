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
fn inline_conditionals_string_urls_and_empty_classes() {
    let root = dir("ergonomics");
    let src = r#"type Todo(id: int, title: str, done: bool)

view Row(todo: Todo) {
    li(class: if todo.done then "done" else "") {
        a(href: "/todos/{todo.id}/edit?from={todo.title}") { if todo.done then "☑" else "☐" }
        span { todo.title }
    }
}

fn main() {
    print(html.render_view(Row(Todo(id: 7, title: "a b/c?d#e&f", done: false))))
    print(html.render_view(Row(Todo(id: 8, title: "~ok-._", done: true))))
}
"#;
    std::fs::write(root.join("app.fc"), src).unwrap();
    let out = fastc(&root, &["run", "app.fc"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let html = text(&out.stdout);
    let lines: Vec<&str> = html.lines().collect();
    assert_eq!(lines[0], "<li><a href=\"/todos/7/edit?from=a%20b%2Fc%3Fd%23e%26f\">☐</a><span>a b/c?d#e&amp;f</span></li>");
    assert_eq!(lines[1], "<li class=\"done\"><a href=\"/todos/8/edit?from=~ok-._\">☑</a><span>~ok-._</span></li>");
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
        // URLs are checked local URLs: a string literal is checked at
        // compile time, and any other `str` is refused.
        ("view V {\n    a(href: \"javascript:alert(1)\") { \"x\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "is not a local URL"),
        ("view V {\n    a(href: \"//evil.example/x\") { \"x\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "must start with one `/`"),
        ("view V(base: str) {\n    a(href: \"{base}/x\") { \"x\" }\n}\nfn main() {\n    print(html.render_view(V(\"/a\")))\n}\n", "must start with `/`"),
        ("view V {\n    a(href: \"/a b\") { \"x\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "can't contain"),
        ("view V(to: str) {\n    a(href: to) { \"x\" }\n}\nfn main() {\n    print(html.render_view(V(\"/a\")))\n}\n", "LocalUrl"),
        // An inline conditional child is type checked like any child.
        ("type Money(minor: int)\nview V(ok: bool, m: Money) {\n    p { if ok then m else m }\n}\nfn main() {\n    print(html.render_view(V(true, Money(minor: 1))))\n}\n", "ui_put"),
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
        // A client view runs in the browser: none of it may write output...
        ("fn noisy(n: int) -> int {\n    print(n)\n    n + 1\n}\nclient view V {\n    state n = 0\n    derive m = noisy(n)\n    p { m }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "this client view runs in the browser, but it writes output"),
        // ...its handlers included...
        ("fn noisy(n: int) -> int {\n    print(n)\n    n + 1\n}\nclient view V {\n    state n = 0\n    button(on.click: { n = noisy(n) }) { n }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "this client view runs in the browser, but it writes output"),
        // ...or reach C (files, network, databases), which the browser lacks.
        ("import std.crypto\nclient view V {\n    state n = 0\n    derive same = crypto.same(\"a\", \"b\")\n    p { \"{same}\" }\n}\nfn main() {\n    print(html.render_view(V()))\n}\n", "this client view runs in the browser, but it calls code whose effects can't be established"),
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
    assert!(f.starts_with("{\"schema\":\"fastc-ui-facts-3\""), "{f}");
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
    assert!(js.contains("fastc-ui-enhance-3") && js.contains("W=null") && !js.contains("Counter") && !js.contains("eval(") && !js.contains("innerHTML"), "{js}");

    // The generated module is ordinary Fastc that the app imports.
    std::fs::write(root.join("page.fc"), "import ui_assets\n\nfn main() {\n    print(ui_assets.script_urls().count())\n}\n").unwrap();
    let run = fastc(&root, &["run", "page.fc"]);
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(text(&run.stdout), "1\n");

    let bad = fastc(&root, &["ui", "assets", "--out-dir", "x", "--url-prefix", "//evil/", "--module", "m.fc"]);
    assert_eq!(bad.status.code(), Some(2));
}

const CLIENT: &str = r#"client view Split(currency: str = "MVR", most: int = 6) {
    state bill = 100
    state people = 2
    state note = ""
    state round = false
    derive count = if people < 1 then 1 else people
    derive share = bill // count
    derive exact = bill.to_float() / count.to_float()
    div {
        button(id: "add", disabled: people >= most, on.click: { people += 1 }) { "+" }
        button(id: "more", on.click: { bill = bill * 3 + 7 }) { "bill" }
        p(id: "share") { "{currency} {share} ({exact})" }
        input(value: bind note)
        input(type: "checkbox", checked: bind round)
        if note != "" {
            p { "For: {note}" }
        }
    }
}

view Page(step: int) {
    state open = false
    div {
        Split(most: step)
        Split(currency: "<USD>")
    }
}
"#;

const REQUESTS: [&str; 6] = [
    "",
    "Split.people=2&fc-event=Split.h0",
    "Split.people=6&fc-event=Split.h0",
    "Split.bill=100&Split.people=3&fc-event=Split.h1&Split.note=caf%C3%A9+%3Cb%3E",
    "Split.bill=12345678901&Split.people=7&Split.round=false&Split.round=true",
    "Split.bill=oops&Split.people=0&Split.note=x",
];

#[test]
fn client_views_render_on_the_server_with_local_roots() {
    let root = dir("client-ssr");
    std::fs::write(root.join("app.fc"), format!("{CLIENT}\nfn main() {{\n    print(html.render_view(Page(step: 4)))\n    print(html.render(html.ui_document(\"t\", [], [], Page(step: 4))))\n}}\n")).unwrap();
    let out = fastc(&root, &["run", "app.fc"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let s = text(&out.stdout);
    let lines: Vec<&str> = s.lines().collect();
    // Each root names its view and the parameters it was rendered with;
    // buttons don't submit, fields are local, and nothing joins the URL.
    assert!(lines[0].contains("<div data-fc-client=\"Split\" data-fc-params=\"currency=MVR&amp;most=4\"><input type=\"hidden\" data-fc-field=\"Split.bill\" value=\"100\">"), "{}", lines[0]);
    assert!(lines[0].contains("data-fc-params=\"currency=%3CUSD%3E&amp;most=6\""), "{}", lines[0]);
    assert!(lines[0].contains("<button id=\"add\" type=\"button\" data-fc-event=\"Split.h0\">+</button>"), "{}", lines[0]);
    assert!(lines[0].contains("<input value data-fc-field=\"Split.note\">") && lines[0].contains("<input type=\"checkbox\" data-fc-field=\"Split.round\">"), "{}", lines[0]);
    let local = &lines[0][lines[0].find("data-fc-client").unwrap()..];
    assert!(!local.contains("form=\"fc-state\"") && !local.contains(" name="), "{local}");
    assert!(lines[0].contains("<p id=\"share\">&lt;USD&gt; 50 (50.0)</p>"), "{}", lines[0]);
    // Page's own state is the only state in the page's form.
    assert!(lines[1].contains("<form id=\"fc-state\"") && lines[1].matches("form=\"fc-state\"").count() == 1, "{}", lines[1]);
}

/// clang and wasm-ld for wasm32 (or FASTC_WASM_CC and FASTC_WASM_LD), and
/// node to run the result. Without them the browser build can't be tested
/// here, and the test says so.
fn wasm_tools(root: &Path) -> bool {
    let probe = root.join("probe.c");
    std::fs::write(&probe, "int fc_probe(void) { return 1; }\n").unwrap();
    let cc = std::env::var("FASTC_WASM_CC").ok();
    let mut c = Command::new(cc.as_deref().unwrap_or("clang"));
    if cc.is_none() {
        c.arg("--target=wasm32");
    }
    let compiled = c.args(["-c", "-o"]).arg(root.join("probe.o")).arg(&probe).output().is_ok_and(|o| o.status.success());
    let ld = std::env::var("FASTC_WASM_LD").unwrap_or_else(|_| "wasm-ld".into());
    let linked = compiled && Command::new(ld).args(["--no-entry", "--export=fc_probe", "-o"]).arg(root.join("probe.wasm")).arg(root.join("probe.o")).output().is_ok_and(|o| o.status.success());
    let node = Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success());
    if !(linked && node) {
        eprintln!("skipped: no wasm32 C toolchain or node on this machine");
    }
    linked && node
}

const RUN_WASM: &str = r#"const fs=require('fs');
const mod=new WebAssembly.Module(fs.readFileSync(process.argv[2]));
for(const line of fs.readFileSync(process.argv[3],'utf8').split('\n').filter(l=>l.length)){
  const x=new WebAssembly.Instance(mod,{}).exports;
  const input=Buffer.from(JSON.parse(line));
  const at=x.fc_wasm_input(input.length);new Uint8Array(x.memory.buffer,at,input.length).set(input);
  let code;try{code=x.fc_wasm_run()}catch(_){code=x.fc_wasm_status()}
  const n=x.fc_wasm_out_len()>>>0;
  process.stdout.write('['+code+']'+Buffer.from(new Uint8Array(x.memory.buffer,x.fc_wasm_out_ptr(),n)).toString());
}
"#;

#[test]
fn the_browser_build_renders_exactly_what_the_server_does() {
    let root = dir("client-wasm");
    if !wasm_tools(&root) {
        return;
    }
    // Natively: the view rendered from each local request.
    let mut native_main = String::from("\nfn main() {\n");
    for q in REQUESTS {
        native_main.push_str(&format!("    print(html.render_view(Split(most: 6, ui__local: html.ui_request({q:?}))))\n"));
    }
    native_main.push_str("}\n");
    std::fs::write(root.join("native.fc"), format!("{CLIENT}{native_main}")).unwrap();
    let native = fastc(&root, &["run", "native.fc"]);
    assert!(native.status.success(), "{}", text(&native.stderr));
    let native: Vec<String> = text(&native.stdout).lines().map(|l| format!("[0]{l}\n")).collect();

    // In WebAssembly: the same file, built for the browser, given what the
    // page would send (the root's parameters, then the local request).
    std::fs::write(root.join("app.fc"), format!("{CLIENT}\nfn main() {{\n    print(html.render_view(Page(step: 6)))\n}}\n")).unwrap();
    let built = fastc(&root, &["ui", "wasm", "app.fc", "-o", "app.wasm"]);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let bytes = std::fs::read(root.join("app.wasm")).unwrap();
    assert_eq!(&bytes[..4], b"\0asm");
    let inputs: Vec<String> = REQUESTS.iter().map(|q| {
        let sep = if q.is_empty() { "" } else { "&" };
        format!("{:?}", format!("Split\ncurrency=MVR&most=6{sep}{q}"))
    }).collect();
    std::fs::write(root.join("inputs.txt"), inputs.join("\n")).unwrap();
    std::fs::write(root.join("run.js"), RUN_WASM).unwrap();
    let run = Command::new("node").args(["run.js", "app.wasm", "inputs.txt"]).current_dir(&root).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    assert_eq!(text(&run.stdout), native.concat());

    // A request the page could not have sent fails; it doesn't render.
    std::fs::write(root.join("bad.txt"), "\"Split\\nmost=6\"\n\"Other\\nx=1\"\n\"no newline\"\n").unwrap();
    let bad = Command::new("node").args(["run.js", "app.wasm", "bad.txt"]).current_dir(&root).output().unwrap();
    assert_eq!(text(&bad.stdout), "[101][101][101]");

    // The build is reproducible, and the script embeds its hashed URL.
    let again = fastc(&root, &["ui", "wasm", "app.fc", "-o", "again.wasm"]);
    assert!(again.status.success());
    assert_eq!(bytes, std::fs::read(root.join("again.wasm")).unwrap());
    let assets = fastc(&root, &["ui", "assets", "--out-dir", "public/assets", "--url-prefix", "/assets/", "--module", "ui_assets.fc", "--client", "app.fc"]);
    assert!(assets.status.success(), "{}", text(&assets.stderr));
    let names: Vec<String> = std::fs::read_dir(root.join("public/assets")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    let wasm = names.iter().find(|n| n.ends_with(".wasm")).expect("a wasm asset");
    let js = std::fs::read_to_string(root.join("public/assets").join(names.iter().find(|n| n.ends_with(".js")).unwrap())).unwrap();
    assert!(js.contains(&format!("W=\"/assets/{wasm}\"")), "{js}");
    let manifest = std::fs::read_to_string(root.join("public/assets/manifest.json")).unwrap();
    assert!(manifest.contains("\"kind\":\"wasm\""), "{manifest}");
    // Without a URL for the build, the script for client views is refused.
    let refused = fastc(&root, &["ui", "client", "app.fc"]);
    assert!(!refused.status.success() && text(&refused.stderr).contains("--wasm-url"));
}

/// Exact decimals (ADR 0086) in a client view: 128-bit products, division
/// and reading give the server's text on wasm32, where dividing 128 bits
/// is runtime/wasm/libc.c's.
#[test]
fn decimals_are_the_same_in_the_browser() {
    let root = dir("client-decimal");
    if !wasm_tools(&root) {
        return;
    }
    let view = r#"import std.html

fn worth(text: str) -> str {
    a = text.to_decimal(30, 6) catch -1
    tax = (a.fit(30, 6) * 0.075d).round(scale: 6, mode: HalfEven)
    third = a.div(7, scale: 7, mode: HalfUp)
    whole = a.div(0.000003d, scale: 0, mode: Floor)
    "{a} {tax} {third} {whole} {[a, a, -1].sum()} {a.to_float()} {99999999999999999999.999999999999999999d.div(-3, scale: 17, mode: Up)}"
}

client view Price {
    state amount = "AMOUNT"
    input(type: "text", value: bind amount)
    p { "{worth(amount)}" }
}
"#;
    for amount in ["149.95", "-123456789012345678901234.567891", "0.000001", "999999999999999999999999.999999", "1e3"] {
        let app = format!("{}\nfn main() {{\n    print(html.render_view(Price()))\n}}\n", view.replace("AMOUNT", amount));
        std::fs::write(root.join("app.fc"), app).unwrap();
        let native = fastc(&root, &["run", "app.fc"]);
        assert!(native.status.success(), "{}", text(&native.stderr));
        let built = fastc(&root, &["ui", "wasm", "app.fc", "-o", "app.wasm"]);
        assert!(built.status.success(), "{}", text(&built.stderr));
        std::fs::write(root.join("inputs.txt"), "\"Price\\n\"").unwrap();
        std::fs::write(root.join("run.js"), RUN_WASM).unwrap();
        let run = Command::new("node").args(["run.js", "app.wasm", "inputs.txt"]).current_dir(&root).output().unwrap();
        assert!(run.status.success(), "{}", text(&run.stderr));
        // The rendered paragraph: the page around it differs by where it runs.
        let shown = |s: &str| s.split_once("<p>").and_then(|(_, r)| r.split_once("</p>")).map(|(p, _)| p.to_string());
        let want = shown(&text(&native.stdout));
        assert!(want.is_some(), "{}", text(&native.stdout));
        assert_eq!(shown(&text(&run.stdout)), want, "{amount}");
    }
}

#[test]
fn the_browser_c_library_formats_like_the_system_one() {
    let root = dir("client-libc");
    if !wasm_tools(&root) {
        return;
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let oracle = repo.join("runtime/wasm/tests/format_oracle.c");
    let native = Command::new("cc").args(["-O2", "-o"]).arg(root.join("oracle")).arg(&oracle).output().unwrap();
    assert!(native.status.success(), "{}", text(&native.stderr));
    let expected = Command::new(root.join("oracle")).output().unwrap();
    assert!(expected.status.success());
    let cc = std::env::var("FASTC_WASM_CC").ok();
    let ld = std::env::var("FASTC_WASM_LD").unwrap_or_else(|_| "wasm-ld".into());
    for (src, obj) in [(oracle.clone(), "oracle.o"), (repo.join("runtime/wasm/libc.c"), "libc.o")] {
        let mut c = Command::new(cc.as_deref().unwrap_or("clang"));
        if cc.is_none() {
            c.arg("--target=wasm32");
        }
        let o = c.args(["-O2", "-ffreestanding", "-isystem"]).arg(repo.join("runtime/wasm/include")).arg("-c").arg(&src).arg("-o").arg(root.join(obj)).output().unwrap();
        assert!(o.status.success(), "{}", text(&o.stderr));
    }
    let link = Command::new(ld).args(["--no-entry", "--stack-first", "-z", "stack-size=1048576", "oracle.o", "libc.o", "-o", "oracle.wasm"]).current_dir(&root).output().unwrap();
    assert!(link.status.success(), "{}", text(&link.stderr));
    std::fs::write(root.join("inputs.txt"), "\"\"\n").unwrap();
    std::fs::write(root.join("run.js"), RUN_WASM).unwrap();
    let run = Command::new("node").args(["run.js", "oracle.wasm", "inputs.txt"]).current_dir(&root).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    let got = text(&run.stdout);
    let want = format!("[0]{}", text(&expected.stdout));
    assert!(got.len() > 100_000, "the oracle printed too little");
    if got != want {
        let line = got.lines().zip(want.lines()).position(|(a, b)| a != b);
        panic!("the shim and the system libc differ at line {line:?}");
    }
}
