//! Which answers std.http sends with a body (RFC 9110, sections 6.4.1 and
//! 8.6; RFC 9112, section 6.3), read byte by byte on one connection, with
//! another request's answer after each.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = r#"import std.http.{get, post, serve, handle, text, file, header, Request, Response, Route}
import std.net.{listen}
import std.time.{sleep, milliseconds}

type Oops(code: int)

fn hi(_s: int) -> Response = text(200, "hi")
fn given(_s: int, n: int) -> Response = text(n, "BODY")
fn late(_s: int, n: int) -> Response {
    sleep(milliseconds(5))
    text(n, "BODY")
}
fn from_file(_s: int, n: int) -> Response = file("app.fc") with (status: n)
fn tagged(_s: int) -> Response = text(200, "BODY").etag("v1")
fn take(_s: int, body: [byte]) -> Response = text(200, "{body.count()}")
fn routes() -> [Route[int, Oops]] = [
    get("/hi", hi), get("/given", given), get("/late", late), get("/file", from_file), get("/tagged", tagged), post("/take", take)
]
fn errors(e: Oops) -> Response = text(e.code, "BODY")

fn main() {
    if PLAIN {
        l = listen("127.0.0.1", PORT) catch e => panic("listen: {e}")
        http.serve(l, r => handle(routes(), 1, errors, r)) catch e => panic("serve: {e}")
    } else {
        serve(routes(), () => 1, errors, port: PORT, workers: 1, address: "127.0.0.1") catch e => panic("serve: {e}")
    }
}
"#;

struct Server {
    child: Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg("-TERM").arg(self.child.id().to_string()).status();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(name: &str, plain: bool, debug: bool) -> Server {
    let dir = std::env::temp_dir().join(format!("fastc-http-bodies-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (src, bin) = (dir.join("app.fc"), dir.join("app"));
    let source = APP.replace("PORT", &port.to_string()).replace("PLAIN", &plain.to_string())
        .replace("import std.net", "import std.http\nimport std.net");
    std::fs::write(&src, source).unwrap();
    let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
    build.env_remove("FASTC_STRICT").arg("build");
    if debug {
        build.arg("--debug");
    }
    let built = build.arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let child = Command::new(&bin).current_dir(&dir).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let server = Server { child, port, dir };
    let deadline = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "the server never listened");
        std::thread::sleep(Duration::from_millis(20));
    }
    server
}

fn exchange(port: u16, request: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// The first answer to `request` and what is sent after its head, up to
/// the answer to a second request on the same connection.
fn first(port: u16, request: &str) -> (String, String) {
    let all = exchange(port, &format!("{request}GET /hi HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"));
    let second = all.rfind("HTTP/1.1 200 ").unwrap_or_else(|| panic!("no second answer to {request:?}: {all}"));
    assert!(second > 0 && all.ends_with("\r\n\r\nhi"), "{request:?}: {all}");
    let end = all.find("\r\n\r\n").unwrap() + 4;
    assert!(end <= second, "{request:?}: {all}");
    (all[..end].to_string(), all[end..second].to_string())
}

fn asked(method: &str, path: &str, more: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{more}\r\n")
}

fn check(server: &Server) {
    let port = server.port;
    for method in ["GET", "HEAD"] {
        for path in ["given", "late", "file"] {
            for status in [204, 304, 205] {
                let what = format!("{method} {path} {status}");
                let (head, body) = first(port, &asked(method, &format!("/{path}?n={status}"), ""));
                assert!(head.starts_with(&format!("HTTP/1.1 {status} ")), "{what}: {head}");
                assert_eq!(body, "", "{what}: {head}");
                assert!(!head.contains("transfer-encoding"), "{what}: {head}");
                if status == 205 {
                    assert!(head.contains("\r\ncontent-length: 0\r\n"), "{what}: {head}");
                } else {
                    assert!(!head.contains("content-length"), "{what}: {head}");
                }
            }
            // No final answer has such a status: it is one that can't be sent.
            for status in ["100", "101", "103", "199", "99", "0", "-1", "1000"] {
                let what = format!("{method} {path} {status}");
                let (head, body) = first(port, &asked(method, &format!("/{path}?n={status}"), ""));
                assert!(head.starts_with("HTTP/1.1 500 "), "{what}: {head}");
                assert!(head.contains("\r\ncontent-length: 26\r\n"), "{what}: {head}");
                assert_eq!(body, if method == "GET" { "500 Internal Server Error\n" } else { "" }, "{what}");
            }
        }
        let (head, body) = first(port, &asked(method, "/tagged", "If-None-Match: \"v1\"\r\n"));
        assert!(head.starts_with("HTTP/1.1 304 ") && !head.contains("content-length"), "{head}");
        assert_eq!(body, "", "{head}");
        let (head, body) = first(port, &asked(method, "/given?n=404", ""));
        assert!(head.starts_with("HTTP/1.1 404 ") && head.contains("\r\ncontent-length: 4\r\n"), "{head}");
        assert_eq!(body, if method == "GET" { "BODY" } else { "" });
    }
    let (head, body) = first(port, &asked("OPTIONS", "/hi", ""));
    assert!(head.starts_with("HTTP/1.1 204 ") && !head.contains("content-length"), "{head}");
    assert_eq!(body, "");

    // Refused before a handler: the answer to HEAD says what GET's would be.
    for (method, before) in [("GET", ""), ("HEAD", ""), ("HEAD", "\r\n")] {
        for (more, status) in [
            ("Content-Length: 9999999\r\n", "413"), ("Content-Length: x\r\n", "400"), ("Transfer-Encoding: gzip\r\n", "501"),
            (&*format!("X: {}\r\n", "a".repeat(200_000)), "431"),
        ] {
            let all = exchange(port, &format!("{before}{}", asked(method, "/hi", more)));
            assert!(all.starts_with(&format!("HTTP/1.1 {status} ")), "{method} {status}: {all}");
            let (head, body) = all.split_once("\r\n\r\n").unwrap();
            assert!(head.contains("\r\ncontent-length: "), "{method} {status}: {head}");
            assert_eq!(body.is_empty(), method == "HEAD", "{method} {status}: {all}");
        }
    }
}

#[test]
fn answers_without_a_body_leave_the_connection_to_the_next() {
    check(&start("serve", false, false));
}

#[test]
fn answers_without_a_body_from_a_handler_of_its_own() {
    check(&start("plain", true, true));
}
