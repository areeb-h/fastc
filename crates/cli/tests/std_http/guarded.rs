//! Answers of a guarded route that its handler doesn't make: the server's
//! own, after a panic, at the deadline, when it is full or can't send what
//! the handler gave, are marked as the handler's are (ADR 0061 section 6).

use super::*;

const APP: &str = r#"import std.http.{Request, Response, Route, Cookie, AuthError, get, post, serve, serve_workers, handle, text, file, header, same_origin, flatten}
import std.time.{sleep, milliseconds}
import std.process.{env}

type Viewer(id: int)
type Oops(code: int)

fn signed_in(db: str, session: Cookie) -> Viewer fails AuthError = Viewer(id: session.value.reveal().to_int() catch fail Unauthorized)

fn at(xs: [int], i: int) -> int = xs[i]

fn deep(n: int) -> int = if n < 0 then 0 else deep(n + 1) + deep(n + 2)

fn act(name: str) -> Response fails Oops {
    match name {
        "fail" => fail Oops(code: 502)
        "panic" => print(at([1], name.count()))
        "late" => {
            sleep(milliseconds(20))
            print(at([1], name.count()))
        }
        "overflow" => print(deep(1))
        "slow" => sleep(milliseconds(1500))
        "unsendable" => return text(200, "x").header("x-echo", "a\nb")
        "unsendable-late" => {
            sleep(milliseconds(20))
            return text(200, "x").header("x-echo", "a\nb")
        }
        "file" => return file("app.fc")
        _ => {}
    }
    text(200, name)
}

fn guarded(v: Viewer, name: str) -> Response fails Oops = act(name)?
fn open(db: str, name: str) -> Response fails Oops = act(name)?
fn put(v: Viewer, body: [byte]) -> Response = text(200, "{body.count()}")
fn put_open(db: str, body: [byte]) -> Response = text(200, "{body.count()}")

fn mine() -> [Route[Viewer, Oops]] = [get("/mine/{name}", guarded), post("/mine", put)]
fn routes() -> [Route[str, Oops]] = [
    same_origin(mine()).through(signed_in),
    [get("/open/{name}", open), post("/open", put_open)]
].flatten()
fn state() -> str fails Oops = "db"
fn errors(e: Oops) -> Response = text(e.code, "mapped")

fn setting(name: str) -> str {
    found = env(name) catch none
    found catch ""
}

fn main() {
    port = setting("PORT").to_int() catch 0
    if setting("PLAIN") == "1" {
        serve_workers("127.0.0.1", port, 1, () => r => handle(routes(), "db", errors, r), handler_timeout_ms: 400) catch e => panic("serve: {e}")
        return
    }
    serve(routes(), state, errors, port:, workers: 1, address: "127.0.0.1", handler_timeout_ms: 400, max_in_flight: 2) catch e => panic("serve: {e}")
}
"#;

fn get(port: u16, method: &str, path: &str) -> String {
    exchange(port, format!("{method} {path} HTTP/1.1\r\nHost: x\r\nCookie: session=4\r\nConnection: close\r\n\r\n").as_bytes())
}

fn marked(answer: &str, status: &str, what: &str) {
    let head = answer.split("\r\n\r\n").next().unwrap();
    assert!(head.starts_with(&format!("HTTP/1.1 {status} ")), "{what}: {answer}");
    assert_eq!(head.matches("\r\ncache-control: no-store").count(), 1, "{what}: {answer}");
    assert_eq!(head.matches("\r\nvary: cookie").count(), 1, "{what}: {answer}");
    assert_eq!(head.matches("\r\ncontent-type: ").count(), 1, "{what}: {answer}");
}

fn unmarked(answer: &str, status: &str, what: &str) {
    assert!(answer.starts_with(&format!("HTTP/1.1 {status} ")), "{what}: {answer}");
    assert!(!answer.contains("cache-control: ") && !answer.contains("vary: "), "{what}: {answer}");
}

/// Waits until the worker started in place of one that panicked answers.
fn settled(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !get(port, "GET", "/open/ok").ends_with("ok") {
        assert!(Instant::now() < deadline, "no worker answers");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `get` of a path that may end the worker: one that ends within a second
/// of its start counts towards stopping the server.
fn get_last(port: u16, method: &str, path: &str) -> String {
    settled(port);
    if ["panic", "late", "overflow"].iter().any(|p| path.ends_with(p)) {
        std::thread::sleep(Duration::from_millis(1100));
    }
    get(port, method, path)
}

const CASES: &[(&str, &str)] = &[
    ("ok", "200"), ("fail", "502"), ("slow", "504"), ("unsendable", "500"), ("unsendable-late", "500"),
    ("file", "200"), ("panic", "500"), ("late", "500"), ("overflow", "500"),
];

/// What is wrong is gathered, so a failure names every answer.
fn every_answer(port: u16, what: &str, cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for &(name, status) in cases {
        for method in ["GET", "HEAD"] {
            let answer = get_last(port, method, &format!("/mine/{name}"));
            let open = get_last(port, method, &format!("/open/{name}"));
            let checks = std::panic::catch_unwind(|| {
                marked(&answer, status, &format!("{what} {method} {name}"));
                assert!(method == "GET" || answer.ends_with("\r\n\r\n"), "{what} {name}: {answer}");
                if name != "file" || method == "HEAD" {
                    unmarked(&open, status, &format!("{what} {method} open {name}"));
                }
            });
            if checks.is_err() {
                wrong.push(format!("{method} {name}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{what}: {wrong:?}");
}

fn start_guarded(name: &str, set: &[&str]) -> Server {
    let source = set.iter().fold(APP.to_string(), |s, v| s.replace(&format!("setting(\"{v}\")"), "\"1\""));
    start_source(name, &source)
}

#[test]
fn every_answer_of_a_guarded_route_is_marked() {
    let server = start_guarded("guarded", &[]);
    every_answer(server.port, "guarded", CASES);
}

/// The same when a handler of its own calls `handle`.
#[test]
fn a_handler_calling_handle_has_its_guarded_answers_marked() {
    let server = start_guarded("guarded-plain", &["PLAIN"]);
    every_answer(server.port, "plain", CASES);
}

/// One request's mark isn't another's.
#[test]
fn a_guarded_answer_leaves_the_next_unmarked() {
    let server = start_guarded("guarded-next", &[]);
    let port = server.port;
    // On one connection, a guarded request and then an open one.
    let both = exchange(port, b"GET /mine/fail HTTP/1.1\r\nHost: x\r\nCookie: session=4\r\n\r\nGET /open/unsendable HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    let second = both.rfind("HTTP/1.1 ").unwrap();
    marked(&both[..second], "502", "first of two");
    unmarked(&both[second..], "500", "second of two");
}
