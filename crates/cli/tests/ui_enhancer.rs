//! The enhancement script's event queue, run under node with a small
//! stand-in for the DOM: while the server is slow, at most 32 events
//! wait; at that point the state form's event buttons are disabled, so a
//! click is never accepted and then lost, and only the buttons the script
//! disabled are enabled again as the queue drains.

use std::path::PathBuf;
use std::process::Command;

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fastc-ui-enhancer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const APP: &str = "view Counter() {\n    state count = 0\n    button(on.click: { count += 1 }) {\n        \"+\"\n    }\n    span { count }\n}\n\nfn main() {\n    print(html.render_view(Counter()))\n}\n";

// Each fetch waits until the test answers it with an empty page that still
// has the state form, which is a successful round trip.
const HARNESS: &str = r#"
const pending = [], warnings = [], listeners = {};
class HTMLFormElement {}
const form = new HTMLFormElement();
form.id = "fc-state";
const button = (disabled) => {
  const attrs = new Map();
  return { form, name: "fc-event", value: "Counter.h0", disabled,
    setAttribute: (k, v) => attrs.set(k, v), removeAttribute: k => attrs.delete(k),
    hasAttribute: k => attrs.has(k), held: () => attrs.has("data-fc-held") };
};
const plus = button(false), off = button(true);
const node = () => ({ nodeType: 1, nodeName: "BODY", tagName: "BODY", attributes: [], childNodes: [],
  hasAttribute: () => false, getAttribute: () => null });
globalThis.HTMLFormElement = HTMLFormElement;
globalThis.FormData = class { constructor() {} [Symbol.iterator]() { return [][Symbol.iterator](); } };
globalThis.document = {
  body: node(), activeElement: null, title: "",
  getElementById: id => id === "fc-state" ? form : null,
  querySelectorAll: sel => sel === "button[name]" ? [plus, off] : [],
  addEventListener: (type, f) => (listeners[type] = listeners[type] || []).push(f),
};
globalThis.location = { pathname: "/", search: "", origin: "http://app", assign: u => { throw new Error("navigated to " + u); } };
globalThis.history = { state: null, replaceState: () => {} };
globalThis.DOMParser = class { parseFromString() { return { body: node(), title: "", getElementById: id => id === "fc-state" ? form : null }; } };
globalThis.fetch = url => new Promise(resolve => pending.push({ url, answer: () => resolve({
  ok: true, url: "http://app/", headers: { get: () => "text/html" }, text: async () => "" }) }));
console.warn = m => warnings.push(m);
require("./enh.js");
const tick = () => new Promise(r => setImmediate(r));
const click = () => listeners.submit.forEach(f => f({ target: form, submitter: plus, preventDefault() {} }));
const check = (ok, what) => { if (!ok) { console.log("FAIL " + what); process.exit(1); } };
(async () => {
  // A browser fires no event from a disabled button.
  let accepted = 0;
  for (let i = 0; i < 40 && !plus.disabled; i++) { click(); accepted++; await tick(); }
  check(accepted === 33, "33 events accepted (1 sent, 32 waiting), not " + accepted);
  check(plus.disabled && plus.held(), "the event button is held while 32 wait");
  check(off.disabled && !off.held(), "a button the server disabled is not marked");
  check(pending.length === 1, "one request at a time, not " + pending.length);
  click(); await tick();
  check(warnings.length === 1 && pending.length === 1, "an event past the limit is reported, not queued");
  pending[0].answer(); await tick(); await tick();
  check(!plus.disabled && !plus.held(), "the button is released once fewer than 32 wait");
  check(off.disabled, "the server's disabled button stays disabled");
  for (let n = 1; n < pending.length; n++) { pending[n].answer(); await tick(); await tick(); }
  check(pending.length === 33, "every accepted event was sent: " + pending.length);
  check(pending.every(p => p.url === "/?fc-event=Counter.h0"), "each request carries its event");
  console.log("ok");
})();
"#;

#[test]
fn a_full_queue_holds_event_buttons_instead_of_dropping_clicks() {
    if !Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: node is not installed");
        return;
    }
    let root = dir();
    std::fs::write(root.join("app.fc"), APP).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .args(["ui", "client", "app.fc", "-o", "enh.js"])
        .current_dir(&root)
        .env("FASTC_CACHE", root.join("cache"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::write(root.join("run.js"), HARNESS).unwrap();
    let run = Command::new("node").arg("run.js").current_dir(&root).output().unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && stdout == "ok\n", "{stdout}{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(root);
}
