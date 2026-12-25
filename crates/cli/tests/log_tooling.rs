//! ADR 0063 slice 4: `fastc build --log`, the `[log]` table of
//! `fastc.toml` and its precedence, and `fastc docs --logs` with
//! `--check-index`, none of which runs the program to learn its events.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const APP: &str = r#"import std.log

fn main() {
    n = 3
    log.debug("detail {n}")
    log.info("started {n}", event: "app.started")
    log.warn("odd {n}")
    log.error("bad {n}")
}
"#;

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT").current_dir(dir).args(args).output().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fastc-log-tooling-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The levels of the lines `bin` writes, with `env` set.
fn levels(bin: &Path, env: &[(&str, &str)]) -> Vec<String> {
    let mut cmd = Command::new(bin);
    cmd.env_remove("FASTC_LOG").env_remove("FASTC_LOG_FORMAT");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stderr).lines().map(|l| {
        if l.starts_with('{') {
            l.split(r#""level":""#).nth(1).unwrap().split('"').next().unwrap().to_string()
        } else {
            l.split_whitespace().nth(1).unwrap().to_lowercase()
        }
    }).collect()
}

#[test]
fn build_log_leaves_calls_out_after_checking_them() {
    let dir = scratch("build");
    std::fs::write(dir.join("app.fc"), APP).unwrap();
    assert!(fastc(&dir, &["build", "--log", "warn", "app.fc", "-o", "warn"]).status.success());
    assert_eq!(levels(&dir.join("warn"), &[("FASTC_LOG", "debug"), ("FASTC_LOG_FORMAT", "json")]), ["warn", "error"],
        "FASTC_LOG can't bring back a call the build left out");
    assert!(fastc(&dir, &["build", "--log", "off", "app.fc", "-o", "off"]).status.success());
    assert!(levels(&dir.join("off"), &[("FASTC_LOG", "debug")]).is_empty());

    let bad = fastc(&dir, &["build", "--log", "loud", "app.fc"]);
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&bad.stderr), "error: `--log loud` isn't a level: write debug, info, warn, error, off\n");

    std::fs::write(dir.join("leak.fc"), "import std.log\nimport std.secret.{Secret}\n\nfn main() {\n    token = Secret(value: \"abc\")\n    log.debug(\"token {token}\")\n}\n").unwrap();
    let leak = fastc(&dir, &["build", "--log", "off", "leak.fc"]);
    assert!(String::from_utf8_lossy(&leak.stderr).contains("error: Secret[str] isn't written in logs"), "a call left out is still checked");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_log_table_sets_defaults_the_environment_overrides() {
    let dir = scratch("table");
    std::fs::write(dir.join("main.fc"), APP).unwrap();
    std::fs::write(dir.join("fastc.toml"), "[package]\nname = \"app\"\n\n[log]\nlevel = \"error,main=warn\"\nformat = \"json\"\n").unwrap();
    assert!(fastc(&dir, &["build", "-o", "app"]).status.success());
    let bin = dir.join("app");
    assert_eq!(levels(&bin, &[]), ["warn", "error"], "fastc.toml's level and format are the program's defaults");
    assert_eq!(levels(&bin, &[("FASTC_LOG", "debug")]), ["debug", "info", "warn", "error"], "FASTC_LOG overrides fastc.toml");

    std::fs::write(dir.join("fastc.toml"), "[package]\nname = \"app\"\n\n[log]\nformat = \"json\"\nremove_below = \"error\"\n").unwrap();
    assert!(fastc(&dir, &["build", "-o", "app"]).status.success());
    assert_eq!(levels(&bin, &[("FASTC_LOG", "debug")]), ["error"], "remove_below leaves calls out");
    assert!(fastc(&dir, &["build", "--log", "debug", "-o", "app"]).status.success());
    assert_eq!(levels(&bin, &[("FASTC_LOG", "debug")]), ["debug", "info", "warn", "error"], "--log overrides remove_below");

    std::fs::write(dir.join("fastc.toml"), "[package]\nname = \"app\"\n\n[log]\nbuffer = 100\n").unwrap();
    let bad = fastc(&dir, &["build", "-o", "app"]);
    assert_eq!(bad.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&bad.stderr), "error: fastc.toml:5: `buffer` must hold the largest event, 8192 bytes\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn docs_logs_lists_every_event_without_running() {
    let dir = scratch("docs");
    std::fs::write(dir.join("app.fc"), "import std.log\n\nfn main() {\n    id = 4\n    log.info(\"loaded {id}\", event: \"account.loaded\")\n    log.warn(\"slow\")\n}\n").unwrap();
    let out = fastc(&dir, &["docs", "--logs", "app.fc"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), concat!(
        r#"{"format":"fastc.log-catalog/1","events":["#,
        r#"{"event":"account.loaded","module":"app","level":"info","at":"app.fc:5","template":"loaded {id}","fields":[{"key":"id","type":"int","json":"integer"}]},"#,
        r#"{"event":"slow","module":"app","level":"warn","at":"app.fc:6","template":"slow","fields":[]}],"#,
        r#""runtime_events":[{"event":"panic","module":"std.log","level":"error","when":"a panic while `serve(routes, …)` answers a request: the panic's module, site and message, with the request's context"},"#,
        r#"{"event":"log.dropped","module":"std.log","level":"warn","when":"at exit, when lines were dropped after the last one written: the count, as `dropped`"}]}"#,
        "\n"));

    let index = fastc(&dir, &["docs", "--logs", "--check-index", "app.fc"]);
    assert!(index.status.success());
    assert_eq!(String::from_utf8_lossy(&index.stdout), "each of the 1 field keys in 2 events is written as one JSON kind\n");

    std::fs::write(dir.join("clash.fc"), "import std.log\n\nfn loaded(id: int) {\n    log.info(\"loaded {id}\", event: \"account.loaded\")\n}\n\n\
        fn made(id: str) {\n    log.info(\"made {id}\", event: \"session.created\")\n}\n\nfn main() {\n    loaded(4)\n    made(\"s\")\n}\n").unwrap();
    let clash = fastc(&dir, &["docs", "--logs", "--check-index", "clash.fc"]);
    assert_eq!(clash.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&clash.stdout),
        "`id` is written as integer in `account.loaded` at clash.fc:4 (int); and as string in `session.created` at clash.fc:8 (str)\n");

    std::fs::write(dir.join("plain.fc"), "fn main() {\n    print(1)\n}\n").unwrap();
    let plain = fastc(&dir, &["docs", "--logs", "plain.fc"]);
    assert_eq!(plain.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&plain.stderr).starts_with("error: `plain.fc` imports nothing, so it writes no logs"));
    let c = fastc(&dir, &["explain-c", "plain.fc"]);
    assert!(!String::from_utf8_lossy(&c.stdout).contains("fastc_log"), "a program without std.log carries none of it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_table_preserves_fastc_prelude_for_par_and_linked_std_modules() {
    let dir = scratch("log-par-sqlite");
    std::fs::write(dir.join("fastc.toml"), "[package]\nname = \"app\"\n\n[log]\nlevel = \"info\"\nformat = \"json\"\n").unwrap();
    std::fs::write(
        dir.join("main.fc"),
        "import std.log\nimport std.par\nimport std.sqlite.{open, one}\nimport std.sql.{SqlError}\n\n\
         fn main() fails SqlError {\n    db = open(\":memory:\")?\n    n: int = one(db, sql { SELECT 40 })?\n    \
         s = par.sum([n, 2], threads: 2)\n    log.info(\"sum {s}\", event: \"app.sum\")\n    print(s)\n}\n",
    ).unwrap();
    let built = fastc(&dir, &["build", "-o", "app"]);
    assert!(built.status.success(), "build failed with [log] + std.par + std.sqlite:\n{}", String::from_utf8_lossy(&built.stderr));
    let out = Command::new(dir.join("app")).env("FASTC_PAR_CUTOFF", "0").output().unwrap();
    assert!(out.status.success(), "run failed: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "42\n");
    assert!(String::from_utf8_lossy(&out.stderr).contains("\"event\":\"app.sum\""));
    let _ = std::fs::remove_dir_all(&dir);
}

