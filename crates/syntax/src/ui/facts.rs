//! Deterministic, compiler-derived facts about views for agents and tools
//! (`fastc ui facts`). Every fact comes from the resolved UI IR; facts the
//! compiler does not establish are listed under `unknown`, never guessed.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::ast::Execution;
use super::client::{js_str, RUNTIME_VERSION};
use super::ir::*;
use super::schema::SCHEMA_VERSION;
use crate::ast::TypeExpr;
use crate::diag::Span;

pub const FACTS_VERSION: &str = "fastc-ui-facts-1";

/// The sections `--select` may name.
pub const SECTIONS: &[&str] = &["params", "state", "derived", "events", "targets", "dependencies", "styles", "effects", "boundary"];

fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Name(n, _) => n.clone(),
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

fn view_facts(v: &ViewIr, src: &Src, select: &BTreeSet<&str>) -> String {
    let all = select.is_empty();
    let want = |s: &str| all || select.contains(s);
    let mut f: Vec<String> = Vec::new();
    f.push(format!("\"view\":{}", js_str(&v.name)));
    f.push(format!("\"span\":{}", src.span(v.name_span)));
    f.push(format!("\"execution\":{}", js_str(v.execution.name())));
    f.push(format!("\"declared_execution\":{}", v.declared.map_or("null".to_string(), |e| js_str(e.name()))));
    if want("params") {
        let ps: Vec<String> = v.params.iter().map(|p| format!("{{\"name\":{},\"type\":{},\"default\":{}}}", js_str(&p.name), js_str(&type_text(&p.ty)), p.default.is_some())).collect();
        f.push(format!("\"params\":[{}]", ps.join(",")));
    }
    if want("state") {
        let ss: Vec<String> = v.states.iter().map(|s| {
            let writers: Vec<String> = v.handlers.iter().filter(|h| h.writes.contains(&s.name)).map(|h| h.id.to_string()).collect();
            format!("{{\"name\":{},\"type\":{},\"initial\":{},\"written_by_events\":[{}],\"span\":{}}}",
                js_str(&s.name), js_str(s.kind.name()), js_str(&src.snippet(s.init.span)), writers.join(","), src.span(s.span))
        }).collect();
        f.push(format!("\"state\":[{}]", ss.join(",")));
    }
    if want("derived") {
        let ds: Vec<String> = v.derives.iter().map(|d| format!("{{\"name\":{},\"reads\":{},\"reactive\":{},\"computed\":{},\"expression\":{}}}",
            js_str(&d.name), strings(&d.reads), d.reactive, js_str(if d.reactive { "server_then_browser" } else { "server" }), js_str(&src.snippet(d.value.span)))).collect();
        f.push(format!("\"derived\":[{}]", ds.join(",")));
    }
    if want("events") {
        let es: Vec<String> = v.handlers.iter().map(|h| {
            let (kind, code) = match &h.body {
                HandlerBody::Stmts(b) => ("handler", src.snippet(b.span)),
                HandlerBody::Bind { state, prop } => ("bind", format!("{prop} -> {state}")),
            };
            format!("{{\"id\":{},\"element\":{},\"event\":{},\"kind\":{},\"writes\":{},\"reads\":{},\"source\":{},\"span\":{}}}",
                h.id, js_str(&h.path), js_str(h.event), js_str(kind), strings(&h.writes), strings(&h.reads), js_str(&code), src.span(h.span))
        }).collect();
        f.push(format!("\"events\":[{}]", es.join(",")));
    }
    if want("targets") {
        let ts: Vec<String> = v.targets.iter().map(|t| {
            let kind = match &t.action {
                TargetAction::Text(_) => "text".to_string(),
                TargetAction::Attr { name, .. } => format!("attribute:{name}"),
                TargetAction::Bind { prop, .. } => format!("bind:{prop}"),
            };
            format!("{{\"id\":{},\"element\":{},\"kind\":{},\"reads\":{}}}", t.id, js_str(&t.path), js_str(&kind), strings(&t.reads))
        }).collect();
        f.push(format!("\"reactive_targets\":[{}]", ts.join(",")));
    }
    if want("dependencies") {
        f.push(format!("\"components\":{}", strings(&v.components)));
        f.push(format!("\"elements\":{}", strings(&v.elements)));
    }
    if want("styles") {
        f.push(format!("\"classes\":{}", strings(&v.classes)));
    }
    if want("effects") {
        // Browser handlers can only assign this view's state: anything else
        // is rejected when browser code is generated.
        let writes: BTreeSet<String> = v.handlers.iter().flat_map(|h| h.writes.iter().cloned()).collect();
        f.push(format!("\"effects\":{{\"browser_state_writes\":{},\"network\":[],\"storage\":[],\"dom\":{}}}",
            strings(&writes), js_str(if v.execution == Execution::Client { "compiler_generated_updates" } else { "none" })));
    }
    if want("boundary") {
        let mut items = Vec::new();
        for s in &v.states {
            items.push(format!("{{\"name\":{},\"type\":{},\"source\":\"state\"}}", js_str(&s.name), js_str(s.kind.name())));
        }
        for c in &v.consts {
            let source = if v.params.iter().any(|p| p.name == c.name) { "param" } else { "derived" };
            items.push(format!("{{\"name\":{},\"type\":{},\"source\":\"{source}\"}}", js_str(&c.name), js_str(c.kind.name())));
        }
        f.push(format!("\"boundary\":{{\"serialized_to_browser\":[{}]}}", items.join(",")));
    }
    let mut unknown = Vec::new();
    if v.derives.iter().any(|d| !d.reactive) {
        unknown.push("purity of server-side derived values is not verified".to_string());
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
    let _ = write!(out, "{{\"schema\":\"{FACTS_VERSION}\",\"web_schema\":\"{SCHEMA_VERSION}\",\"browser_runtime\":\"{RUNTIME_VERSION}\",\"views\":[");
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
