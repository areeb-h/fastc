//! `fastc docs std.name --json`: a std module's exports (ADR 0043,
//! section 8), read from the source the compiler ships.
use crate::symbols_cli::quote;
use fastc_syntax::ast::{FnBody, TypeBody};
use fastc_syntax::module_decl::DefinitionKind;
use fastc_syntax::std_library::STD_SOURCES;

/// The JSON listing of `module`'s exports, or None when it isn't a std
/// module this compiler ships.
pub fn module_docs(module: &str) -> Option<String> {
    let name = module.strip_prefix("std.")?;
    let (_, src) = STD_SOURCES.iter().find(|(n, _)| *n == name)?;
    let (prog, decls, _) = fastc_syntax::parser::parse_module(src);
    let text = |start: u32, end: u32| src[start as usize..end as usize].split_whitespace().collect::<Vec<_>>().join(" ");
    let exports: Vec<String> = decls.exports.iter().filter_map(|e| {
        let (kind, signature) = match e.kind {
            DefinitionKind::Function => {
                let f = prog.fns.iter().find(|f| f.name == e.name)?;
                let body = match &f.body { FnBody::Block(b) => b.span.start, FnBody::Expr(x) => x.span.start, FnBody::Builtin(s) => s.start };
                ("fn", text(f.span.start, body).trim_end_matches(['{', '=', ' ']).to_string())
            }
            DefinitionKind::Type => {
                let t = prog.types.iter().find(|t| t.name == e.name)?;
                let kind = if matches!(t.body, TypeBody::Interface(_)) { "interface" } else { "type" };
                (kind, text(t.span.start, t.span.end))
            }
        };
        Some(format!("{{\"kind\":\"{kind}\",\"name\":{},\"signature\":{}}}", quote(&e.name), quote(&signature)))
    }).collect();
    Some(format!("{{\"schema\":\"fastc.docs.module.v1\",\"status\":\"ok\",\"module\":{},\"stability\":\"experimental\",\"exports\":[{}]}}",
        quote(module), exports.join(",")))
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
        assert!(docs.contains(r#""name":"open","signature":"fn open(path: str) -> Db fails SqlError""#), "{docs}");
        assert!(docs.contains(r#""signature":"fn last_id(db: Db) -> int""#), "{docs}");
        assert!(docs.contains(r#""kind":"type","name":"Value""#), "{docs}");
        assert!(!docs.contains("prepare") && !docs.contains("Stmt"), "private names leak: {docs}");
        assert_eq!(module_docs("std.nope"), None);
        assert_eq!(module_docs("sqlite"), None);
    }
}
