use std::io::Write;
use std::process::{Command, Stdio};

fn check(source: &[u8]) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("fastc-editor-test-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("editor-test.fc"), "").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .current_dir(&dir).args(["check-buffer", "editor-test.fc"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn editor_buffer_protocol() {
    let (code, json) = check(b"fn main() { print(42) }");
    assert_eq!(code, 0, "{json}");
    assert_eq!(json.trim(), r#"{"schema_version":1,"status":"ok","diagnostics":[]}"#);
    let (code, json) = check(b"fn main() { print(unknown) }");
    assert_eq!(code, 1, "{json}");
    assert!(json.contains(r#""status":"source_error""#));
    assert!(json.contains("editor-test.fc"));
    let (code, json) = check(&[255]);
    assert_eq!(code, 3);
    assert!(json.contains(r#""status":"io_error""#));
}

#[test]
fn editor_buffer_requires_entry_path() {
    let out = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("check-buffer").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stdout).unwrap().contains("invocation_error"));
}

#[test]
fn reusable_modules_do_not_require_main() {
    for source in [
        "export fn show(total: int) { print(total) }",
        "fn show(total: int) { print(total) }",
        "type Item(value: int)",
        "",
    ] {
        let (code, json) = check(source.as_bytes());
        assert_eq!(code, 0, "{source}: {json}");
    }
    let (code, json) = check(b"export fn show(total: int) { print(unknown) }");
    assert_eq!(code, 1, "{json}");
    assert!(json.contains("unknown"));
}

/// A project with modules in a folder that import each other by their
/// project paths, and a database whose migrations make `books`.
fn shop_project() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-editor-project-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let _ = std::fs::remove_dir_all(&dir);
    for (path, body) in [
        ("fastc.toml", "[package]\nname = \"shop\"\n\n[database.main]\nmigrations = \"migrations/main\"\n"),
        ("migrations/main/0001_books.sql", "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL) STRICT;\n"),
        ("main.fc", "import shop.cart.{total}\n\nfn main() {\n    print(total([1, 2, 3]))\n}\n"),
        ("shop/price.fc", "export fn double(x: int) -> int = x * 2\n"),
        ("shop/cart.fc", "import shop.price.{double}\n\nexport fn total(xs: [int]) -> int = xs.map(x => double(x)).sum()\n"),
        ("shop/report.fc", "import shop.cart.{total}\n\nfn main() {\n    print(total([4]))\n}\n"),
    ] {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, body).unwrap();
    }
    dir
}

fn check_buffer_in(dir: &std::path::Path, file: &str, source: &str) -> (i32, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .current_dir(dir).args(["check-buffer", file])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap())
}

/// An editor checks a file from its own folder: a module in a project's
/// subfolder resolves its imports from the project's root, as the
/// project's build does, and reads the project's databases.
#[test]
fn subfolder_files_resolve_from_their_project_root() {
    let dir = shop_project();
    let shop = dir.join("shop");
    let cart = std::fs::read_to_string(shop.join("cart.fc")).unwrap();
    for (cwd, file) in [(&shop, "cart.fc"), (&dir, "shop/cart.fc")] {
        let (code, json) = check_buffer_in(cwd, file, &cart);
        assert_eq!(code, 0, "{file}: {json}");
        assert_eq!(json.trim(), r#"{"schema_version":1,"status":"ok","diagnostics":[]}"#);
    }
    // An unsaved edit is still what's checked, and its errors are its own.
    let (code, json) = check_buffer_in(&shop, "cart.fc", &cart.replace("double(x)", "triple(x)"));
    assert_eq!(code, 1, "{json}");
    assert!(json.contains("`triple` is not a known function"), "{json}");
    assert!(!json.contains("no module"), "{json}");
    // The project's database: a column its migrations don't make is refused.
    let query = "import std.sqlite.{open, all}\n\ntype Book(id: int, title: str)\n\n\
        export fn titles() -> [Book] {\n    db = open(\":memory:\") catch _ {\n        return []\n    }\n    \
        db.all(sql { SELECT id, titel FROM books }) catch _ => []\n}\n";
    let (code, json) = check_buffer_in(&shop, "books.fc", query);
    assert_eq!(code, 1, "{json}");
    assert!(json.contains("no such column: titel"), "{json}");
    let (code, json) = check_buffer_in(&shop, "books.fc", &query.replace("titel", "title"));
    assert_eq!(code, 0, "{json}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// `fastc check` of a file in a project's subfolder, from the project's
/// root or from the subfolder, checks it as the project's build does.
#[test]
fn check_of_a_subfolder_file_uses_its_project_root() {
    let dir = shop_project();
    for (cwd, file) in [(dir.clone(), "shop/report.fc"), (dir.join("shop"), "report.fc")] {
        let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&cwd).args(["check", file]).output().unwrap();
        assert!(out.status.success(), "{file}: {}", String::from_utf8_lossy(&out.stderr));
        let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&cwd).args(["check", "--json-v1", file]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"{"schema_version":1,"status":"ok","diagnostics":[]}"#);
    }
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(dir.join("shop")).args(["run", "report.fc"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "8\n", "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_dir_all(dir).unwrap();
}

fn fastc_in(cwd: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(cwd).args(args).output().unwrap()
}

/// `fastc check` of a library, a file that exports declarations and has
/// no `main`, checks it as the project's build checks its modules; the
/// project's entry, a file exporting nothing and `fastc run` still ask
/// for `main`.
#[test]
fn check_of_a_library_file_needs_no_main() {
    let dir = shop_project();
    let ok = r#"{"schema_version":1,"status":"ok","diagnostics":[]}"#;
    for (cwd, file) in [(dir.clone(), "shop/cart.fc"), (dir.join("shop"), "cart.fc"), (dir.join("shop"), "price.fc")] {
        let out = fastc_in(&cwd, &["check", file]);
        assert!(out.status.success(), "{file}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&fastc_in(&cwd, &["check", "--json-v1", file]).stdout).trim(), ok);
        assert_eq!(String::from_utf8_lossy(&fastc_in(&cwd, &["check", "--json", file]).stdout).trim(), "[]");
    }
    // A library's own errors are still reported.
    std::fs::write(dir.join("shop/price.fc"), "export fn double(x: int) -> int = x * two\n").unwrap();
    let out = fastc_in(&dir, &["check", "shop/cart.fc"]);
    assert!(String::from_utf8_lossy(&out.stderr).contains("two"), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::write(dir.join("shop/price.fc"), "export fn double(x: int) -> int = x * 2\n").unwrap();
    // Running a library still needs `main`.
    let out = fastc_in(&dir, &["run", "shop/cart.fc"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("has no `fn main()`"), "{}", String::from_utf8_lossy(&out.stderr));
    // So do the project's entry, even exporting, and a file exporting nothing.
    std::fs::write(dir.join("main.fc"), "import shop.cart.{total}\n\nexport fn all() -> int = total([1])\n").unwrap();
    std::fs::write(dir.join("shop/loose.fc"), "fn helper() -> int = 1\n").unwrap();
    for (cwd, file) in [(dir.clone(), "main.fc"), (dir.join("shop"), "../main.fc"), (dir.clone(), "shop/loose.fc")] {
        let out = fastc_in(&cwd, &["check", "--json-v1", file]);
        assert_eq!(out.status.code(), Some(1), "{file}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("has no `fn main()`"), "{file}: {}", String::from_utf8_lossy(&out.stdout));
    }
    std::fs::remove_dir_all(&dir).unwrap();
    // Outside a project too: an exporting file is a library.
    let alone = std::env::temp_dir().join(format!("fastc-editor-library-{}", std::process::id()));
    std::fs::create_dir_all(&alone).unwrap();
    std::fs::write(alone.join("lib.fc"), "export fn add(a: int, b: int) -> int = a + b\n").unwrap();
    let out = fastc_in(&alone, &["check", "lib.fc"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::remove_dir_all(alone).unwrap();
}

/// Frames LSP messages for `fastc lsp`'s stdin.
fn lsp_frames(messages: &[String]) -> Vec<u8> {
    messages.iter().flat_map(|m| format!("Content-Length: {}\r\n\r\n{m}", m.len()).into_bytes()).collect()
}

/// The `publishDiagnostics` bodies `fastc lsp` wrote, in order.
fn lsp_published(stdout: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(stdout);
    text.split("Content-Length: ").filter_map(|frame| frame.split_once("\r\n\r\n").map(|(_, body)| body.to_string()))
        .filter(|body| body.contains("textDocument/publishDiagnostics")).collect()
}

/// B3.1: the language server checks every open file of a project as part
/// of its module graph. A module file (exports, no `main`) gets no false
/// "no `fn main()`" at 1:1, and its own real error is reported on it,
/// at its span, not on the entry that imports it.
#[test]
fn language_server_reports_module_files_without_a_false_main_error() {
    let dir = shop_project();
    let uri = |p: &str| format!("file://{}", dir.join(p).display());
    let open = |p: &str, text: &str| format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","languageId":"fastc","version":1,"text":{:?}}}}}}}"#,
        uri(p), text);
    let session = |cart: &str| {
        let input = lsp_frames(&[
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"rootUri":"file://{}","capabilities":{{}}}}}}"#, dir.display()),
            r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.into(),
            open("shop/cart.fc", cart),
            open("main.fc", &std::fs::read_to_string(dir.join("main.fc")).unwrap()),
            r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#.into(),
            r#"{"jsonrpc":"2.0","method":"exit"}"#.into(),
        ]);
        let mut child = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).arg("lsp")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(&input).unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
        lsp_published(&out.stdout)
    };
    let cart = std::fs::read_to_string(dir.join("shop/cart.fc")).unwrap();
    let published = session(&cart);
    assert!(!published.is_empty());
    for body in &published {
        assert!(body.contains(r#""diagnostics":[]"#), "{body}");
        assert!(!body.contains("fn main()"), "{body}");
    }
    let broken = cart.replace("double(x)", "doubled(x)");
    let published = session(&broken);
    let on_cart: Vec<_> = published.iter().filter(|b| b.contains("shop/cart.fc")).collect();
    let on_main: Vec<_> = published.iter().filter(|b| b.contains("/main.fc")).collect();
    assert!(on_cart.iter().all(|b| b.contains("`doubled` is not a known function") && b.contains(r#""line":2"#)), "{on_cart:?}");
    assert!(!on_cart.is_empty() && !on_main.is_empty());
    assert!(on_main.iter().all(|b| b.contains(r#""diagnostics":[]"#)), "{on_main:?}");
    assert!(published.iter().all(|b| !b.contains("fn main()")), "{published:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// B6.9: `fastc symbols` given a project's folder or its `fastc.toml`
/// lists every module's own declarations, by module path, in the
/// `fastc.symbols.v1` members; a module file named alone gives its own;
/// an error in one module is reported with the modules that check.
#[test]
fn symbols_over_a_project_lists_every_module() {
    let dir = shop_project();
    for (cwd, target) in [(dir.clone(), "."), (dir.clone(), "fastc.toml"), (dir.join("shop"), "..")] {
        let out = fastc_in(&cwd, &["symbols", target, "--json"]);
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{target}: {text}");
        assert!(text.starts_with(r#"{"schema":"fastc.symbols.v1","status":"ok","project":"#), "{text}");
        for module in ["main", "shop.cart", "shop.price", "shop.report"] {
            assert!(text.contains(&format!(r#"{{"module":"{module}","file":""#)), "{module}: {text}");
        }
        assert!(text.contains(r#""file":"shop/price.fc","revision":"fnv1a64:"#), "{text}");
        assert!(text.contains(r#""functions":[{"name":"double","line":1,"parameters":[{"name":"x","type":"int","borrow":false,"mut":false}],"return":"int","errors":null}]"#), "{text}");
        // Each function is listed once, in its own module.
        assert_eq!(text.matches(r#""name":"total""#).count(), 1, "{text}");
        assert!(!text.contains("fcmod_") && !text.contains("InvalidUtf8"), "{text}");
    }
    // A module file alone: its own declarations, checked with its imports.
    let out = fastc_in(&dir, &["symbols", "shop/cart.fc", "--json"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(text.contains(r#""functions":[{"name":"total","line":3"#) && !text.contains("double"), "{text}");
    // Call graphs stay single-file.
    let out = fastc_in(&dir, &["symbols", ".", "--json", "--name", "total", "--calls"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("FC_SYMBOLS_MODULES_UNSUPPORTED"));
    // A module that doesn't check: its diagnostic, once, though three modules import it.
    std::fs::write(dir.join("shop/price.fc"), "export fn double(x: int) -> int = x * two\n").unwrap();
    let out = fastc_in(&dir, &["symbols", ".", "--json"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(text.contains(r#""status":"source_error""#) && text.contains("`two` is not defined"), "{text}");
    assert_eq!(text.matches("`two` is not defined").count(), 1, "{text}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A pattern being typed, `Shape.` with no variant yet, is a diagnostic
/// for both editor paths: `check-buffer` and the language server, which
/// goes on serving and exits cleanly.
#[test]
fn an_incomplete_qualified_pattern_is_a_diagnostic() {
    let typing = "type Shape = Circle(r: int) | Square(s: int)\n\nfn area(s: Shape) -> int {\n    match s {\n        Shape.\n    }\n}\n\nfn main() {\n    print(area(Circle(1)))\n}\n";
    let (code, json) = check(typing.as_bytes());
    assert_eq!(code, 1, "{json}");
    assert!(json.contains("expected a variant name"), "{json}");
    let dir = std::env::temp_dir().join(format!("fastc-editor-lsp-pattern-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.fc"), typing).unwrap();
    let uri = format!("file://{}", dir.join("main.fc").display());
    let input = lsp_frames(&[
        format!(r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"rootUri":"file://{}","capabilities":{{}}}}}}"#, dir.display()),
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.into(),
        format!(r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","languageId":"fastc","version":1,"text":{typing:?}}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{uri}","version":2}},"contentChanges":[{{"text":{:?}}}]}}}}"#,
            typing.replace("Shape.\n", "Shape.Circle(r) => r\n        Shape.\n")),
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#.into(),
        r#"{"jsonrpc":"2.0","method":"exit"}"#.into(),
    ]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).arg("lsp")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let published = lsp_published(&out.stdout);
    assert_eq!(published.len(), 2, "{published:?}");
    assert!(published.iter().all(|b| b.contains("expected a variant name")), "{published:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
