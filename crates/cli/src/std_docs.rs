//! `fastc docs std.name --json`: a std module's exports (ADR 0043,
//! section 8), read from the source the compiler ships.
use crate::symbols_cli::quote;
use fastc_syntax::ast::{FnBody, TypeBody};
use fastc_syntax::module_decl::DefinitionKind;
use fastc_syntax::std_library::{STD_SOURCES, std_shim_named};

/// The JSON listing of `module`'s exports, or None when it isn't a std
/// module this compiler ships.
pub fn module_docs(module: &str) -> Option<String> {
    let name = module.strip_prefix("std.")?;
    let (_, src) = STD_SOURCES.iter().find(|(n, _)| *n == name)?;
    let (prog, decls, _) = fastc_syntax::parser::parse_module(src);
    let text = |start: u32, end: u32| src[start as usize..end as usize].split_whitespace().collect::<Vec<_>>().join(" ");
    // An export's span runs from `export` to the end of its definition,
    // so overloads sharing a name each find their own.
    let within = |e: &fastc_syntax::module_decl::ExportDecl, s: fastc_syntax::diag::Span| s.start >= e.span.start && s.end <= e.span.end;
    let exports: Vec<String> = decls.exports.iter().filter_map(|e| {
        let (kind, signature) = match e.kind {
            DefinitionKind::Function => {
                let f = prog.fns.iter().find(|f| f.name == e.name && within(e, f.span))?;
                let body = match &f.body { FnBody::Block(b) => b.span.start, FnBody::Expr(x) => x.span.start, FnBody::Builtin(s) => s.start };
                ("fn", text(f.span.start, body).trim_end_matches(['{', '=', ' ']).to_string())
            }
            DefinitionKind::Type => {
                let t = prog.types.iter().find(|t| t.name == e.name && within(e, t.span))?;
                let kind = if matches!(t.body, TypeBody::Interface(_)) { "interface" } else { "type" };
                (kind, match opaque_head(src, t) {
                    // An opaque type's fields are hidden outside its module
                    // (ADR 0062 section 1), so its listing leaves them out.
                    Some((head, words)) => format!("{} {}", text(t.span.start, head), text(words, t.span.end)),
                    None => text(t.span.start, t.span.end),
                })
            }
            // A std constant (ADR 0116) is listed with its value.
            DefinitionKind::Constant => {
                let c = prog.consts.iter().find(|c| c.name == e.name && within(e, c.span))?;
                ("const", text(c.span.start, c.span.end))
            }
        };
        let start = match e.kind {
            DefinitionKind::Function => prog.fns.iter().find(|f| f.name == e.name && within(e, f.span))?.span.start,
            DefinitionKind::Type => prog.types.iter().find(|t| t.name == e.name && within(e, t.span))?.span.start,
            DefinitionKind::Constant => prog.consts.iter().find(|c| c.name == e.name && within(e, c.span))?.span.start,
        };
        let doc = match doc_comment(src, start as usize) {
            Some(d) => format!(",\"doc\":{}", quote(&d)),
            None => String::new(),
        };
        Some(format!("{{\"kind\":\"{kind}\",\"name\":{},\"signature\":{}{doc}}}", quote(&e.name), quote(&signature)))
    }).collect();
    Some(format!("{{\"schema\":\"fastc.docs.module.v1\",\"status\":\"ok\",\"module\":{},\"stability\":{},\"exports\":[{}]}}",
        quote(module), quote(&level(name)), exports.join(",")))
}

/// The module's level as `docs/capabilities-v1.json` gives it
/// (`"experimental"`, `"supported"` for Preview, …), the one authority
/// for levels (ADR 0065 section 3).
fn level(name: &str) -> String {
    use crate::protocol_json::{Json, decode};
    let Ok(Json::Object(registry)) = decode(crate::info_cli::CAPABILITIES, 262144, 16384) else { return "experimental".into() };
    match registry.get("std_modules") {
        Some(Json::Object(modules)) => match modules.get(name) {
            Some(Json::String(level)) => level.clone(),
            _ => "experimental".into(),
        },
        _ => "experimental".into(),
    }
}

/// For an opaque type, where its name (with any type parameters) ends
/// and where the words after its fields (`sealed opaque …`) start.
fn opaque_head(src: &str, t: &fastc_syntax::ast::TypeDecl) -> Option<(u32, u32)> {
    t.access.opaque?;
    let a = &t.access;
    let words = [a.sealed, a.opaque, a.literal].into_iter().flatten().map(|s| s.start).min()?;
    let mut head = t.name_span.end;
    if src[head as usize..].starts_with('[') {
        head += src[head as usize..].find(']')? as u32 + 1;
    }
    Some((head, words))
}

/// The source of std module `module` as this compiler ships it: the
/// Fastc file, then its C shim when it has one, each under a
/// `==> std/NAME.EXT <==` line. None when it isn't a std module.
pub fn module_source(module: &str) -> Option<String> {
    let name = module.strip_prefix("std.")?;
    let (_, src) = STD_SOURCES.iter().find(|(n, _)| *n == name)?;
    let mut out = format!("==> std/{name}.fc <==\n{src}");
    if let Some(shim) = std_shim_named(name) {
        if !out.ends_with('\n') { out.push('\n'); }
        out.push_str(&format!("\n==> std/{name}.c <==\n{shim}"));
    }
    Some(out)
}

/// The `#` comment lines directly above the declaration starting at
/// `start`, joined into one paragraph; None when there are none.
fn doc_comment(src: &str, start: usize) -> Option<String> {
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let mut lines: Vec<&str> = Vec::new();
    for line in src[..line_start].lines().rev() {
        match line.trim().strip_prefix('#') {
            Some(text) => lines.push(text.trim()),
            None => break,
        }
    }
    lines.reverse();
    let doc = lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    (!doc.is_empty()).then_some(doc)
}

/// The std modules `fastc docs` can describe.
pub fn module_names() -> Vec<String> {
    STD_SOURCES.iter().map(|(n, _)| format!("std.{n}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_exports_are_listed_with_their_signatures() {
        let docs = module_docs("std.sqlite").unwrap();
        assert!(docs.contains(r#""name":"open","signature":"fn open(path: str, database: str = \"\") -> Db fails SqlError""#), "{docs}");
        assert!(docs.contains(r#""name":"require_schema","signature":"fn require_schema(db: Db) fails SqlError""#), "{docs}");
        assert!(docs.contains(r#""signature":"fn last_id(db: Db) -> int""#), "{docs}");
        assert!(!docs.contains(r#""name":"Value""#), "std.sql holds Value: {docs}");
        assert!(!docs.contains("prepare") && !docs.contains("Stmt"), "private names leak: {docs}");
        let shared = module_docs("std.sql").unwrap();
        assert!(shared.contains(r#""kind":"type","name":"Value""#), "{shared}");
        assert!(shared.contains(r#""kind":"type","name":"SqlError""#), "{shared}");
        assert!(shared.contains(r#""signature":"fn trusted(text: str, reason: str) -> Sql""#), "{shared}");
        assert!(!shared.contains("param_int"), "builtins the compiler calls leak: {shared}");
        assert_eq!(module_docs("std.nope"), None);
        assert_eq!(module_docs("sqlite"), None);
    }

    #[test]
    fn stability_is_the_capabilities_level() {
        for (module, level) in [("std.fs", "supported"), ("std.net", "supported"), ("std.json", "experimental")] {
            let docs = module_docs(module).unwrap();
            assert!(docs.contains(&format!(r#""stability":"{level}""#)), "{module}: {docs}");
        }
    }

    #[test]
    fn overloads_are_each_listed_once() {
        let docs = module_docs("std.http").unwrap();
        // The route-table `serve` and the listener `serve` share a name.
        assert!(docs.contains(r#"workers: int = 0, address: str = \"0.0.0.0\", listener: WorkerListener? = none, max_in_flight: int = 1024, handler_timeout_ms: int = 30000, max_frame_bytes_per_request: int = 1048576, max_worker_frame_bytes: int = 67108864) fails NetError"#), "{docs}");
        assert!(docs.contains(r#""signature":"fn serve(l: Listener, handler: fn(Request) -> Response, max_in_flight: int = 1024, handler_timeout_ms: int = 30000, max_frame_bytes_per_request: int = 1048576, max_worker_frame_bytes: int = 67108864) fails NetError""#), "{docs}");
        assert!(docs.contains(r#""signature":"fn json[T: Decode](r: Request) -> T fails JsonError""#), "{docs}");
        let signatures: Vec<&str> = docs.split(r#""signature":"#).skip(1).map(|s| s.split(r#"","#).next().unwrap()).collect();
        let mut unique = signatures.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(signatures.len(), unique.len(), "a signature is listed twice: {docs}");
    }

    #[test]
    fn module_source_gives_the_fastc_file_and_its_c_shim() {
        let http = module_source("std.http").unwrap();
        assert!(http.starts_with("==> std/http.fc <==\n"));
        assert!(http.contains("\n==> std/http.c <==\n") && http.contains("fastc_http_head_end"), "the C shim follows");
        let secret = module_source("std.secret").unwrap();
        assert!(secret.starts_with("==> std/secret.fc <==\n") && !secret.contains(".c <=="), "std.secret has no C shim");
        assert_eq!(module_source("std.nope"), None);
        assert_eq!(module_source("http"), None);
    }

    #[test]
    fn every_export_has_a_doc_comment() {
        for module in module_names() {
            let docs = module_docs(&module).unwrap();
            let missing: Vec<&str> = docs.split(r#"{"kind":""#).skip(1).filter(|e| !e.contains(r#"","doc":""#)).collect();
            assert!(missing.is_empty(), "{module} exports without a comment above them: {missing:?}");
        }
    }

    #[test]
    fn exports_carry_the_comment_written_above_them() {
        let docs = module_docs("std.json").unwrap();
        assert!(docs.contains("for a type without a float it needs no `?`"), "{docs}");
        // The module's header comment, separated by a blank line, is not an export's doc.
        assert!(!docs.contains("ADR 0056"), "{docs}");
    }
}
