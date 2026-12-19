//! Synchronous lifecycle dispatcher with session-owned document storage.
use super::protocol_json::{Json, decode};
use super::protocol_rpc::{Request, RpcError, error_response};
use std::collections::BTreeMap;
use fastc_check::semantic_workspace::Documents;

#[derive(Default)]
pub enum State {
    #[default]
    New,
    Running(Documents, Option<fastc_check::semantic_workspace::SemanticWorkspace>, BTreeMap<std::path::PathBuf, String>, Box<super::lsp_diagnostics::CleanCache>),
    Shutdown,
}

pub enum Action {
    Continue(Option<Json>),
    Publish(Vec<Json>),
    Exit(i32),
}

fn workspace(params: Option<&Json>) -> Option<fastc_check::semantic_workspace::SemanticWorkspace> {
    use super::{lsp_documents::{object, string}, lsp_uri::file_path};
    use fastc_syntax::{module_graph::GraphLimits, module_loader::LoadLimits};
    let root = file_path(string(object(params?)?.get("rootUri")?)?)?;
    // Each document's project's packages, from the cache: the editor never fetches.
    let packages = |project: &std::path::Path| super::package_cli::project_packages(project).ok().flatten().unwrap_or_default();
    fastc_check::semantic_workspace::SemanticWorkspace::new(&root, LoadLimits {
        graph: GraphLimits { nodes: 256, edges: 4096, depth: 64 },
        source_bytes: 32 * 1024 * 1024,
    }, b"lsp-v1").ok().map(|w| w.with_packages(packages))
}

impl State {
    pub fn dispatch(&mut self, body: &str, max_bytes: usize, max_nodes: usize) -> Action {
        let value = match decode(body, max_bytes, max_nodes) {
            Ok(value) => value,
            Err(_) => return Action::Continue(Some(error_response(Json::Null, RpcError::ParseError))),
        };
        // Preserve the ID of malformed parameter requests and suppress notification replies.
        let id = match &value {
            Json::Object(fields) => fields.get("id").and_then(|id| match id {
                Json::String(s) => Some(Json::String(s.clone())),
                Json::Number(n) => Some(Json::Number(n.clone())),
                Json::Null => Some(Json::Null),
                _ => None,
            }),
            _ => None,
        };
        let request = match Request::parse(value) {
            Ok(request) => request,
            Err(RpcError::InvalidParams) => return Action::Continue(
                id.map(|id| error_response(id, RpcError::InvalidParams))),
            Err(error) => return Action::Continue(Some(error_response(Json::Null, error))),
        };
        if request.method == "exit" && request.id.is_none() {
            return Action::Exit(i32::from(!matches!(self, Self::Shutdown)));
        }
        let reply = match (&mut *self, request.method.as_str()) {
            (Self::New, "initialize") if request.id.is_some() => {
                let root = workspace(request.params.as_ref());
                let fields = request.params.as_ref().and_then(super::lsp_documents::object);
                let explicit_root = fields.and_then(|fields| fields.get("rootUri"))
                    .is_some_and(|root| !matches!(root, Json::Null));
                if fields.is_none() || (explicit_root && root.is_none()) {
                    request.failure(RpcError::InvalidParams)
                } else {
                    *self = Self::Running(Documents::new(256, 32 * 1024 * 1024), root, BTreeMap::new(), Default::default());
                    request.success(Json::Object(BTreeMap::from([
                        ("capabilities".into(), Json::Object(BTreeMap::from([
                            ("completionProvider".into(), Json::Object(BTreeMap::new())),
                            ("textDocumentSync".into(), Json::Object(BTreeMap::from([
                                ("openClose".into(), Json::Bool(true)),
                                ("change".into(), Json::Number("2".into())),
                            ]))),
                        ]))),
                    ])))
                }
            }
            (Self::New, _) => request.failure(RpcError::ServerNotInitialized),
            (Self::Shutdown, _) => request.failure(RpcError::InvalidRequest),
            (Self::Running(..), "initialize") => request.failure(RpcError::InvalidRequest),
            (Self::Running(..), "shutdown") if request.id.is_some() => {
                if request.params.is_some() {
                    request.failure(RpcError::InvalidParams)
                } else {
                    *self = Self::Shutdown;
                    request.success(Json::Null)
                }
            }
            (Self::Running(docs, workspace, uris, cache), method @ ("textDocument/didOpen" | "textDocument/didChange" | "textDocument/didClose")) if request.id.is_none() => {
                if let Some(params) = &request.params {
                    use super::{lsp_documents, lsp_diagnostics, lsp_uri};
                    let Some(uri) = lsp_documents::document_uri(params) else {
                        return Action::Continue(None);
                    };
                    let Some(path) = lsp_uri::file_path(uri) else {
                        return Action::Continue(None);
                    };
                    // Closing an admitted URI must work even after its file is removed
                    // or its parent directory is renamed.
                    let path = if method == "textDocument/didClose" {
                        uris.iter().find(|(_, original)| original.as_str() == uri)
                            .map(|(path, _)| path.clone()).unwrap_or(path)
                    } else {
                        match workspace.as_ref() {
                            Some(workspace) => match workspace.document_path(&path) {
                                Ok(path) => path,
                                Err(_) => return Action::Continue(None),
                            },
                            None => path,
                        }
                    };
                    let previous = docs.version(&path);
                    if (if method == "textDocument/didClose" { docs.close(&path).ok() } else { lsp_documents::apply(docs, method, params, workspace.as_ref()) }).is_none() {
                        eprintln!("fastc lsp: rejected document notification");
                    } else if let Some(workspace) = workspace {
                        let mut messages = Vec::new();
                        if method == "textDocument/didClose" {
                            let original = uris.remove(&path).unwrap_or_else(|| uri.into());
                            messages.push(lsp_diagnostics::notification(
                                &original, previous.unwrap_or_default(), Vec::new()));
                        } else {
                            uris.entry(path.clone()).or_insert_with(|| uri.into());
                        }
                        // Conservative invalidation: every open entry may depend on the edit.
                        for (entry, original) in uris.iter() {
                            let Some(version) = docs.version(entry) else { continue };
                            let diagnostics = match lsp_diagnostics::analyze_cached(cache, workspace, docs, entry) {
                                Ok(results) => results.into_iter().find(|(p, _)| p == entry)
                                    .map(|(_, diagnostics)| diagnostics),
                                Err(_) => None,
                            };
                            let diagnostics = diagnostics.unwrap_or_else(|| {
                                lsp_diagnostics::project("", &[fastc_syntax::Diagnostic::new(
                                    fastc_syntax::Span::default(),
                                    "Workspace analysis incomplete: check imports or resource limits")])
                                    .unwrap_or_default()
                            });
                            messages.push(lsp_diagnostics::notification(original, version, diagnostics));
                        }
                        return match messages.len() {
                            0 => Action::Continue(None),
                            1 => Action::Continue(messages.pop()),
                            _ => Action::Publish(messages),
                        };
                    }
                }
                None
            }
            (Self::Running(docs, workspace, ..), "textDocument/completion") if request.id.is_some() => {
                use super::{lsp_documents, lsp_uri, lsp_position::Lines};
                let items = (|| {
                    let params = request.params.as_ref()?;
                    let path = lsp_uri::file_path(lsp_documents::document_uri(params)?)?;
                    let path = match workspace.as_ref() {
                        Some(w) => w.document_path(&path).ok()?,
                        None => path,
                    };
                    let source = docs.sources().get(&path)?;
                    let pos = lsp_documents::position(lsp_documents::object(params)?.get("position")?)?;
                    let offset = Lines::new(source).offset(&pos)?;
                    let prefix = source[..offset].rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_').next()?;
                    Some(Json::Array(["fn", "type", "const", "interface", "import", "export", "mut",
                        "if", "else", "then", "do", "while", "for", "in", "match", "catch",
                        "fail", "fails", "assert", "return", "break", "continue", "none",
                        "true", "false", "and", "or", "not"]
                        .into_iter().filter(|word| word.starts_with(prefix)).map(|word|
                            Json::Object(BTreeMap::from([
                                ("label".into(), Json::String(word.into())),
                                ("kind".into(), Json::Number("14".into())),
                            ]))).collect()))
                })();
                match items {
                    Some(items) => request.success(items),
                    None => request.failure(RpcError::InvalidParams),
                }
            }
            (Self::Running(..), _) => request.failure(RpcError::MethodNotFound),
        };
        Action::Continue(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn send(state: &mut State, method: &str, id: bool, params: &str) -> Action {
        let id = if id { ",\"id\":7" } else { "" };
        state.dispatch(&format!(r#"{{"jsonrpc":"2.0","method":"{method}"{id}{params}}}"#), 4096, 128)
    }
    fn error(action: Action, code: &str) {
        let Action::Continue(Some(Json::Object(fields))) = action else { panic!("expected response") };
        let Some(Json::Object(error)) = fields.get("error") else { panic!("expected error") };
        assert_eq!(error.get("code"), Some(&Json::Number(code.into())));
    }
    #[test]
    fn lifecycle_and_notification_rules() {
        let mut state = State::default();
        error(send(&mut state, "shutdown", true, ""), "-32002");
        assert!(matches!(send(&mut state, "initialized", false, ""), Action::Continue(None)));
        error(send(&mut state, "initialize", true, ""), "-32602");
        error(send(&mut state, "initialize", true, ",\"params\":{\"rootUri\":\"https://invalid.example\"}"), "-32602");
        assert!(matches!(send(&mut state, "initialize", true, ",\"params\":{}"), Action::Continue(Some(_))));
        error(send(&mut state, "initialize", true, ",\"params\":{}"), "-32600");
        error(send(&mut state, "unknown", true, ""), "-32601");
        assert!(matches!(send(&mut state, "shutdown", false, ""), Action::Continue(None)));
        assert!(matches!(send(&mut state, "shutdown", true, ""), Action::Continue(Some(_))));
        error(send(&mut state, "unknown", true, ""), "-32600");
        assert!(matches!(send(&mut state, "exit", false, ""), Action::Exit(0)));
        assert!(matches!(send(&mut State::default(), "exit", false, ""), Action::Exit(1)));
    }
    #[test]
    fn document_notifications_reach_session_store() {
        let mut state = State::default();
        send(&mut state, "initialize", true, ",\"params\":{}");
        let uri = if cfg!(windows) { "file:///C:/a.fc" } else { "file:///a.fc" };
        let path = super::super::lsp_uri::file_path(uri).unwrap();
        let open = format!(r#","params":{{"textDocument":{{"uri":"{uri}","languageId":"fastc","version":1,"text":"abc"}}}}"#);
        assert!(matches!(send(&mut state, "textDocument/didOpen", false, &open), Action::Continue(None)));
        let State::Running(docs, ..) = &state else { panic!("not running") };
        assert_eq!(docs.sources()[&path], "abc");
        let change = format!(r#","params":{{"textDocument":{{"uri":"{uri}","version":2}},"contentChanges":[{{"text":"xyz"}}]}}"#);
        assert!(matches!(send(&mut state, "textDocument/didChange", false, &change), Action::Continue(None)));
        let State::Running(docs, ..) = &state else { panic!("not running") };
        assert_eq!(docs.sources()[&path], "xyz");
        assert_eq!(docs.version(&path), Some(2));
        let close = format!(r#","params":{{"textDocument":{{"uri":"{uri}"}}}}"#);
        assert!(matches!(send(&mut state, "textDocument/didClose", false, &close), Action::Continue(None)));
        let State::Running(docs, ..) = &state else { panic!("not running") };
        assert_eq!(docs.bytes(), 0);
        assert_eq!(docs.generation(), 3);
    }
    #[test]
    fn workspace_live_diagnostics_and_admission() {
        use super::super::lsp_documents::object;
        let root = std::env::temp_dir().join(format!("fastc-lsp-session-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let workspace = fastc_check::semantic_workspace::SemanticWorkspace::new(
            &root, fastc_syntax::module_loader::LoadLimits {
                graph: fastc_syntax::module_graph::GraphLimits { nodes: 8, edges: 8, depth: 8 },
                source_bytes: 4096,
            }, b"test").unwrap();
        let path = root.join("entry.fc");
        let raw = path.to_str().unwrap().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F");
        let uri = if cfg!(windows) { format!("file:///{raw}") } else { format!("file://{raw}") };
        let mut state = State::Running(Documents::new(8, 4096), Some(workspace), BTreeMap::new(), Default::default());
        let open = format!(r#","params":{{"textDocument":{{"uri":"{uri}","languageId":"fastc","version":1,"text":"export fn value() -> int = true"}}}}"#);
        let check = |action, version: &str, empty: bool| {
            let Action::Continue(Some(message)) = action else { panic!("missing publication") };
            let fields = object(&message).unwrap();
            assert_eq!(fields.get("method"), Some(&Json::String("textDocument/publishDiagnostics".into())));
            let params = object(&fields["params"]).unwrap();
            assert_eq!(params.get("version"), Some(&Json::Number(version.into())));
            let Json::Array(diagnostics) = &params["diagnostics"] else { panic!("missing diagnostics") };
            assert_eq!(diagnostics.is_empty(), empty);
        };
        check(send(&mut state, "textDocument/didOpen", false, &open), "1", false);
        let change = format!(r#","params":{{"textDocument":{{"uri":"{uri}","version":2}},"contentChanges":[{{"text":"export fn value() -> int = 1"}}]}}"#);
        check(send(&mut state, "textDocument/didChange", false, &change), "2", true);
        assert!(matches!(send(&mut state, "textDocument/didChange", false, &change), Action::Continue(None)));
        let outside = if cfg!(windows) { "file:///C:/outside.fc" } else { "file:///outside.fc" };
        let rejected = open.replace(&uri, outside);
        assert!(matches!(send(&mut state, "textDocument/didOpen", false, &rejected), Action::Continue(None)));
        let State::Running(docs, ..) = &state else { panic!("not running") };
        assert_eq!(docs.sources().len(), 1);
        let close = format!(r#","params":{{"textDocument":{{"uri":"{uri}"}}}}"#);
        check(send(&mut state, "textDocument/didClose", false, &close), "2", true);
        assert!(!path.exists());
        std::fs::remove_dir(&root).unwrap();
    }
    #[test]
    fn dependency_edits_refresh_other_open_documents() {
        use super::super::lsp_documents::object;
        let root = std::env::temp_dir().join(format!("fastc-lsp-dependency-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let workspace = fastc_check::semantic_workspace::SemanticWorkspace::new(
            &root, fastc_syntax::module_loader::LoadLimits {
                graph: fastc_syntax::module_graph::GraphLimits { nodes: 8, edges: 8, depth: 8 },
                source_bytes: 4096,
            }, b"test").unwrap();
        let raw = root.to_str().unwrap().replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F");
        let base = if cfg!(windows) { format!("file:///{raw}") } else { format!("file://{raw}") };
        let entry = format!("{base}/entry.fc");
        let helper = format!("{base}/helper.fc");
        let mut state = State::Running(Documents::new(8, 4096), Some(workspace), BTreeMap::new(), Default::default());
        let open = |uri: &str, source: &str| format!(r#","params":{{"textDocument":{{"uri":"{uri}","languageId":"fastc","version":1,"text":"{source}"}}}}"#);
        send(&mut state, "textDocument/didOpen", false, &open(&helper, "export fn value() -> int = 1"));
        let check = |action, helper_version: &str, empty: bool| {
            let Action::Publish(messages) = action else { panic!("expected two publications") };
            assert_eq!(messages.len(), 2);
            for message in messages {
                let fields = object(&message).unwrap();
                let params = object(&fields["params"]).unwrap();
                let is_entry = params["uri"] == Json::String(entry.clone());
                assert!(is_entry || params["uri"] == Json::String(helper.clone()));
                assert_eq!(params["version"], Json::Number(if is_entry { "1" } else { helper_version }.into()));
                let Json::Array(diagnostics) = &params["diagnostics"] else { panic!("missing diagnostics") };
                assert_eq!(diagnostics.is_empty(), empty);
            }
        };
        check(send(&mut state, "textDocument/didOpen", false, &open(&entry, "import helper")), "1", true);
        let change = |version: i32, source: &str| format!(r#","params":{{"textDocument":{{"uri":"{helper}","version":{version}}},"contentChanges":[{{"text":"{source}"}}]}}"#);
        // Syntax failure blocks the dependent graph; both documents must refresh.
        check(send(&mut state, "textDocument/didChange", false, &change(2, "fn (")), "2", false);
        check(send(&mut state, "textDocument/didChange", false, &change(3, "export fn value() -> int = 2")), "3", true);
        assert!(!root.join("entry.fc").exists());
        assert!(!root.join("helper.fc").exists());
        std::fs::remove_dir(&root).unwrap();
    }
    #[test]
    fn completion_uses_current_document_and_valid_position() {
        let mut state = State::default();
        send(&mut state, "initialize", true, ",\"params\":{}");
        let uri = if cfg!(windows) { "file:///C:/completion.fc" } else { "file:///completion.fc" };
        let open = format!(r#","params":{{"textDocument":{{"uri":"{uri}","languageId":"fastc","version":1,"text":"ret"}}}}"#);
        send(&mut state, "textDocument/didOpen", false, &open);
        let params = format!(r#","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":0,"character":3}}}}"#);
        let Action::Continue(Some(Json::Object(reply))) = send(&mut state, "textDocument/completion", true, &params) else { panic!("missing completion") };
        assert_eq!(reply["result"], Json::Array(vec![Json::Object(BTreeMap::from([
            ("label".into(), Json::String("return".into())),
            ("kind".into(), Json::Number("14".into())),
        ]))]));
        error(send(&mut state, "textDocument/completion", true, &params.replace("\"character\":3", "\"character\":4")), "-32602");
        error(send(&mut state, "textDocument/completion", true, &params.replace("completion.fc", "missing.fc")), "-32602");
    }
    #[test]
    fn malformed_messages_do_not_advance_state() {
        let mut state = State::default();
        error(state.dispatch("{", 4096, 128), "-32700");
        error(state.dispatch("[]", 4096, 128), "-32600");
        error(send(&mut state, "initialize", true, ",\"params\":1"), "-32602");
        assert!(matches!(state, State::New));
    }
}
