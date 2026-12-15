//! ADR 0100 U1: std.uuid's `Uuid`, `v4`, `v7`, reading and writing text
//! and bytes, ordering, JSON and logs, in programs built by fastc, and the
//! v7 state driven with a clock the test sets (tests/uuid/v7_state.c).
use std::{fs, path::PathBuf, process::Command};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn temp(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("fastc-uuid-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

/// The program's standard output and error, after it ran successfully.
fn run(name: &str, source: &str) -> (String, String) {
    let dir = temp(name);
    let src = dir.0.join(format!("{name}.fc"));
    fs::write(&src, source).unwrap();
    let exe = dir.0.join(name);
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("build").arg(&src).arg("-o").arg(&exe)
        .env("FASTC_CACHE", dir.0.join("cache")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(&exe).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    (String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

/// `fastc check`'s errors for a program that must be refused.
fn refused(name: &str, source: &str) -> String {
    let dir = temp(name);
    let src = dir.0.join(format!("{name}.fc"));
    fs::write(&src, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("check").arg(&src).output().unwrap();
    assert!(!out.status.success(), "{name} was accepted");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn rfc_9562_examples_read_and_write_exactly() {
    let (out, _) = run("examples", r#"import std.uuid.{Uuid, UuidError, parse, parse_urn, parse_hex, from_bytes}

fn describe(u: Uuid) {
    print("{u} {u.version()} {u.variant()} {u.bytes()}")
}

fn main() fails UuidError {
    v4 = parse("919108f7-52d1-4320-9bac-f847db4148a8")?
    v7 = parse("017f22e2-79b0-7cc3-98c4-dc0c0c07398f")?
    describe(v4)
    describe(v7)
    print(parse("017F22E2-79B0-7CC3-98C4-DC0C0C07398F")? == v7)
    print(v7.urn(), v7.hex(), v7.to_str() == "{v7}")
    print(parse_urn("URN:UUID:017f22e2-79b0-7cc3-98c4-dc0c0c07398f")? == v7, parse_hex("017F22E279B07CC398C4DC0C0C07398F")? == v7)
    print(from_bytes(v7.bytes())? == v7, v7 < v4, v4 > v7, v4 != v7)
}
"#);
    assert_eq!(out, "919108f7-52d1-4320-9bac-f847db4148a8 4 Rfc9562 [145, 145, 8, 247, 82, 209, 67, 32, 155, 172, 248, 71, 219, 65, 72, 168]\n\
        017f22e2-79b0-7cc3-98c4-dc0c0c07398f 7 Rfc9562 [1, 127, 34, 226, 121, 176, 124, 195, 152, 196, 220, 12, 12, 7, 57, 143]\n\
        true\n\
        urn:uuid:017f22e2-79b0-7cc3-98c4-dc0c0c07398f 017f22e279b07cc398c4dc0c0c07398f true\n\
        true true\n\
        true true true true\n");
}

#[test]
fn special_values_variants_and_generated_versions() {
    let (out, _) = run("versions", r#"import std.uuid.{Uuid, UuidError, nil, max, v4, v7, parse, Variant}

fn main() fails UuidError {
    print(nil(), nil().is_nil(), nil().is_max(), nil().variant())
    print(max(), max().is_max(), max().variant())
    print(parse("00000000-0000-0000-c000-000000000000")?.variant(), parse("00000000-0000-0000-e000-000000000000")?.variant())
    mut fours = 0
    mut sevens = 0
    for _ in 0..1000 {
        a = v4()
        b = v7()
        if a.version() == 4 and a.variant() == Rfc9562 { fours += 1 }
        if b.version() == 7 and b.variant() == Rfc9562 { sevens += 1 }
    }
    print(fours, sevens, v4() != v4())
}
"#);
    assert_eq!(out, "00000000-0000-0000-0000-000000000000 true false Ncs\n\
        ffffffff-ffff-ffff-ffff-ffffffffffff true Future\n\
        Microsoft Future\n\
        1000 1000 true\n");
}

#[test]
fn ten_million_v7_strictly_increase_in_one_process() {
    let (out, _) = run("increasing", r#"import std.uuid.{v7}

fn main() {
    mut last = v7()
    mut wrong = 0
    for _ in 0..10000000 {
        next = v7()
        if not (next > last) { wrong += 1 }
        last = next
    }
    print(wrong)
}
"#);
    assert_eq!(out, "0\n");
}

#[test]
fn v7_state_survives_a_clock_set_back_a_full_counter_and_fork() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = temp("state");
    let exe = dir.0.join("v7_state");
    let mut cc = Command::new(std::env::var("CC").unwrap_or_else(|_| "cc".into()));
    cc.args(["-O2", "-std=gnu11", "-Wall", "-Werror", "-I"]).arg(root.join("runtime/include"))
        .arg(root.join("crates/cli/tests/uuid/v7_state.c"));
    for f in fs::read_dir(root.join("runtime/src")).unwrap() {
        let p = f.unwrap().path();
        if p.extension().is_some_and(|e| e == "c") {
            cc.arg(p);
        }
    }
    let out = cc.args(["-lm", "-lpthread", "-o"]).arg(&exe).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(&exe).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "ok\n");
}

#[test]
fn each_form_parse_refuses_says_how_to_read_it() {
    let (out, _) = run("refusals", r#"import std.uuid.{Uuid, UuidError, parse, parse_urn, parse_hex, from_bytes, message}

fn error(text: str, read: fn(str) -> Uuid fails UuidError) -> str {
    u = read(text) catch e {
        return "{e}"
    }
    "{u}"
}

fn show(text: str) {
    u = parse(text) catch e {
        print(message(e))
        return
    }
    print(u)
}

fn main() {
    show("{{017f22e2-79b0-7cc3-98c4-dc0c0c07398f}}")
    show("urn:uuid:017f22e2-79b0-7cc3-98c4-dc0c0c07398f")
    show("017f22e279b07cc398c4dc0c0c07398f")
    show("017f22e2-79b0-7cc3-98c4-dc0c0c07398")
    show("017f22e2-79b0-7cc3-98c4-dc0c0c07398g")
    show("017f22e2_79b0-7cc3-98c4-dc0c0c07398f")
    show("017f22e2-79b0-7cc3-98c4-dc0c0c07398é")
    print(error("", parse))
    print(error("uri:uuid:017f22e2-79b0-7cc3-98c4-dc0c0c07398f", parse_urn))
    print(error("017f22e2-79b0-7cc3-98c4-dc0c0c07", parse_hex))
    print(error("abc", t => from_bytes(t.bytes())?))
}
"#);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "this UUID is in braces, which `parse` doesn't read: take them off with `text[1..37]`");
    assert_eq!(lines[1], "this is a UUID's URN, which `parse` doesn't read: read it with `parse_urn`");
    assert_eq!(lines[2], "this UUID has no hyphens, which `parse` doesn't read: read it with `parse_hex`");
    assert_eq!(lines[3], "a UUID is 36 characters, `8-4-4-4-12` hexadecimal digits, not 35");
    assert!(lines[4].starts_with("the character at byte 35 isn't where a UUID has it"), "{}", lines[4]);
    assert!(lines[5].starts_with("the character at byte 8 isn't where a UUID has it"), "{}", lines[5]);
    assert_eq!(lines[6], "a UUID is 36 characters, `8-4-4-4-12` hexadecimal digits, not 37");
    assert_eq!(&lines[7..], ["Length(found: 0)", "Form(message: \"a UUID's URN starts with `urn:uuid:`\")", "Character(at: 8)", "Length(found: 3)"]);
}

#[test]
fn json_writes_canonical_text_and_reads_only_it() {
    let (out, _) = run("json", r#"import std.uuid.{Uuid, UuidError, parse, nil}
import std.json.{encode, decode, JsonError}

type Order(id: Uuid, parent: Uuid?, lines: [Uuid], total: int)

fn nil_order() -> Order = Order(id: nil(), parent: none, lines: [], total: 0)

fn read(text: str) {
    o = decode[Order](text) catch e {
        print("refused: {e}")
        return
    }
    print(o)
}

fn main() fails UuidError {
    id = parse("017f22e2-79b0-7cc3-98c4-dc0c0c07398f")?
    o = Order(id: id, parent: none, lines: [nil(), id], total: 3)
    text = encode(o)
    print(text)
    back = decode[Order](text) catch _ => nil_order()
    print(back == o)
    read("{{\"id\":\"017F22E2-79B0-7CC3-98C4-DC0C0C07398F\",\"parent\":null,\"lines\":[],\"total\":1}}")
    read("{{\"id\":\"017f22e279b07cc398c4dc0c0c07398f\",\"parent\":null,\"lines\":[],\"total\":1}}")
    read("{{\"id\":\"{{017f22e2-79b0-7cc3-98c4-dc0c0c07398f}}\",\"parent\":null,\"lines\":[],\"total\":1}}")
    read("{{\"id\":7,\"parent\":null,\"lines\":[],\"total\":1}}")
    read("{{\"id\":\"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\",\"parent\":null,\"lines\":[\"x\"],\"total\":1}}")
    print(encode(id), encode([id]))
}
"#);
    assert_eq!(out, "{\"id\":\"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\",\"parent\":null,\"lines\":[\"00000000-0000-0000-0000-000000000000\",\"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\"],\"total\":3}\n\
        true\n\
        Order(id: 017f22e2-79b0-7cc3-98c4-dc0c0c07398f, parent: none, lines: [], total: 1)\n\
        refused: JsonError(at: 6, message: \"expected a UUID, `8-4-4-4-12` hexadecimal digits\", field: \"\")\n\
        refused: JsonError(at: 6, message: \"expected a UUID, `8-4-4-4-12` hexadecimal digits\", field: \"\")\n\
        refused: JsonError(at: 6, message: \"expected a string\", field: \"\")\n\
        refused: JsonError(at: 68, message: \"expected a UUID, `8-4-4-4-12` hexadecimal digits\", field: \"\")\n\
        \"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\" [\"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\"]\n");
}

#[test]
fn shown_logged_sorted_and_hashed_by_value() {
    let (out, err) = run("shown", r#"import std.uuid.{Uuid, UuidError, parse, nil, max}
import std.log

fn main() fails UuidError {
    a = parse("017f22e2-79b0-7cc3-98c4-dc0c0c07398f")?
    b = parse("017f22e2-79b0-7cc4-0000-000000000000")?
    print("[{a:>38}]")
    print([max(), b, nil(), a].sort_by(it))
    print((a, 2) < (a, 3), [(b, "b"), (a, "a")].sort_by(it.0)[0].1)
    names = {a: "first", b: "second"}
    print(names[parse("017F22E2-79B0-7CC3-98C4-DC0C0C07398F")?])
    log.info("made {a}", event: "order.made")
}
"#);
    assert_eq!(out, "[  017f22e2-79b0-7cc3-98c4-dc0c0c07398f]\n\
        [00000000-0000-0000-0000-000000000000, 017f22e2-79b0-7cc3-98c4-dc0c0c07398f, 017f22e2-79b0-7cc4-0000-000000000000, ffffffff-ffff-ffff-ffff-ffffffffffff]\n\
        true a\n\
        first\n");
    assert!(err.contains("\"msg\":\"made 017f22e2-79b0-7cc3-98c4-dc0c0c07398f\""), "{err}");
    assert!(err.contains("\"fields\":{\"a\":\"017f22e2-79b0-7cc3-98c4-dc0c0c07398f\"}"), "{err}");
}

#[test]
fn its_halves_are_neither_read_nor_built_outside_std_uuid() {
    let err = refused("opaque", "import std.uuid.{Uuid, v7}\n\nfn main() {\n    a = v7()\n    print(a.hi)\n    b = Uuid(hi: 1, lo: 2)\n    print(b)\n}\n");
    assert!(err.contains("Uuid is opaque, so its fields are read only in its own module"), "{err}");
    assert!(err.contains("Uuid is sealed, so `Uuid(…)` is written only in its own module"), "{err}");
}

#[test]
fn openapi_describes_it_as_canonical_text() {
    let dir = temp("openapi");
    let src = dir.0.join("api.fc");
    fs::write(&src, r#"import std.uuid.{Uuid, v7}
import std.http.{Request, Response, Route, get, serve}

type Item(id: Uuid, name: str)
type Oops(why: str)

fn show(_s: int, _r: Request) -> Item fails Oops = Item(id: v7(), name: "x")
fn routes() -> [Route[int, Oops]] = [get("/item", show)]
fn respond(_e: Oops) -> Response = Response(status: 500)

fn main() {
    serve(routes: routes(), state: () => 1, errors: respond, port: 8080) catch e => print(e)
}
"#).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).args(["docs", "--openapi"]).arg(&src).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(r#""id":{"type":"string","pattern":"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"}"#), "{text}");
}
