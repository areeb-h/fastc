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
    if diagnostics.is_empty() { return Some(Vec::new()); }
    let lines = Lines::new(source);
    diagnostics.iter().take(256).map(|d| {
        if d.span.start > d.span.end { return None; }
        let start = lines.position(d.span.start as usize)?;
        let end = lines.position(d.span.end as usize)?;
        let mut message = d.message.clone();
        if let Some(help) = &d.help {
            message.push_str("\nHelp: ");
            message.push_str(help);
        }
        if message.len() > 2048 {
            let mut end = 2048;
            while !message.is_char_boundary(end) { end -= 1; }
            message.truncate(end);
            message.push('…');
        }
        Some(object([
            ("range", object([("start", position(start)), ("end", position(end))])),
            ("severity", Json::Number("1".into())),
            ("source", Json::String("fastc".into())),
            ("message", Json::String(message)),
        ]))
    }).collect::<Option<Vec<_>>>().map(|mut result| {
        if diagnostics.len() > 256 {
            result.push(object([
                ("range", object([("start", position(Position { line: 0, character: 0 })), ("end", position(Position { line: 0, character: 0 }))])),
                ("severity", Json::Number("2".into())),
                ("source", Json::String("fastc".into())),
                ("message", Json::String("Additional diagnostics omitted (publication limit)".into())),
            ]));
        }
        result
    })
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

// Cache only clean validation results. Exact captured identities include dependency
// bytes and configuration; failed captures and erroneous revisions are never reused.
#[derive(Default)]
pub struct CleanCache {
    entries: std::collections::VecDeque<Vec<u8>>,
    bytes: usize,
}

impl CleanCache {
    fn contains(&self, identity: &[u8]) -> bool {
        self.entries.iter().any(|entry| entry == identity)
    }

    fn insert(&mut self, identity: &[u8]) {
        const LIMIT: usize = 8 * 1024 * 1024;
        if identity.len() > LIMIT || self.contains(identity) { return; }
        while self.entries.len() >= 64 || self.bytes + identity.len() > LIMIT {
            if let Some(old) = self.entries.pop_front() { self.bytes -= old.len(); }
        }
        self.bytes += identity.len();
        self.entries.push_back(identity.to_vec());
    }
}

 /// Analyze a captured workspace revision, preserving diagnostic provenance.
 /// Load failures remain explicit rather than being reported as a clean file.
pub fn analyze_cached(cache: &mut CleanCache, workspace: &fastc_check::semantic_workspace::SemanticWorkspace,
    documents: &fastc_check::semantic_workspace::Documents, entry: &std::path::Path)
    -> Result<Vec<(std::path::PathBuf, Vec<Json>)>, fastc_check::semantic_workspace::CaptureError>
{
    use fastc_check::semantic_workspace::CaptureError;
    let revision = match workspace.capture_documents(entry, documents) {
        Ok(revision) => revision,
        Err(CaptureError::Load(error)) => {
            if let Some((path, source, diagnostics)) = error.located() {
                let projected = project(&source, &diagnostics).ok_or(CaptureError::Identity)?;
                return Ok(vec![(path, projected)]);
            }
            return Err(CaptureError::Load(error));
        }
        Err(error) => return Err(error),
    };
    let graph = revision.revision().graph();
    let identity = revision.revision().identity();
    if cache.contains(identity) {
        return Ok(project_files(graph).map(|module| (module.path.clone(), Vec::new())).collect());
    }
    let errors = match revision.revision().validate() {
        Ok(()) => {
            cache.insert(identity);
            return Ok(project_files(graph).map(|module| (module.path.clone(), Vec::new())).collect());
        }
        Err(errors) => errors,
    };
    let mut grouped = BTreeMap::<usize, Vec<Diagnostic>>::new();
    for error in errors {
        grouped.entry(error.module).or_default().push(error.diagnostic);
    }
    if grouped.keys().any(|&index| index >= graph.modules.len()) {
        return Err(CaptureError::Identity);
    }
    graph.modules.iter().enumerate().filter(|(_, m)| !fastc_syntax::std_library::is_std(&m.path)).map(|(index, module)| {
        let diagnostics = grouped.remove(&index).unwrap_or_default();
        let projected = project(&module.source, &diagnostics).ok_or(CaptureError::Identity)?;
        Ok((module.path.clone(), projected))
    }).collect()
}

/// The modules that are files in the project. std modules ship inside the
/// compiler, so an editor has no file to show their diagnostics in.
fn project_files(graph: &fastc_syntax::module_loader::LoadedGraph) -> impl Iterator<Item = &fastc_syntax::module_loader::LoadedModule> {
    graph.modules.iter().filter(|m| !fastc_syntax::std_library::is_std(&m.path))
}

#[test]
fn workspace_analysis_uses_unsaved_source() {
    use fastc_check::semantic_workspace::{Documents, SemanticWorkspace};
    use fastc_syntax::{module_graph::GraphLimits, module_loader::LoadLimits};
    let root = std::env::temp_dir();
    let entry = root.join(format!("fastc-lsp-analysis-{}.fc", std::process::id()));
    let workspace = SemanticWorkspace::new(&root, LoadLimits {
        graph: GraphLimits { nodes: 8, edges: 8, depth: 8 },
        source_bytes: 4096,
    }, b"lsp-v1").unwrap();
    let mut docs = Documents::new(8, 4096);
    docs.open(entry.clone(), 1, "export fn value() -> int = true\n".into()).unwrap();
    let mut cache = CleanCache::default();
    let errors = analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap();
    assert_eq!(errors.len(), 1);
    assert!(!errors[0].1.is_empty());
    docs.replace(&entry, 2, "export fn value() -> int = 1\n".into()).unwrap();
    let clean = analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap();
    assert_eq!(clean.len(), 1);
    assert!(clean[0].1.is_empty());
    assert_eq!(cache.entries.len(), 1);
    assert_eq!(analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap(), clean);
    assert_eq!(cache.entries.len(), 1);
    docs.replace(&entry, 3, "fn (\n".into()).unwrap();
    let syntax = analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap();
    assert_eq!(syntax.len(), 1);
    assert!(!syntax[0].1.is_empty());
}

#[test]
fn publication_limits_preserve_unicode_and_report_omissions() {
    use fastc_syntax::Span;
    let message = format!("a{}", "😀".repeat(1024));
    let diagnostics: Vec<_> = (0..300).map(|_| Diagnostic::new(Span::new(0, 0), message.clone())).collect();
    let result = project("", &diagnostics).unwrap();
    assert_eq!(result.len(), 257);
    let Json::Object(first) = &result[0] else { panic!("expected diagnostic") };
    let Json::String(message) = &first["message"] else { panic!("expected message") };
    assert!(message.ends_with('…'));
    assert!(message.len() <= 2051);
    let Json::Object(last) = &result[256] else { panic!("expected omission warning") };
    assert_eq!(last["severity"], Json::Number("2".into()));
    assert!(super::protocol_json::encode(&notification("file:///a.fc", 1, result), 16 * 1024 * 1024, 262144).is_ok());
}

#[test]
fn clean_cache_exact_identity_and_eviction() {
    let mut cache = CleanCache::default();
    for n in 0..65u8 { cache.insert(&[n]); }
    assert!(!cache.contains(&[0]));
    assert!(cache.contains(&[64]));
    assert!(!cache.contains(&[64, 0]));
    assert_eq!(cache.bytes, 64);
    cache.insert(&vec![0; 8 * 1024 * 1024 + 1]);
    assert_eq!(cache.bytes, 64);
}

#[test]
fn cache_rechecks_external_dependency_changes() {
    use fastc_check::semantic_workspace::{Documents, SemanticWorkspace};
    use fastc_syntax::{module_graph::GraphLimits, module_loader::LoadLimits};
    let root = std::env::temp_dir().join(format!("fastc-cache-disk-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let entry = root.join("entry.fc");
    let helper = root.join("helper.fc");
    std::fs::write(&helper, "export fn value() -> int = 1\n").unwrap();
    let workspace = SemanticWorkspace::new(&root, LoadLimits {
        graph: GraphLimits { nodes: 8, edges: 8, depth: 8 },
        source_bytes: 4096,
    }, b"lsp-v1").unwrap();
    let mut docs = Documents::new(8, 4096);
    docs.open(entry.clone(), 1, "import helper\n".into()).unwrap();
    let mut cache = CleanCache::default();
    let first = analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap();
    assert!(first.iter().all(|(_, diagnostics)| diagnostics.is_empty()));
    assert_eq!(cache.entries.len(), 1);
    std::fs::write(&helper, "export fn value() -> int = true\n").unwrap();
    let changed = analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap();
    assert!(changed.iter().any(|(_, diagnostics)| !diagnostics.is_empty()));
    assert_eq!(cache.entries.len(), 1);
    std::fs::write(&helper, "export fn value() -> int = 1\n").unwrap();
    assert_eq!(analyze_cached(&mut cache, &workspace, &docs, &entry).unwrap(), first);
    std::fs::remove_dir_all(root).unwrap();
}
