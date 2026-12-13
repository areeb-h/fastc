//! `fastc docs --logs app.fc` (ADR 0063 section 4): every log event the
//! program writes, std's included, from checking it. Nothing is built or
//! run. `--check-index` lists each field key written as two JSON kinds,
//! which a collector mapping a key to one type across events refuses,
//! and fails when there is one.
use fastc_check::hir::LogEvent;
use std::collections::BTreeMap;

/// The catalogue's format, listed in `capabilities-v1.json`.
pub(super) const FORMAT: &str = "fastc.log-catalog/1";

const LEVELS: [&str; 4] = ["debug", "info", "warn", "error"];

pub(super) fn run(file: &str, check_index: bool) -> i32 {
    let (path, src) = match crate::read_source(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let parsed = fastc_syntax::parser::parse_module(&src);
    let mut events = match crate::module_cli::logged(&path, &src, parsed) {
        None => {
            eprintln!("error: `{file}` imports nothing, so it writes no logs\nhelp: log with `import std.log`, then `log.info(\"…\")`");
            return 1;
        }
        Some(Err(code)) => return code,
        Some(Ok(events)) => events,
    };
    events.sort_by(|a, b| (&a.module, &a.event, &a.at).cmp(&(&b.module, &b.event, &b.at)));
    if check_index {
        return index_check(&events);
    }
    println!("{}", catalogue(&events));
    0
}

/// The events std/log.c writes itself, with no call to list.
const RUNTIME: [(&str, &str, &str); 2] = [
    ("panic", "error", "a panic while `serve(routes, …)` answers a request: the panic's module, site and message, with the request's context"),
    ("log.dropped", "warn", "at exit, when lines were dropped after the last one written: the count, as `dropped`"),
];

/// `{"format":"fastc.log-catalog/1","events":[…],"runtime_events":[…]}`,
/// an event per call.
fn catalogue(events: &[LogEvent]) -> String {
    let entries: Vec<String> = events.iter().map(|e| {
        let fields: Vec<String> = e.fields.iter()
            .map(|f| format!(r#"{{"key":{},"type":{},"json":"{}"}}"#, quote(&f.key), quote(&f.ty), f.json)).collect();
        format!(r#"{{"event":{},"module":{},"level":"{}","at":{},"template":{},"fields":[{}]}}"#,
            quote(&e.event), quote(&e.module), LEVELS[e.level as usize], quote(&e.at), quote(&e.template), fields.join(","))
    }).collect();
    let runtime: Vec<String> = RUNTIME.iter()
        .map(|(event, level, when)| format!(r#"{{"event":"{event}","module":"std.log","level":"{level}","when":{}}}"#, quote(when))).collect();
    format!(r#"{{"format":"{FORMAT}","events":[{}],"runtime_events":[{}]}}"#, entries.join(","), runtime.join(","))
}

/// One line per key written as more than one JSON kind, naming where
/// each kind is written; exit 1 when there is one.
fn index_check(events: &[LogEvent]) -> i32 {
    let mut kinds: BTreeMap<&str, BTreeMap<&str, Vec<String>>> = BTreeMap::new();
    for e in events {
        for f in &e.fields {
            kinds.entry(&f.key).or_default().entry(f.json).or_default().push(format!("`{}` at {} ({})", e.event, e.at, f.ty));
        }
    }
    let clashes: Vec<String> = kinds.iter().filter(|(_, by)| by.len() > 1).map(|(key, by)| {
        let each: Vec<String> = by.iter().map(|(json, at)| format!("{json} in {}", at.join(", "))).collect();
        format!("`{key}` is written as {}", each.join("; and as "))
    }).collect();
    if clashes.is_empty() {
        println!("each of the {} field keys in {} events is written as one JSON kind", kinds.len(), events.len());
        return 0;
    }
    for c in &clashes {
        println!("{c}");
    }
    eprintln!("error: {} field key(s) written as more than one JSON kind\nhelp: rename one, like `{{account_id}}` and `{{account_name}}`, or convert it where it's logged", clashes.len());
    1
}

/// `s` as a JSON string.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
