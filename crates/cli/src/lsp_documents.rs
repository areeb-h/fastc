//! Translate full-text LSP notifications into the shared semantic store.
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
            let [change] = changes.as_slice() else { return None };
            let change = object(change)?;
            if change.contains_key("range") || change.contains_key("rangeLength") { return None; }
            docs.replace(&path, version(document.get("version")?)?,
                string(change.get("text")?)?.into()).ok()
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
