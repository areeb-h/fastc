//! Compiler diagnostic projection, independent of transport and scheduling.
use super::{lsp_position::{Lines, Position}, protocol_json::Json};
use fastc_syntax::Diagnostic;
use std::collections::BTreeMap;

fn object<const N: usize>(fields: [(&str, Json); N]) -> Json {
    Json::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect::<BTreeMap<_, _>>())
}

fn position(p: Position) -> Json {
    object([("line", Json::Number(p.line.to_string())),
        ("character", Json::Number(p.character.to_string()))])
}

pub fn project(source: &str, diagnostics: &[Diagnostic]) -> Option<Vec<Json>> {
    let lines = Lines::new(source);
    diagnostics.iter().map(|d| {
        if d.span.start > d.span.end { return None; }
        let start = lines.position(d.span.start as usize)?;
        let end = lines.position(d.span.end as usize)?;
        let mut message = d.message.clone();
        if let Some(help) = &d.help {
            message.push_str("\nHelp: ");
            message.push_str(help);
        }
        Some(object([
            ("range", object([("start", position(start)), ("end", position(end))])),
            ("severity", Json::Number("1".into())),
            ("source", Json::String("fastc".into())),
            ("message", Json::String(message)),
        ]))
    }).collect()
}

pub fn notification(uri: &str, version: i64, diagnostics: Vec<Json>) -> Json {
    object([
        ("jsonrpc", Json::String("2.0".into())),
        ("method", Json::String("textDocument/publishDiagnostics".into())),
        ("params", object([
            ("uri", Json::String(uri.into())),
            ("version", Json::Number(version.to_string())),
            ("diagnostics", Json::Array(diagnostics)),
        ])),
    ])
}

#[test]
fn exact_ranges_and_versioned_publication() {
    use fastc_syntax::Span;
    use super::protocol_json::decode;
    let source = "😀x\r\né";
    let diagnostics = [Diagnostic::new(Span::new(4, 5), "error").help("fix")];
    let projected = project(source, &diagnostics).unwrap();
    let expected = decode(r#"{"range":{"start":{"line":0,"character":2},"end":{"line":0,"character":3}},"severity":1,"source":"fastc","message":"error\nHelp: fix"}"#, 4096, 128).unwrap();
    assert_eq!(projected, vec![expected]);
    assert!(project(source, &[Diagnostic::new(Span::new(1, 5), "bad")]).is_none());
    assert!(project(source, &[Diagnostic::new(Span::new(5, 4), "bad")]).is_none());
    assert!(project(source, &[Diagnostic::new(Span::new(6, 7), "bad")]).is_none());
    let clear = notification("file:///a.fc", 7, Vec::new());
    assert_eq!(clear, decode(r#"{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":"file:///a.fc","version":7,"diagnostics":[]}}"#, 4096, 128).unwrap());
}
