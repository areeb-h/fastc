//! What a std.sqlite connection had open belongs to the process that opened
//! it: a worker forked meanwhile refuses that connection and leaves it as it
//! was. One with nothing open works in the workers.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const APP: &str = r#"import std.http.{text, listen_workers, serve_workers_on, Request, Response}
import std.sqlite.{Db, open}
import std.sql.{SqlError}

type Row(n: int)

fn add(db: Db) -> int fails SqlError {
    transaction db as tx {
        tx.run(sql { INSERT INTO t VALUES (100) })?
    }
    db.run(sql { INSERT INTO t VALUES (100) })?
}

fn reply(db: Db) -> Response {
    n = add(db) catch e => return text(200, "failed {e}")
    text(200, "added {n}")
}

fn served(db: Db) {
    w = listen_workers("127.0.0.1", PORT, workers: 2) catch e => panic("{e}")
    serve_workers_on(w, () => r => reply(db)) catch e => panic("{e}")
}

fn in_block(db: Db, again: Db) fails SqlError {
    transaction db as tx {
        tx.run(sql { INSERT INTO t VALUES (1) })?
        served(again)
        tx.run(sql { INSERT INTO t VALUES (2) })?
    }
}

fn by_hand(db: Db) fails SqlError {
    db.exec("BEGIN IMMEDIATE; INSERT INTO t VALUES (1)")?
    served(db)
    db.exec("INSERT INTO t VALUES (2); COMMIT")?
}

fn in_rows(db: Db) fails SqlError {
    db.exec("INSERT INTO t VALUES (1), (2)")?
    mut seen = 0
    for r in db.rows[Row](sql { SELECT n FROM t ORDER BY n })? {
        if r.n == 1 {
            served(db)
        }
        seen += r.n
    }
    print("read {seen}")
}

fn plain(db: Db) fails SqlError {
    db.exec("INSERT INTO t VALUES (1), (2)")?
    served(db)
}

fn exclusive(db: Db) fails SqlError {
    db.exec("PRAGMA locking_mode = EXCLUSIVE; INSERT INTO t VALUES (1), (2)")?
    served(db)
}

fn work() fails SqlError {
    db = open("app.db")?
    db.exec("PRAGMA journal_mode = JOURNAL; CREATE TABLE t (n INTEGER)")?
    MODE
    small: int = db.one(sql { SELECT count(*) FROM t WHERE n < 100 })?
    added: int = db.one(sql { SELECT count(*) FROM t WHERE n = 100 })?
    print("kept {small} and {added}")
}

fn main() {
    work() catch e => panic("{e}")
}
"#;

fn ask(port: u16) -> String {
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return String::new() };
    s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out.split_once("\r\n\r\n").map_or(String::new(), |(_, body)| body.trim().to_string())
}

#[test]
fn a_worker_refuses_what_its_parent_had_open() {
    for journal in ["WAL", "DELETE"] {
        for (mode, call) in [("block", "in_block(db, db)?"), ("hand", "by_hand(db)?"), ("rows", "in_rows(db)?"), ("exclusive", "exclusive(db)?"), ("plain", "plain(db)?")] {
            let dir = std::env::temp_dir().join(format!("fastc-sqlite-forked-{mode}-{journal}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            std::fs::write(dir.join("app.fc"), APP.replace("PORT", &port.to_string()).replace("MODE", call).replace("JOURNAL", journal)).unwrap();
            let built = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).env_remove("FASTC_STRICT").args(["build", "app.fc", "-o", "app", "--debug"]).output().unwrap();
            assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
            let child = Command::new(dir.join("app")).current_dir(&dir).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            let begun = Instant::now();
            while TcpStream::connect(("127.0.0.1", port)).is_err() {
                assert!(begun.elapsed() < Duration::from_secs(20), "the server didn't start");
                std::thread::sleep(Duration::from_millis(20));
            }
            for _ in 0..6 {
                let out = ask(port);
                if mode == "plain" {
                    assert!(out.starts_with("added"), "{mode} {journal}: {out}");
                } else {
                    assert!(out.starts_with("failed InTransaction") && out.contains("open the database in each worker's setup"), "{mode} {journal}: {out}");
                }
            }
            assert!(Command::new("kill").arg("-TERM").arg(child.id().to_string()).status().unwrap().success());
            let out = child.wait_with_output().unwrap();
            let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            let kept = if mode == "plain" { "kept 2 and 12" } else { "kept 2 and 0" };
            assert!(text.contains(kept), "{mode} {journal}: {text}");
            assert!(mode != "rows" || text.contains("read 3"), "{journal}: {text}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
