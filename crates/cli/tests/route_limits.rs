//! Route tables at their limits: the clash check follows a table until a
//! bounded amount of work, so a table built by mounting the same table
//! many times, or mounted under a very long prefix, is refused with one
//! error instead of taking without end, and a large table within the
//! limits is still checked and served.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("fastc-route-limits-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn fastc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).args(args).current_dir(dir).env("FASTC_CACHE", dir.join("cache")).output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

const HEAD: &str = "import std.http.{get, handle, text, problem, Request, Response, Route}\n\ntype Db(n: int)\ntype Missing(id: int)\n\nfn health(db: Db) -> Response = text(200, \"ok\")\n\nfn base() -> [Route[Db, Missing]] = [get(\"/h\", health)]\nfn pair() -> [Route[Db, Missing]] = [get(\"/h\", health), get(\"/k\", health)]\n\n";

/// A program whose table doubles `levels` times: 2^levels routes.
fn doubled(levels: usize, path: &str) -> String {
    let mut src = format!("{HEAD}fn main() {{\n    t0 = base()\n");
    for i in 1..=levels {
        src += &format!("    t{i} = [t{p}.mount(\"/a\"), t{p}.mount(\"/b\")].flatten()\n", p = i - 1);
    }
    src += &format!("    r = Request(method: \"GET\", path: \"{path}\", query: \"\", headers: [], body: [])\n    print(handle(t{levels}, Db(n: 1), e => problem(404, \"no {{e.id}}\"), r).status)\n}}\n");
    src
}

#[test]
fn a_large_table_within_the_limits_is_checked_and_served() {
    let d = dir("within");
    std::fs::write(d.0.join("app.fc"), doubled(10, &format!("{}/h", "/b".repeat(10)))).unwrap();
    let out = fastc(&d.0, &["run", "app.fc"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "200\n");
}

#[test]
fn a_table_doubled_many_times_is_refused_quickly() {
    let d = dir("doubled");
    std::fs::write(d.0.join("app.fc"), doubled(40, "/h")).unwrap();
    let start = Instant::now();
    let out = fastc(&d.0, &["check", "app.fc"]);
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let all = text(&out);
    assert_eq!(all.matches("too large to check for clashes").count(), 1, "{all}");
    assert!(all.contains("app.fc:8:"), "points at the route: {all}");
}

#[test]
fn a_long_prefix_mounted_many_times_is_refused_quickly() {
    let d = dir("prefix");
    let mut src = format!("{HEAD}const P = \"{}\"\n\nfn main() {{\n    t0 = pair()\n    t = [\n", "/p".repeat(20_000));
    for _ in 0..40 {
        src += "        t0.mount(P),\n";
    }
    src += "    ].flatten()\n    r = Request(method: \"GET\", path: \"/h\", query: \"\", headers: [], body: [])\n    print(handle(t, Db(n: 1), e => problem(404, \"no {e.id}\"), r).status)\n}\n";
    std::fs::write(d.0.join("app.fc"), src).unwrap();
    let start = Instant::now();
    let out = fastc(&d.0, &["check", "app.fc"]);
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(text(&out).matches("too large to check for clashes").count(), 1, "{}", text(&out));
}

#[test]
fn many_tables_each_near_the_limit_are_refused_quickly() {
    let d = dir("many");
    std::fs::write(d.0.join("app.fc"), doubled(400, "/h")).unwrap();
    let start = Instant::now();
    let out = fastc(&d.0, &["check", "app.fc"]);
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert_eq!(text(&out).matches("too large to check for clashes").count(), 1, "{}", text(&out));
}

#[test]
fn many_routes_routed_twice_are_reported_once_each_and_counted() {
    let d = dir("twice");
    let mut src = format!("{HEAD}fn many() -> [Route[Db, Missing]] = [\n");
    for _ in 0..4000 {
        src += "    get(\"/x\", health),\n";
    }
    src += "]\n\nfn main() {\n    print(many().count())\n}\n";
    std::fs::write(d.0.join("app.fc"), src).unwrap();
    let start = Instant::now();
    let out = fastc(&d.0, &["check", "app.fc"]);
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let all = text(&out);
    assert!(all.contains("`GET /x` is routed twice"), "{all}");
    assert!(all.contains("the first is at app.fc:12"), "each against the first: {all}");
}

#[test]
fn a_large_table_mounted_by_many_functions_is_checked_promptly() {
    let d = dir("mounted");
    let mut src = format!("{HEAD}fn big() -> [Route[Db, Missing]] = [\n");
    for i in 0..3000 {
        src += &format!("    get(\"/r{i}/s\", health),\n");
    }
    src += "]\n\n";
    for k in 0..40 {
        src += &format!("fn m{k}() -> [Route[Db, Missing]] = big().mount(\"/m{k}\")\n");
    }
    src += "\nfn main() {\n    print(m39().count())\n}\n";
    std::fs::write(d.0.join("app.fc"), src).unwrap();
    let start = Instant::now();
    let out = fastc(&d.0, &["check", "app.fc"]);
    assert!(start.elapsed() < Duration::from_secs(30), "took {:?}", start.elapsed());
    assert!(out.status.success(), "{}", text(&out));
}
