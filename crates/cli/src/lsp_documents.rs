//! Translate LSP document notifications into the shared semantic store.
use super::{lsp_uri::file_path, protocol_json::Json};
use fastc_check::semantic_workspace::Documents;
use std::collections::BTreeMap;

pub(super) fn object(value: &Json) -> Option<&BTreeMap<String, Json>> {
    match value { Json::Object(fields) => Some(fields), _ => None }
}
pub(super) fn string(value: &Json) -> Option<&str> {
    match value { Json::String(s) => Some(s), _ => None }
}
fn version(value: &Json) -> Option<i64> {
    match value { Json::Number(n) => n.parse::<i32>().ok().map(i64::from), _ => None }
}

fn number(value: &Json) -> Option<usize> {
    match value { Json::Number(n) => n.parse::<u32>().ok().map(|n| n as usize), _ => None }
}
pub(super) fn position(value: &Json) -> Option<super::lsp_position::Position> {
    let fields = object(value)?;
    Some(super::lsp_position::Position {
        line: number(fields.get("line")?)?,
        character: number(fields.get("character")?)?,
    })
}

pub fn apply(docs: &mut Documents, method: &str, params: &Json, workspace: Option<&fastc_check::semantic_workspace::SemanticWorkspace>) -> Option<()> {
    let fields = object(params)?;
    let document = object(fields.get("textDocument")?)?;
    let path = file_path(string(document.get("uri")?)?)?;
    let path = match workspace {
        Some(workspace) => workspace.document_path(&path).ok()?,
        None => path,
    };
    match method {
        "textDocument/didOpen" => {
            if string(document.get("languageId")?)? != "fastc" { return None; }
            let text = string(document.get("text")?)?;
            docs.open(path, version(document.get("version")?)?, text.into()).ok()
        }
        "textDocument/didChange" => {
            let Json::Array(changes) = fields.get("contentChanges")? else { return None };
            let next = version(document.get("version")?)?;
            if next <= docs.version(&path)? || changes.is_empty() || changes.len() > 256 {
                return None;
            }
            let mut source = docs.sources().get(&path)?.clone();
            for change in changes {
                let change = object(change)?;
                let text = string(change.get("text")?)?;
                if let Some(range) = change.get("range") {
                    let range = object(range)?;
                    let lines = super::lsp_position::Lines::new(&source);
                    let start = lines.offset(&position(range.get("start")?)?)?;
                    let end = lines.offset(&position(range.get("end")?)?)?;
                    if start > end { return None; }
                    if let Some(length) = change.get("rangeLength") {
                        if number(length)? != source[start..end].encode_utf16().count() { return None; }
                    }
                    if source.len().checked_sub(end - start)?.checked_add(text.len())? > 32 * 1024 * 1024 {
                        return None;
                    }
                    source.replace_range(start..end, text);
                } else {
                    if change.contains_key("rangeLength") || text.len() > 32 * 1024 * 1024 { return None; }
                    source = text.into();
                }
            }
            docs.replace(&path, next, source).ok()
        }
        "textDocument/didClose" => docs.close(&path).ok(),
        _ => None,
    }
}

#[test]
fn full_text_sync_and_atomic_rejection() {
    use super::protocol_json::decode;
    let mut docs = Documents::new(1, 16);
    let uri = if cfg!(windows) { "file:///C:/a.fc" } else { "file:///a.fc" };
    let path = file_path(uri).unwrap();
    let open = format!(r#"{{"textDocument":{{"uri":"{uri}","languageId":"fastc","version":1,"text":"abc"}}}}"#);
    let parse = |s: &str| decode(s, 4096, 128).unwrap();
    assert_eq!(apply(&mut docs, "textDocument/didOpen", &parse(&open), None), Some(()));
    assert_eq!(apply(&mut docs, "textDocument/didOpen", &parse(&open), None), None);
    for (v, change) in [(1, r#"{"text":"x"}"#), (2, r#"{"text":"01234567890123456"}"#),
        (2, r#"{"range":{},"text":"x"}"#)] {
        let p = format!(r#"{{"textDocument":{{"uri":"{uri}","version":{v}}},"contentChanges":[{change}]}}"#);
        assert_eq!(apply(&mut docs, "textDocument/didChange", &parse(&p), None), None);
    }
    assert_eq!(docs.generation(), 1);
    assert_eq!(docs.sources()[&path], "abc");
    let change = format!(r#"{{"textDocument":{{"uri":"{uri}","version":2}},"contentChanges":[{{"text":"😀"}}]}}"#);
    assert_eq!(apply(&mut docs, "textDocument/didChange", &parse(&change), None), Some(()));
    assert_eq!(docs.sources()[&path], "😀");
    let close = format!(r#"{{"textDocument":{{"uri":"{uri}"}}}}"#);
    assert_eq!(apply(&mut docs, "textDocument/didClose", &parse(&close), None), Some(()));
    assert_eq!(docs.bytes(), 0);
    assert_eq!(docs.generation(), 3);
}

pub fn document_uri(params: &Json) -> Option<&str> {
    string(object(object(params)?.get("textDocument")?)?.get("uri")?)
}

#[test]
fn incremental_edits_are_sequential_and_atomic() {
    use super::protocol_json::decode;
    let mut docs = Documents::new(1, 128);
    let uri = if cfg!(windows) { "file:///C:/a.fc" } else { "file:///a.fc" };
    let path = file_path(uri).unwrap();
    docs.open(path.clone(), 1, "a😀b\r\nc".into()).unwrap();
    let edit = |changes: &str| decode(&format!(r#"{{"textDocument":{{"uri":"{uri}","version":2}},"contentChanges":{changes}}}"#), 4096, 256).unwrap();
    let bad = edit(r#"[{"range":{"start":{"line":0,"character":1},"end":{"line":0,"character":3}},"text":"x"},{"range":{"start":{"line":9,"character":0},"end":{"line":9,"character":0}},"text":"z"}]"#);
    assert_eq!(apply(&mut docs, "textDocument/didChange", &bad, None), None);
    assert_eq!(docs.sources()[&path], "a😀b\r\nc");
    assert_eq!(docs.version(&path), Some(1));
    let good = edit(r#"[{"range":{"start":{"line":0,"character":1},"end":{"line":0,"character":3}},"rangeLength":2,"text":"x"},{"range":{"start":{"line":0,"character":2},"end":{"line":1,"character":1}},"text":"z"}]"#);
    assert_eq!(apply(&mut docs, "textDocument/didChange", &good, None), Some(()));
    assert_eq!(docs.sources()[&path], "axz");
    assert_eq!(docs.generation(), 2);
}
