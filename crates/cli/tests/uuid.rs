//! ADR 0100 U1 to U3: std.uuid's `Uuid`, every version, reading and
//! writing text and bytes, ordering, JSON and logs, in programs built by
//! fastc, and the v7, v1 and v6 state driven with a clock the test sets,
//! with MD5 and SHA-1's vectors (tests/uuid/v7_state.c), and string literals read
//! when compiling.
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
fn rfc_9562_appendix_values_of_every_version_exactly() {
    let (out, _) = run("appendix", r#"import std.uuid.{Uuid, UuidError, v3, v5, v8, v3_bytes, v5_bytes, time_v1, time_v6, dns, url, oid, x500, parse}
import std.crypto.{sha256}

fn main() fails UuidError {
    # Appendix A.1 and A.5: Tuesday, February 22, 2022 2:22:22 PM GMT-05:00,
    # in 100 ns intervals since 1970, with the example's clock sequence and node.
    t = 16455577420000000
    a1 = time_v1(t, clock_seq: 0x33c8, node: 0x9f6bdeced846)?
    a5 = time_v6(t, clock_seq: 0x33c8, node: 0x9f6bdeced846)?
    print(a1, a1.version(), a1.time_ms())
    print(a5, a5.version(), a5.time_ms())
    # A.2 and A.4: the DNS namespace and www.example.com.
    print(v3(dns(), "www.example.com"), v3_bytes(dns(), "www.example.com".bytes()) == v3(dns(), "www.example.com"))
    print(v5(dns(), "www.example.com"), v5_bytes(dns(), "www.example.com".bytes()) == v5(dns(), "www.example.com"))
    # B.1: v8's bits are the program's; B.2: SHA-256 of the namespace and
    # name, the first 16 bytes, as v8.
    b1 = parse("2489e9ad-2ee2-8e00-8ec9-32d5f69181c0")?
    print(v8(b1.bytes())?, v8([0xff.to(byte)].repeat(16))?)
    mut named = dns().bytes()
    named.append("www.example.com".bytes())
    print(v8(sha256(named).take(16))?)
    print(dns(), url(), oid(), x500())
}
"#);
    assert_eq!(out, "c232ab00-9414-11ec-b3c8-9f6bdeced846 1 1645557742000\n\
        1ec9414c-232a-6b00-b3c8-9f6bdeced846 6 1645557742000\n\
        5df41881-3aed-3515-88a7-2f4a814cf09e true\n\
        2ed6657d-e927-568b-95e1-2665a8aea6a2 true\n\
        2489e9ad-2ee2-8e00-8ec9-32d5f69181c0 ffffffff-ffff-8fff-bfff-ffffffffffff\n\
        5c146b14-3c52-8afd-938a-375d0df1fbf6\n\
        6ba7b810-9dad-11d1-80b4-00c04fd430c8 6ba7b811-9dad-11d1-80b4-00c04fd430c8 6ba7b812-9dad-11d1-80b4-00c04fd430c8 6ba7b814-9dad-11d1-80b4-00c04fd430c8\n");
}

#[test]
fn time_based_versions_sort_by_time_and_give_it_back() {
    let (out, _) = run("timed", r#"import std.uuid.{Uuid, UuidError, v1, v4, v6, time_v1, time_v6, time_v7, message, dns, v5}

fn main() fails UuidError {
    mut last1 = v1()
    mut last6 = v6()
    mut wrong = 0
    for _ in 0..100000 {
        a = v1()
        b = v6()
        # v6 sorts by time; v1 doesn't (its time's low bits come first), but
        # its time still increases.
        if not (b > last6) or (a.time_ms() catch 0) < (last1.time_ms() catch 0) or a.hex()[16..] != last1.hex()[16..] { wrong += 1 }
        last1 = a
        last6 = b
    }
    # v1 and v6 share the process's clock sequence and node.
    print(wrong, last1.version(), last6.version(), last1.hex()[16..] == last6.hex()[16..])
    # Earlier instants sort first, also before 1970.
    early = time_v6(-100000000000, clock_seq: 1, node: 1)?
    later = time_v6(100000000000, clock_seq: 1, node: 1)?
    print(early < later, early.time_ms(), later.time_ms())
    print(time_v7(1645557742000)?.time_ms(), time_v7(0)?.time_ms(), time_v1(0)?.time_ms())
    print(v4().time_ms(), v5(dns(), "x").time_ms())
    bad = time_v7(-1) catch e {
        print(message(e))
        return
    }
    print(bad)
}
"#);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "0 1 6 true", "{out}");
    assert_eq!(lines[1], "true -10000000 10000000");
    assert_eq!(lines[2], "1645557742000 0 0");
    assert_eq!(lines[3], "none none");
    assert!(lines[4].starts_with("a v7 time is 48 bits"), "{out}");
}

#[test]
fn v1_and_v6_nodes_have_the_multicast_bit_and_differ_between_processes() {
    let source = r#"import std.uuid.{v1, v6}

fn main() {
    a = v1()
    b = v6()
    print(a.hex()[20..], b.hex()[20..], a.bytes()[10])
}
"#;
    let (first, _) = run("node", source);
    let (second, _) = run("node", source);
    let parse = |out: &str| -> (String, u8) {
        let parts: Vec<&str> = out.split_whitespace().collect();
        assert_eq!(parts[0], parts[1], "v1 and v6 share the process's node");
        (parts[0].to_string(), parts[2].parse().unwrap())
    };
    let (n1, octet1) = parse(&first);
    let (n2, octet2) = parse(&second);
    assert_eq!(octet1 & 1, 1, "multicast bit: {first}");
    assert_eq!(octet2 & 1, 1, "multicast bit: {second}");
    assert_ne!(n1, n2, "two processes chose the same node");
}

#[test]
fn time_and_byte_arguments_out_of_range_are_refused() {
    let (out, _) = run("ranges", r#"import std.uuid.{Uuid, UuidError, time_v1, time_v7, v8, message}

fn show(make: fn() -> Uuid fails UuidError) {
    u = make() catch e {
        print(message(e))
        return
    }
    print(u)
}

fn wide_clock() -> Uuid fails UuidError = time_v1(0, clock_seq: 0x4000)?
fn negative_node() -> Uuid fails UuidError = time_v1(0, node: -1)?
fn before_1582() -> Uuid fails UuidError = time_v1(-122192928000000001)?
fn past_10889() -> Uuid fails UuidError = time_v7(0x1000000000000)?
fn fifteen_bytes() -> Uuid fails UuidError = v8([0.to(byte)].repeat(15))?

fn main() {
    show(wide_clock)
    show(negative_node)
    show(before_1582)
    show(past_10889)
    show(fifteen_bytes)
}
"#);
    assert_eq!(out, "a clock sequence is 14 bits, 0 to 16383\n\
        a node is 48 bits, 0 to 0xffffffffffff\n\
        a v1 or v6 time is 60 bits of 100 ns intervals from 1582-10-15, to the year 5236\n\
        a v7 time is 48 bits of milliseconds since 1970, to the year 10889\n\
        a UUID is 36 characters, `8-4-4-4-12` hexadecimal digits, not 15\n");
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

#[test]
fn string_literals_are_read_when_compiling() {
    let source = r#"import std.uuid.{Uuid}

fn admin() -> Uuid = "6BA7B810-9dad-11d1-80b4-00c04fd430c8"

fn same(a: Uuid, b: Uuid) -> bool = a == b

fn main() {
    top: Uuid = "ffffffff-ffff-ffff-8000-000000000000"
    ids: [Uuid] = ["00000000-0000-0000-0000-000000000001", top]
    print(admin(), same(admin(), "6ba7b810-9dad-11d1-80b4-00c04fd430c8"), ids)
}
"#;
    let (out, _) = run("literals", source);
    assert_eq!(out, "6ba7b810-9dad-11d1-80b4-00c04fd430c8 true [00000000-0000-0000-0000-000000000001, ffffffff-ffff-ffff-8000-000000000000]\n");
    // The value is in the C as its two halves: nothing parses it at run
    // time.
    let dir = temp("literals-c");
    let src = dir.0.join("literals.fc");
    fs::write(&src, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("explain-c").arg(&src).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let c = String::from_utf8(out.stdout).unwrap();
    let admin = c.split("_admin_fn(void) {").nth(1).expect("admin's definition").split("\n}").next().unwrap();
    assert!(admin.contains("UINT64_C(7757371264673321425)") && admin.contains("UINT64_C(9274038358635720904)"), "{admin}");
    assert!(!admin.contains("parse"), "{admin}");
    let main = c.split("int main(void)").nth(1).unwrap();
    assert!(!main.contains("_parse_fn"), "{main}");
}

#[test]
fn a_literal_that_isnt_canonical_is_refused_with_parse_message() {
    let errors = refused("bad-literals", r#"import std.uuid.{Uuid}

fn a() -> Uuid = "6ba7b810-9dad-11d1-80b4-00c04fd430cX"
fn b() -> Uuid = "{{6ba7b810-9dad-11d1-80b4-00c04fd430c8}}"
fn c() -> Uuid = "6ba7b8109dad11d180b400c04fd430c8"
fn d() -> Uuid = "urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8"
fn e() -> Uuid = "short"
fn f(n: int) -> Uuid = "{n}"
fn g(s: str) -> Uuid = s
fn main() {}
"#);
    for want in [
        "this string isn't a UUID: the character at byte 35 isn't where a UUID has it",
        "byte 35 is `X`",
        "this UUID is in braces, which `parse` doesn't read",
        "this UUID has no hyphens, which `parse` doesn't read: read it with `parse_hex`",
        "this is a UUID's URN, which `parse` doesn't read: read it with `parse_urn`",
        "a UUID is 36 characters, `8-4-4-4-12` hexadecimal digits, not 5",
        "a `Uuid` written as a string is read when compiling, and this one has `{…}` holes",
        "only a string literal is read as a `Uuid` when compiling",
    ] {
        assert!(errors.contains(want), "missing {want:?} in\n{errors}");
    }
}
