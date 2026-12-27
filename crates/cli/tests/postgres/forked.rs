//! A connection belongs to the process that opened it: a worker forked
//! later refuses it, and leaves the first process's session as it was.

use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

const APP: &str = r#"import std.http.{text, listen_workers, serve_workers_on, Request, Response}
import std.postgres.{Db, connect}
import std.sql.{SqlError}
import std.secret.{Secret}
import std.fs.{read_text}

fn pid(db: Db) -> int fails SqlError {
    n: int = db.one(sql { SELECT pg_backend_pid()::bigint })?
    n
}

fn block(db: Db) -> int fails SqlError {
    transaction db as tx {
        tx.run(sql { SELECT 1 })?
    }
    1
}

fn reply(db: Db, r: Request) -> Response {
    n = answer(db, r) catch e => return text(200, "failed {e}")
    text(200, "{n}")
}

fn answer(db: Db, r: Request) -> int fails SqlError {
    if r.path == "/block" {
        return block(db)?
    }
    pid(db)?
}

fn main() {
    url = read_text("url.txt") catch _e => panic("no url")
    db = connect(Secret(value: url.trim())URL_ARGS) catch e => panic("{e}")
    before = pid(db) catch e => panic("{e}")
    w = listen_workers("127.0.0.1", PORT, workers: 2) catch e => panic("{e}")
    serve_workers_on(w, () => r => reply(db, r)) catch e => panic("{e}")
    after = pid(db) catch e => panic("{e}")
    print("the same session: {before == after}")
}
"#;

fn ask(port: u16, path: &str) -> String {
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return String::new() };
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out.split_once("\r\n\r\n").map_or(String::new(), |(_, body)| body.trim().to_string())
}

#[test]
fn a_connection_belongs_to_the_process_that_opened_it() {
    let s = server();
    for (name, url, args) in [("socket", s.socket("admin"), ", insecure_local: true"), ("tls", s.tls("scram", "ca.crt", ""), "")] {
        let dir = std::env::temp_dir().join(format!("fastc-postgres-forked-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        std::fs::write(dir.join("fastc.toml"), MANIFEST).unwrap();
        std::fs::write(dir.join("app.fc"), APP.replace("URL_ARGS", args).replace("PORT", &port.to_string())).unwrap();
        std::fs::write(dir.join("url.txt"), url).unwrap();
        run_ok(Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).env_remove("FASTC_STRICT").args(["build", "app.fc", "-o", "app", "--debug"]));
        let child = Command::new(dir.join("app")).current_dir(&dir).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let begun = Instant::now();
        while ask(port, "/").is_empty() {
            assert!(begun.elapsed() < Duration::from_secs(20), "the server didn't start");
            std::thread::sleep(Duration::from_millis(20));
        }
        for path in ["/", "/block", "/", "/block", "/", "/"] {
            let out = ask(port, path);
            assert!(out.starts_with("failed Engine(code: \"08006\"") && out.contains("open it in each worker's setup"), "{name} {path}: {out}");
        }
        run_ok(Command::new("kill").arg("-TERM").arg(child.id().to_string()));
        let out = child.wait_with_output().unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(text.contains("the same session: true"), "{name}: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
