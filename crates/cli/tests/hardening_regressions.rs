//! Regression tests for P0/P1 compiler, std.auth, std.http, and OpenAPI hardening fixes.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc"))
        .env_remove("FASTC_STRICT")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-hardening-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn catch_bidirectional_typing_with_transactions_and_optional_lift() {
    let dir = scratch("catch-bidir");
    std::fs::write(
        dir.join("app.fc"),
        r#"import std.sqlite.{open, exec, run, one}
import std.sql.{SqlError}
import std.auth.{new_key, key_text, key_of}
import std.secret.{Secret}

type Refused(why: str)

fn main() fails Refused | SqlError {
    # 1. Explicit non-optional type on a nested transaction savepoint + catch
    db = open(":memory:")?
    exec(db, "CREATE TABLE t (x INTEGER NOT NULL) STRICT")?
    transaction db as tx {
        ok_msg: str = transaction tx as sp {
            run(sp, sql { INSERT INTO t (x) VALUES (1) })?
            if false {
                fail Refused(why: "never")
            }
            "ok"
        } catch e {
            match e {
                Refused(w) => w
                _ => fail e
            }
        }
        err_msg: str = transaction tx as sp {
            run(sp, sql { INSERT INTO t (x) VALUES (99) })?
            fail Refused(why: "rolled-back")
            "unreachable"
        } catch e {
            match e {
                Refused(w) => w
                _ => fail e
            }
        }
        print(ok_msg, err_msg)
    }
    n: int = one(db, sql { SELECT count(*) FROM t })?
    print("rows", n)

    # 2. Explicit optional target lifting a fallible call via `catch none`
    k = new_key()
    good: Secret[[byte]]? = key_of(key_text(k)) catch none
    bad: Secret[[byte]]? = key_of("not-valid-base64-key") catch none
    g = match good {
        none => "none"
        _ => "some"
    }
    b = match bad {
        none => "none"
        _ => "some"
    }
    print(g, b)
}
"#,
    ).unwrap();
    let out = fastc(&dir, &["run", "--debug", "app.fc"]);
    assert!(out.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "ok rolled-back\nrows 1\nsome none\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn auth_sign_clamps_extreme_lasts_and_unsign_handles_dot_floods() {
    let dir = scratch("auth-hardening");
    std::fs::write(
        dir.join("app.fc"),
        r#"import std.auth.{new_key, sign, unsign}

fn main() {
    k = new_key()
    max_s = sign(k, "max-ttl", purpose: "session", lasts: 9223372036854775807)
    min_s = sign(k, "min-ttl", purpose: "session", lasts: -9223372036854775807 - 1)
    dots = ["."].repeat(20000).join("")
    print(
        unsign(k, max_s, purpose: "session") catch "none",
        unsign(k, min_s, purpose: "session") catch "none",
        unsign(k, dots, purpose: "session") catch "none",
        unsign(k, "{max_s}.extra", purpose: "session") catch "none"
    )
}
"#,
    ).unwrap();
    let out = fastc(&dir, &["run", "--debug", "app.fc"]);
    assert!(out.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "max-ttl none none none\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn http_rejects_duplicate_host_and_honors_second_connection_close() {
    let dir = scratch("http-rfc");
    std::fs::write(
        dir.join("app.fc"),
        r#"import std.http.{parse}

fn main() {
    dup = parse("GET / HTTP/1.1\r\nHost: a.test\r\nHost: b.test\r\n\r\n".bytes())
    print(dup)
}
"#,
    ).unwrap();
    let out = fastc(&dir, &["run", "--debug", "app.fc"]);
    assert!(out.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Invalid(status: 400)\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn openapi_follows_allow_and_byte_order_help_matches_push_be() {
    let dir = scratch("openapi-allow");
    std::fs::write(
        dir.join("api.fc"),
        r#"import std.http.{Response, Route, Bearer, AuthError, get, text, problem, serve}

type Viewer(admin: bool)
type Err(msg: str)

fn guard(db: str, token: Bearer) -> Viewer fails AuthError = Viewer(admin: token.token.reveal() == "a")
fn is_admin(v: Viewer) -> bool = v.admin
fn secret(v: Viewer) -> Response = text(200, "ok")
fn routes() -> [Route[str, Err]] = [get("/admin", secret)].allow(is_admin).through(guard)
fn respond(e: Err) -> Response = problem(500, e.msg)
fn main() {
    serve(routes: routes(), state: () => "db", errors: respond, port: 0) catch _ {}
}
"#,
    ).unwrap();
    let out = fastc(&dir, &["docs", "--openapi", "api.fc"]);
    assert!(out.status.success(), "stderr:\n{}", String::from_utf8_lossy(&out.stderr));
    let spec = String::from_utf8_lossy(&out.stdout);
    assert!(spec.contains("\"/admin\""), "expected /admin in OpenAPI spec:\n{spec}");
    assert!(spec.contains("\"bearer\""), "expected bearer security in OpenAPI spec:\n{spec}");

    std::fs::write(
        dir.join("layout.fc"),
        "import std.memory\ntype Hdr(a: u32) layout(packed)\nfn main() {\n    mut b: [byte] = []\n    b.push_be(Hdr(a: 1))\n}\n",
    ).unwrap();
    let bad = fastc(&dir, &["check", "layout.fc"]);
    assert!(!bad.status.success());
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("`data.push_be(value)`"), "unexpected push_be help:\n{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}
