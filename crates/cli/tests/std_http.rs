//! std.http (ADR 0046) as a real server: `curl`, keep-alive, many clients
//! at once, and a slow client closed by the timeout while others are
//! served.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = r#"import std.http.{Request, Response, header, text, serve}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn app(r: Request) -> Response = match r.path {
    "/hello" => text(200, "hi {header(r, "host") catch "?"}")
    "/echo" => Response(status: 201, headers: [("x-echo", "yes")], body: r.body)
    _ => text(404, "nothing at {r.path}")
}

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, app) catch e => panic("serve: {e}")
}
"#;

/// The server, killed when dropped.
struct Server {
    child: Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(name: &str) -> Server {
    start_source(name, APP)
}

/// Builds and runs `source` in its own folder, which is its working
/// directory.
fn start_source(name: &str, source: &str) -> Server {
    let dir = std::env::temp_dir().join(format!("fastc-std-http-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, bin) = (dir.join("app.fc"), dir.join("app"));
    std::fs::write(&src, source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(&bin).current_dir(&dir).env("PORT", port.to_string()).stdout(Stdio::null()).spawn().unwrap();
    let server = Server { child, port, dir };
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    server
}

/// Sends `request` raw and reads until the server closes.
fn exchange(port: u16, request: &[u8]) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(request).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn curl(args: &[&str]) -> Option<String> {
    let out = Command::new("curl").args(["-sS", "--max-time", "5"]).args(args).output().ok()?;
    assert!(out.status.success(), "curl {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    Some(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn curl_gets_posts_and_reuses_the_connection() {
    let server = start("curl");
    let base = format!("http://127.0.0.1:{}", server.port);
    let Some(hello) = curl(&[&format!("{base}/hello")]) else {
        eprintln!("skipped: curl isn't installed");
        return;
    };
    assert_eq!(hello, format!("hi 127.0.0.1:{}", server.port));
    assert_eq!(curl(&["-d", "ping", &format!("{base}/echo")]).unwrap(), "ping");
    let head = curl(&["-I", &format!("{base}/hello")]).unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n") && head.contains("content-length: "), "{head}");
    let date = head.lines().find_map(|l| l.strip_prefix("date: ")).expect("a date header");
    assert!(date.len() == 29 && date.ends_with(" GMT") && date.as_bytes()[3] == b',', "{date}");
    let both = curl(&["-v", &format!("{base}/hello"), &format!("{base}/missing")]).unwrap();
    assert!(both.contains("nothing at /missing"), "{both}");
    assert!(both.contains("Re-using existing connection") || both.contains("Reusing existing"), "{both}");
}

#[test]
fn many_clients_at_once_are_all_answered() {
    let server = start("many");
    let port = server.port;
    let clients: Vec<_> = (0..32).map(|i| std::thread::spawn(move || {
        exchange(port, format!("GET /hello HTTP/1.1\r\nHost: c{i}\r\nConnection: close\r\n\r\n").as_bytes())
    })).collect();
    for (i, c) in clients.into_iter().enumerate() {
        let out = c.join().unwrap();
        assert!(out.starts_with("HTTP/1.1 200 OK\r\n") && out.ends_with(&format!("hi c{i}")), "{out}");
    }
}

/// An HTTP/1.0 client keeps a connection only when the answer says so
/// (RFC 9112, section 9.3): without the header, `ab -k` waited for a
/// close that never came. One that doesn't ask has its connection closed.
#[test]
fn http10_keep_alive_is_confirmed_and_otherwise_closed() {
    let server = start("http10");
    let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    for i in 0..3 {
        s.write_all(format!("GET /hello HTTP/1.0\r\nHost: k{i}\r\nConnection: Keep-Alive\r\n\r\n").as_bytes()).unwrap();
        let want = format!("hi k{i}");
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while !String::from_utf8_lossy(&out).ends_with(&want) {
            let n = s.read(&mut buf).expect("the answer never arrived");
            assert!(n > 0, "closed after {i} answers: {}", String::from_utf8_lossy(&out));
            out.extend_from_slice(&buf[..n]);
        }
        let out = String::from_utf8_lossy(&out);
        assert!(out.contains("connection: keep-alive\r\n") && !out.contains("connection: close"), "{out}");
    }
    let out = exchange(server.port, b"GET /hello HTTP/1.0\r\nHost: h\r\n\r\n");
    assert!(out.contains("connection: close\r\n") && out.ends_with("hi h"), "{out}");
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: h\r\nConnection: close\r\n\r\n");
    assert!(!out.contains("keep-alive"), "{out}");
}

#[test]
fn broken_and_oversized_requests_are_refused_and_closed() {
    let server = start("refused");
    let out = exchange(server.port, b"POST /echo HTTP/1.1\r\nContent-Length: 2000000\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 413 Content Too Large\r\n") && out.contains("connection: close"), "{out}");
    let out = exchange(server.port, b"GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n");
    assert!(out.starts_with("HTTP/1.1 501 Not Implemented\r\n"), "{out}");
}

#[test]
fn a_slow_client_is_closed_while_others_are_served() {
    let server = start("slow");
    let mut slow = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    slow.write_all(b"GET /hello HTTP/1.1\r\nHost: sl").unwrap();
    let began = Instant::now();
    let out = exchange(server.port, b"GET /hello HTTP/1.1\r\nHost: quick\r\nConnection: close\r\n\r\n");
    assert!(out.ends_with("hi quick"), "{out}");
    slow.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut rest = Vec::new();
    let n = slow.read_to_end(&mut rest).expect("the server closes the slow client");
    let waited = began.elapsed();
    assert_eq!(n, 0, "the slow client got {}", String::from_utf8_lossy(&rest));
    assert!(waited >= Duration::from_secs(9) && waited <= Duration::from_secs(13), "closed after {waited:?}");
}

#[test]
fn the_todo_server_example_creates_lists_updates_and_deletes() {
    if !std::path::Path::new("/usr/include/sqlite3.h").exists() {
        eprintln!("skipped: sqlite3.h isn't installed");
        return;
    }
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/applications/todo_server.fc")).unwrap();
    let server = start_source("todos", &source);
    let todos = format!("http://127.0.0.1:{}/todos", server.port);
    let Some(created) = curl(&["-d", "buy \"milk\"", "-w", " %{http_code}", &todos]) else {
        eprintln!("skipped: curl isn't installed");
        return;
    };
    assert_eq!(created, r#"{"id": 1} 201"#);
    let second = curl(&["-D", "-", "-d", "write docs", "-w", " %{http_code}", &todos]).unwrap();
    assert!(second.ends_with(r#"{"id": 2} 201"#) && second.to_ascii_lowercase().contains("location: /todos/2\r\n"), "{second}");
    let duplicate = curl(&["-d", "write docs", "-w", " %{http_code}", &todos]).unwrap();
    assert!(duplicate.ends_with(" 409") && duplicate.contains("UNIQUE"), "{duplicate}");
    assert_eq!(curl(&["-X", "PUT", "-w", "%{http_code}", &format!("{todos}/1/done")]).unwrap(), "204");
    assert_eq!(curl(&["-X", "DELETE", "-w", "%{http_code}", &format!("{todos}/2")]).unwrap(), "204");
    assert_eq!(curl(&["-X", "DELETE", "-w", " %{http_code}", &format!("{todos}/2")]).unwrap(), "no todo 2 404");
    assert_eq!(curl(&[&todos]).unwrap(), r#"[{"id": 1, "title": "buy \"milk\"", "done": true}]"#);
    assert_eq!(curl(&[&format!("{todos}/1")]).unwrap(), r#"{"id": 1, "title": "buy \"milk\"", "done": true}"#);
    assert_eq!(curl(&["-w", " %{http_code}", &format!("{todos}/x")]).unwrap(), "no such route 404");
    assert_eq!(curl(&["-X", "PATCH", "-w", " %{http_code}", &todos]).unwrap(), "method not allowed 405");
}

#[test]
fn serve_refuses_cookie_guarded_unsafe_routes_from_other_sites() {
    let source = r#"import std.http.{Request, Response, Route, Cookie, AuthError, get, post, serve, text, same_origin}

type Viewer(id: int)
type Oops(code: int)

fn signed_in(db: str, session: Cookie) -> Viewer fails AuthError = Viewer(id: session.value.reveal().to_int() catch fail Unauthorized)
fn me(v: Viewer) -> Response = text(200, "me")
fn send(v: Viewer) -> Response = text(200, "sent")
fn routes() -> [Route[Viewer, Oops]] = [get("/me", me), post("/send", send)]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    serve(routes().through(signed_in), open, refuse, port: 18080) catch _ => print("net")
}
"#;
    let dir = std::env::temp_dir().join(format!("fastc-std-http-cookie-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, source).unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").arg("run").arg(&src).output().unwrap();
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(!ran.status.success(), "serve started: {stderr}");
    assert!(stderr.contains("POST /send take a cookie credential, so wrap them in `same_origin()`"), "{stderr}");
    assert!(!stderr.contains("GET /me"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cookie_guarded_routes_under_same_origin_are_served_and_not_stored() {
    let server = start_source("cookie-served", r#"import std.http.{Request, Response, Route, Cookie, AuthError, get, post, serve, text, same_origin}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

type Viewer(id: int)
type Oops(code: int)

fn signed_in(db: str, session: Cookie) -> Viewer fails AuthError = Viewer(id: session.value.reveal().to_int() catch fail Unauthorized)
fn me(v: Viewer) -> Response = text(200, "user {v.id}")
fn send(v: Viewer) -> Response = text(200, "sent")
fn routes() -> [Route[Viewer, Oops]] = [get("/me", me), post("/send", send)]
fn open() -> str fails Oops = "db"
fn refuse(e: Oops) -> Response = text(500, "")

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    serve(same_origin(routes()).through(signed_in), open, refuse, port: at, workers: 1, address: "127.0.0.1") catch e => panic("serve: {e}")
}
"#);
    let answer = exchange(server.port, b"GET /me HTTP/1.1\r\nHost: x\r\nCookie: session=4\r\nConnection: close\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("cache-control: no-store\r\n") && answer.contains("vary: cookie\r\n"), "{answer}");
    assert!(answer.ends_with("user 4"), "{answer}");
}

/// `fastc docs --openapi` follows the routes through `same_origin()` and
/// `cors(…)`, which keep them as they are, and through the program's own
/// functions taking a table and returning one built from it.
#[test]
fn docs_openapi_follows_same_origin_cors_and_wrapping_functions() {
    let app = r#"import std.http.{get, post, serve, same_origin, cors, openapi, problem, Route}

type Db(name: str)

type Missing(id: int)

type Note(id: int, text: str)

fn list(_db: Db) -> [Note] fails Missing = []

fn create(_db: Db, input: Note) -> Note = input

fn notes() -> [Route[Db, Missing]] = same_origin([
    get("/notes", list),
    post("/notes", create)
])

fn guarded(rs: [Route[Db, Missing]]) -> [Route[Db, Missing]] = rs.cors(["https://app.example"]).mount("/api")

fn joined[S, E](rs: [Route[S, E]], extra: [Route[S, E]]) -> [Route[S, E]] {
    both = [rs, extra].flatten()
    both.same_origin()
}

fn open() -> Db fails Missing = Db(name: "app")

fn main() {
    print(openapi(notes().same_origin(), title: "Notes", version: "1"))
    serve(joined(guarded(notes()), [get("/health", list)]), open, e => problem(500, "no {e.id}")) catch _ => print("net")
}
"#;
    let dir = std::env::temp_dir().join(format!("fastc-docs-openapi-guards-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, app).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(["docs", "--openapi"]).arg(&src).output().unwrap();
    let doc = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    for needle in [
        r#""paths":{"/api/notes":{"get":{"operationId":"list""#,
        r#""post":{"operationId":"create""#,
        r#""/health":{"get":{"operationId":"list""#,
        r#""Note":{"type":"object""#,
    ] {
        assert!(doc.contains(needle), "{needle} in {doc}");
    }
    // `openapi(…)` in the program follows them too, when compiling.
    let run = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(["check"]).arg(&src).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A table written inline under `.same_origin()`, `.cors(…)` or
/// `.mount(…)` has the type the function returning it declares, as it
/// has under `same_origin([…])`, so a handler that can't fail is taken;
/// `cors(routes, origins)` reads its arguments as `routes.cors(origins)`.
#[test]
fn inline_tables_under_table_methods_take_the_declared_type() {
    let app = r#"import std.http.{get, post, serve, same_origin, cors, through, problem, Route, Bearer, AuthError}

type Db(name: str)

type Missing(id: int)

type Note(id: int, text: str)

fn list(_db: Db) -> [Note] = []

fn create(_db: Db, input: Note) -> Note = input

fn notes() -> [Route[Db, Missing]] = [get("/notes", list), post("/notes", create)].same_origin()

fn shared() -> [Route[Db, Missing]] = [get("/shared", list)].cors(["https://app.example"]).mount("/v1")

fn open() -> [Route[Db, Missing]] = cors([get("/open", list)], ["https://app.example"], credentials: true)

fn db() -> Db fails Missing = Db(name: "app")

type User(name: str)

fn mine(_u: User) -> [Note] = []

fn signed_in(_db: Db, token: Bearer) -> User fails AuthError = User(name: token.token.reveal())

fn guarded() -> [Route[Db, Missing]] = [get("/mine", mine)].through(signed_in).same_origin()

fn called() -> [Route[Db, Missing]] = through([get("/called", mine)], signed_in)

fn main() {
    serve([notes(), shared(), open(), guarded(), called()].flatten(), db, e => problem(500, "no {e.id}")) catch _ => print("net")
}
"#;
    let dir = std::env::temp_dir().join(format!("fastc-inline-table-methods-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, app).unwrap();
    let check = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").arg("check").arg(&src).output().unwrap();
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(["docs", "--openapi"]).arg(&src).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let doc = String::from_utf8_lossy(&out.stdout);
    for needle in [r#""/notes":{"get":{"operationId":"list""#, r#""/v1/shared":{"get""#, r#""/open":{"get""#, r#""/mine":{"get""#, r#""/called":{"get""#] {
        assert!(doc.contains(needle), "{needle} in {doc}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `fastc docs --openapi` checks the program and writes what it serves:
/// nothing runs, so `open`, which would print, is never called (ADR 0062
/// sections 4 and 5).
#[test]
fn docs_openapi_describes_the_served_table_without_running_it() {
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let program = std::fs::read_to_string(golden.join("openapi.fc")).unwrap();
    let served = program.replace(
        "fn main() {\n    print(openapi(app().mount(\"/v1\"), title: \"Tasks\", version: \"1.0.0\"))\n}",
        "fn open() -> Db fails Missing {\n    print(\"opened the database\")\n    Db(name: \"app\")\n}\n\nfn refuse(e: Missing) -> Response = problem(500, \"no {e.id}\")\n\n\
         fn main() {\n    serve(app().mount(\"/v1\"), open, refuse, port: 18080) catch _ => print(\"net\")\n}",
    ).replace("import std.http.{", "import std.http.{serve, ");
    assert!(served.contains("serve(app()"));
    let expected = std::fs::read_to_string(golden.join("openapi.out")).unwrap()
        .replace(r#""info":{"title":"Tasks","version":"1.0.0"}"#, r#""info":{"title":"API","version":"0.1.0"}"#);
    let dir = std::env::temp_dir().join(format!("fastc-docs-openapi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, &served).unwrap();
    let docs = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").args(args).arg(&src).output().unwrap();
    for args in [&["docs", "--openapi"][..], &["docs", "--openapi", "3.1"], &["docs", "--openapi", "3.1.0"]] {
        let out = docs(args);
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{args:?}");
    }
    let newer = docs(&["docs", "--openapi", "3.2"]);
    assert_eq!(newer.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&newer.stderr).contains("fastc writes OpenAPI 3.1, not 3.2"));
    std::fs::write(&src, served.replace("serve(app().mount(\"/v1\")", "serve(app().filter(r => r.method == \"GET\")")).unwrap();
    let filtered = docs(&["docs", "--openapi"]);
    assert!(!filtered.status.success());
    assert!(String::from_utf8_lossy(&filtered.stderr).contains("the routes `main` passes to `serve` can't be followed when compiling"), "{}", String::from_utf8_lossy(&filtered.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

const PANICS: &str = r#"import std.http.{Request, Response, text, serve}
import std.net.{listen}

extern "stdlib.h" {
    fn getenv(name: cstr) -> cstr?
}

fn deep(n: int) -> int {
    if n == 0 { return 0 }
    return 1 + deep(n - 1)
}

fn app(r: Request) -> Response = match r.path {
    "/boom" => text(200, "{[1][r.path.byte_count()]}")
    "/deep" => text(200, "{deep(100000000)}")
    _ => text(200, "ok")
}

fn main() {
    raw = getenv("PORT") catch panic("PORT is unset")
    at = (raw.to_str() catch "").to_int() catch panic("PORT isn't a number")
    l = listen("127.0.0.1", at) catch e => panic("listen: {e}")
    serve(l, app) catch e => panic("serve: {e}")
}
"#;

/// A panic, or a stack overflow (release builds), while a request is
/// handled answers that request 500 before the process ends (ADR 0121):
/// a one-process `serve` still ends, with the panic on stderr, after
/// answering; HEAD gets no body.
#[test]
fn a_panicking_request_is_answered_500_before_the_process_ends() {
    let dir = std::env::temp_dir().join(format!("fastc-std-http-panics-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("app.fc");
    std::fs::write(&src, PANICS).unwrap();
    for debug in [false, true] {
        let bin = dir.join(if debug { "app-debug" } else { "app" });
        let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
        build.env_remove("FASTC_STRICT").arg("build").arg(&src).arg("-o").arg(&bin);
        if debug {
            build.arg("--debug");
        }
        let built = build.output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        // AddressSanitizer reports a debug build's stack overflow itself.
        let cases: &[(&str, &str, &str)] = if debug { &[("GET", "/boom", "index 5 out of bounds")] } else {
            &[("GET", "/boom", "index 5 out of bounds"), ("HEAD", "/boom", "index 5 out of bounds"), ("GET", "/deep", "panic: stack overflow")]
        };
        for &(method, path, why) in cases {
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let child = Command::new(&bin).current_dir(&dir).env("PORT", port.to_string())
                .stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while TcpStream::connect(("127.0.0.1", port)).is_err() {
                assert!(Instant::now() < deadline, "the server never listened");
                std::thread::sleep(Duration::from_millis(20));
            }
            let answer = exchange(port, format!("{method} {path} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes());
            let body = if method == "HEAD" { "" } else { "500 Internal Server Error\n" };
            assert!(answer.starts_with("HTTP/1.1 500 Internal Server Error\r\n"), "{method} {path} debug={debug}: {answer:?}");
            assert!(answer.contains("\r\nconnection: close\r\n") && answer.ends_with(&format!("\r\n\r\n{body}")), "{answer:?}");
            let out = child.wait_with_output().unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "{method} {path} debug={debug}: {stderr}");
            assert!(stderr.contains(why), "{stderr}");
        }
    }
    // Behind an answer not yet sent, a 500 would land inside the stream:
    // the connection is only closed.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(dir.join("app")).current_dir(&dir).env("PORT", port.to_string())
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    let answer = exchange(port, b"GET / HTTP/1.1\r\nhost: x\r\n\r\nGET /boom HTTP/1.1\r\nhost: x\r\n\r\n");
    assert!(!answer.contains(" 500 "), "{answer:?}");
    assert_eq!(child.wait().unwrap().code(), Some(101));
    let _ = std::fs::remove_dir_all(&dir);
}
