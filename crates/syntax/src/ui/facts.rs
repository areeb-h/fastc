//! Deterministic, compiler-derived facts about views for agents and tools
//! (`fastc ui facts`). Every fact comes from the resolved UI IR; facts the
//! compiler does not establish are listed under `unknown`, never guessed.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::client::{js_str, RUNTIME_VERSION};
use super::ir::*;
use super::schema::SCHEMA_VERSION;
use crate::ast::TypeExpr;
use crate::diag::Span;

pub const FACTS_VERSION: &str = "fastc-ui-facts-3";

/// The sections `--select` may name.
pub const SECTIONS: &[&str] = &["params", "state", "derived", "events", "fields", "dependencies", "styles", "effects", "boundary"];

fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Name(n, _) => n.clone(),
        TypeExpr::Size(n, _) => n.to_string(),
        TypeExpr::Applied(n, args, _) => format!("{n}[{}]", args.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExpr::Array(t, _) => format!("[{}]", type_text(t)),
        TypeExpr::Opt(t, _) => format!("{}?", type_text(t)),
        TypeExpr::Tuple(ts, _) => format!("({})", ts.iter().map(type_text).collect::<Vec<_>>().join(", ")),
        TypeExpr::Map(k, v, _) => format!("{{{}: {}}}", type_text(k), type_text(v)),
        TypeExpr::Fn(..) => "fn".into(),
        TypeExpr::Union(ts, _) => ts.iter().map(type_text).collect::<Vec<_>>().join(" | "),
    }
}

struct Src<'a> {
    text: &'a str,
}

impl Src<'_> {
    fn snippet(&self, s: Span) -> String {
        self.text.get(s.start as usize..s.end as usize).unwrap_or("").to_owned()
    }
    fn line(&self, s: Span) -> usize {
        let end = (s.start as usize).min(self.text.len());
        self.text.as_bytes()[..end].iter().filter(|b| **b == b'\n').count() + 1
    }
    fn span(&self, s: Span) -> String {
        format!("{{\"line\":{},\"start\":{},\"end\":{}}}", self.line(s), s.start, s.end)
    }
}

fn strings<'a>(xs: impl IntoIterator<Item = &'a String>) -> String {
    format!("[{}]", xs.into_iter().map(|x| js_str(x)).collect::<Vec<_>>().join(","))
}

/// A guard as source text; negations the compiler added are spelled out.
fn guard_text(g: &crate::ast::Expr, src: &Src) -> String {
    match &g.kind {
        crate::ast::ExprKind::Unary(crate::ast::UnOp::Not, inner) if inner.span == g.span => format!("not ({})", src.snippet(inner.span)),
        _ => src.snippet(g.span),
    }
}

fn view_facts(v: &ViewIr, src: &Src, select: &BTreeSet<&str>) -> String {
    let all = select.is_empty();
    let want = |s: &str| all || select.contains(s);
    let mut f: Vec<String> = Vec::new();
    f.push(format!("\"view\":{}", js_str(&v.name)));
    f.push(format!("\"span\":{}", src.span(v.name_span)));
    f.push(format!("\"execution\":{}", js_str(v.execution.name())));
    f.push(format!("\"interactive\":{}", v.interactive()));
    f.push(format!("\"declared_execution\":{}", v.declared.map_or("null".to_string(), |e| js_str(e.name()))));
    f.push(format!("\"takes_request\":{}", v.request));
    if want("params") {
        let ps: Vec<String> = v.params.iter().map(|p| format!("{{\"name\":{},\"type\":{},\"default\":{}}}", js_str(&p.name), js_str(&type_text(&p.ty)), p.default.is_some())).collect();
        f.push(format!("\"params\":[{}]", ps.join(",")));
    }
    if want("state") {
        let ss: Vec<String> = v.states.iter().map(|s| {
            let writers: Vec<String> = v.handlers.iter().filter(|h| h.writes.contains(&s.name)).map(|h| h.id.to_string()).collect();
            // A client view's state never enters the URL: it lives in
            // fields of the view's root.
            let (query, local) = if v.client() { ("null".to_string(), js_str(&v.field(&s.name))) } else { (js_str(&v.field(&s.name)), "null".to_string()) };
            format!("{{\"name\":{},\"type\":{},\"initial\":{},\"query_field\":{query},\"local_field\":{local},\"bound\":{},\"written_by_events\":[{}],\"span\":{}}}",
                js_str(&s.name), js_str(s.kind.name()), js_str(&src.snippet(s.init.span)), s.bound, writers.join(","), src.span(s.span))
        }).collect();
        f.push(format!("\"state\":[{}]", ss.join(",")));
    }
    let where_ = if v.client() { "server_then_browser" } else { "server" };
    if want("derived") {
        let ds: Vec<String> = v.derives.iter().map(|d| format!("{{\"name\":{},\"reads\":{},\"reactive\":{},\"computed\":{},\"expression\":{}}}",
            js_str(&d.name), strings(&d.reads), d.reactive, js_str(where_), js_str(&src.snippet(d.value.span)))).collect();
        f.push(format!("\"derived\":[{}]", ds.join(",")));
    }
    if want("events") {
        let es: Vec<String> = v.handlers.iter().map(|h| {
            format!("{{\"id\":{},\"element\":{},\"event\":{},\"submits\":{},\"writes\":{},\"reads\":{},\"runs\":{},\"function\":{},\"allowed_effects\":\"view_state_only\",\"runs_only_if\":{},\"source\":{},\"span\":{}}}",
                h.id, js_str(&h.path), js_str(h.event), js_str(&format!("fc-event={}", v.event_value(h.id))), strings(&h.writes), strings(&h.reads),
                js_str(if v.client() { "browser" } else { "server" }), js_str(&v.handler_function(h.id)),
                strings(&h.guards.iter().map(|g| guard_text(g, src)).collect::<Vec<_>>()), js_str(&src.snippet(h.body.span)), src.span(h.span))
        }).collect();
        f.push(format!("\"events\":[{}]", es.join(",")));
    }
    if want("fields") {
        let key = if v.client() { "local_field" } else { "query_field" };
        let bs: Vec<String> = v.binds.iter().map(|b| format!("{{\"state\":{},\"element\":{},\"property\":{},\"{key}\":{}}}",
            js_str(&b.state), js_str(&b.path), js_str(b.prop), js_str(&v.field(&b.state)))).collect();
        f.push(format!("\"bound_fields\":[{}]", bs.join(",")));
    }
    if want("dependencies") {
        f.push(format!("\"components\":{}", strings(&v.components)));
        f.push(format!("\"elements\":{}", strings(&v.elements)));
    }
    if want("styles") {
        f.push(format!("\"classes\":{}", strings(&v.classes)));
    }
    if want("effects") {
        // Handlers compile to functions the checker restricts to computing
        // view state: no output, C calls or calls it can't follow.
        let writes: BTreeSet<String> = v.handlers.iter().flat_map(|h| h.writes.iter().cloned()).collect();
        // A client view's whole body also runs in the browser, so the
        // checker refuses output and calls it can't follow in all of it.
        let (code, interaction) = match (v.client(), v.interactive()) {
            (true, _) => ("compiled_view_wasm", "local"),
            (false, true) => ("none", "same_origin_get"),
            (false, false) => ("none", "none"),
        };
        f.push(format!("\"effects\":{{\"state_writes\":{},\"handler_effects\":\"checked_view_state_only\",\"view_effects\":{},\"browser_code\":{},\"interaction\":{}}}",
            strings(&writes), js_str(if v.client() { "checked_browser_safe" } else { "unchecked" }), js_str(code), js_str(interaction)));
    }
    if want("boundary") {
        let in_url: Vec<String> = if v.client() { Vec::new() } else {
            v.states.iter().map(|s| format!("{{\"name\":{},\"type\":{},\"query_field\":{}}}", js_str(&s.name), js_str(s.kind.name()), js_str(&v.field(&s.name)))).collect()
        };
        // A client view's parameters are written into its root for the
        // browser: they cross the boundary in the open.
        let in_page: Vec<String> = if v.client() {
            v.params.iter().map(|p| p.name.clone()).chain(v.states.iter().map(|s| v.field(&s.name))).collect()
        } else { Vec::new() };
        let transport = if v.client() { "\"local_wasm\"" } else if v.interactive() { "\"form_get\"" } else if v.request { "\"passes_request\"" } else { "null" };
        f.push(format!("\"boundary\":{{\"transport\":{transport},\"state_in_url\":[{}],\"public_in_page\":{},\"untrusted_input\":{}}}", in_url.join(","), strings(&in_page), v.interactive()));
    }
    let mut unknown = Vec::new();
    if !v.derives.is_empty() {
        unknown.push("purity of derived values is not verified".to_string());
    }

    if !v.components.is_empty() {
        unknown.push("facts of used views are reported under their own entries".to_string());
    }
    f.push(format!("\"unknown\":{}", strings(&unknown)));
    format!("{{{}}}", f.join(","))
}

/// Facts for the views of one checked file, optionally only `view` and
/// only the `select`ed sections.
pub fn facts(m: &Module, src: &str, view: Option<&str>, select: &BTreeSet<&str>) -> Result<String, String> {
    let src = Src { text: src };
    let views: Vec<&ViewIr> = m.views.iter().filter(|v| view.is_none_or(|n| v.name == n)).collect();
    if let (Some(n), true) = (view, views.is_empty()) {
        let names: Vec<&str> = m.views.iter().map(|v| v.name.as_str()).collect();
        return Err(format!("no view named `{n}`; views: {}", if names.is_empty() { "none".into() } else { names.join(", ") }));
    }
    let mut out = String::new();
    let _ = write!(out, "{{\"schema\":\"{FACTS_VERSION}\",\"web_schema\":\"{SCHEMA_VERSION}\",\"enhancement\":\"{RUNTIME_VERSION}\",\"views\":[");
    out.push_str(&views.iter().map(|v| view_facts(v, &src, select)).collect::<Vec<_>>().join(","));
    out.push_str("]}");
    Ok(out)
}

/// Every class a file's views can render, one per line, sorted: the
/// complete inventory for CSS tooling such as Tailwind.
pub fn class_inventory(m: &Module) -> String {
    let all: BTreeSet<&String> = m.views.iter().flat_map(|v| v.classes.iter()).collect();
    let mut out = String::new();
    for c in all {
        out.push_str(c);
        out.push('\n');
    }
    out
}
