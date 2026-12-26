//! Compiler-enforced `Secret[T]` secure zeroization lifecycle and
//! `assert` + `visible:` / `Secret` diagnostic redaction tests.
//!
//! Covers:
//! 1. Optimized GCC (`-O2`, `-O3`) and Clang (`-O2`, `-O3`) assembly inspection
//!    verifying `fc_wipe` and its calls survive optimization without dead-store
//!    elimination.
//! 2. Runtime lifecycle under release and `--debug` (ASan + UBSan + leak
//!    tracker): normal drop, early return, `?`/`fail`/`catch`, mutable
//!    reassignment, resizing, COW cloning, slicing, `region` exit, closures,
//!    and `std.auth` / `std.action` derived subkeys.
//! 3. Resumable task frame zeroization (`__take`, `__free`, and cancellation
//!    `unwind`).
//! 4. Negative compiler tests for prohibited secret operations (logging,
//!    encoding, equality, map keys, field access, spread, custom assert
//!    messages).
//! 5. `assert` + `visible:` / `without(Log)` / `Secret.reveal()` redaction:
//!    verifies assertions compile cleanly and never disclose sensitive values
//!    on failure.
//! 6. Browser/WASM target compilation check for `fc_wipe` (`--target=wasm32`).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn temp_dir(name: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("fastc-secret-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fastc(args: &[&str], dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc"))
        .current_dir(root())
        .args(args)
        .env("FASTC_CACHE", dir.join("cache"))
        .output()
        .unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn has_tool(name: &str) -> bool {
    Command::new(name).arg("--version").output().is_ok_and(|o| o.status.success())
}

#[test]
fn secret_zeroization_survives_gcc_and_clang_optimization() {
    let d = temp_dir("asm");
    let src = d.join("secret_asm.fc");
    std::fs::write(&src, r#"import std.secret.{Secret}
import std.auth.{new_key, sign, unsign}

type VaultError(code: int)

fn consume_pin(pin: Secret[int]) -> int {
    pin.reveal() + 1
}

fn early_return_path(flag: bool) -> int {
    pin = Secret(value: 987654321)
    if flag {
        return consume_pin(pin)
    }
    0
}

fn error_path(fail_now: bool) -> int fails VaultError {
    pin = Secret(value: 11223344)
    key = new_key()
    if fail_now {
        fail VaultError(code: 7)
    }
    tok = sign(key, "ok", "test", 60)
    if let _ = unsign(key, tok, "test") {
        return pin.reveal()
    }
    0
}

fn main() {
    print(early_return_path(true))
    print(early_return_path(false))
    print(error_path(true) catch 0)
    print(error_path(false) catch 0)
}
"#).unwrap();

    let emitted = fastc(&["explain-c", src.to_str().unwrap()], &d);
    assert!(emitted.status.success(), "explain-c failed:\n{}", text(&emitted.stderr));
    let c_code = text(&emitted.stdout);
    assert!(c_code.contains("fc_wipe("), "generated C missing fc_wipe:\n{c_code}");
    assert!(c_code.contains("fc_secret_mark("), "generated C missing fc_secret_mark:\n{c_code}");

    let c_file = d.join("secret_asm.c");
    std::fs::write(&c_file, &c_code).unwrap();
    let rt_inc = root().join("runtime/include");
    let alloc_c = root().join("runtime/src/alloc.c");

    let mut checked = 0usize;
    for cc in ["gcc", "clang"] {
        if !has_tool(cc) {
            continue;
        }
        for opt in ["-O2", "-O3"] {
            // 1. Inspect generated program assembly: fc_wipe calls must survive.
            let prog_s = d.join(format!("prog_{cc}_{opt}.s"));
            let out = Command::new(cc)
                .args(["-std=gnu11", opt, "-S", "-I", rt_inc.to_str().unwrap()])
                .arg(&c_file)
                .args(["-o", prog_s.to_str().unwrap()])
                .output()
                .unwrap();
            assert!(out.status.success(), "{cc} {opt} compile failed:\n{}", text(&out.stderr));
            let asm = std::fs::read_to_string(&prog_s).unwrap();
            let wipe_refs = asm.lines().filter(|l| l.contains("fc_wipe") && !l.trim_start().starts_with('.')).count();
            assert!(wipe_refs >= 4, "{cc} {opt} eliminated fc_wipe calls (found {wipe_refs}):\n{asm}");
            assert!(asm.contains("fc_secret_mark"), "{cc} {opt} eliminated fc_secret_mark");

            // 2. Inspect runtime/src/alloc.c assembly: fc_wipe itself must emit
            //    real zeroing work (memset / rep stos / zero stores), not bare ret.
            let alloc_s = d.join(format!("alloc_{cc}_{opt}.s"));
            let out = Command::new(cc)
                .args(["-std=gnu11", "-Wall", "-Wextra", "-Werror", opt, "-S", "-I", rt_inc.to_str().unwrap()])
                .arg(&alloc_c)
                .args(["-o", alloc_s.to_str().unwrap()])
                .output()
                .unwrap();
            assert!(out.status.success(), "{cc} {opt} alloc.c failed:\n{}", text(&out.stderr));
            let alloc_asm = std::fs::read_to_string(&alloc_s).unwrap();
            let body = extract_asm_fn(&alloc_asm, "fc_wipe");
            assert!(
                body.contains("memset") || body.contains("stos") || body.contains("xor") || body.contains("mov") || body.contains("str"),
                "{cc} {opt} fc_wipe body unexpectedly empty:\n{body}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 2, "expected at least gcc or clang to be tested");
    let _ = std::fs::remove_dir_all(&d);
}

fn extract_asm_fn(asm: &str, name: &str) -> String {
    let label = format!("{name}:");
    let mut in_fn = false;
    let mut lines = Vec::new();
    for line in asm.lines() {
        if !in_fn {
            if line.trim() == label || line.starts_with(&label) {
                in_fn = true;
            }
            continue;
        }
        if (line.contains(".size") && line.contains(name))
            || line.contains(".cfi_endproc")
            || line.contains(".end_function")
        {
            break;
        }
        lines.push(line);
    }
    lines.join("\n")
}

#[test]
fn secret_lifecycle_release_debug_and_asan() {
    let d = temp_dir("lifecycle");
    let src = d.join("lifecycle.fc");
    std::fs::write(&src, r#"import std.secret.{Secret}
import std.auth.{new_key, key_of, key_text, sign, unsign, KeyError}
import std.action
import std.crypto.{random_bytes, same}

type VaultError(reason: str)
type Vault(pin: Secret[int], label: str, key: Secret[[byte]])
type MaybeSecret = Empty | Holding(s: Secret[str])

fn pass_secret(pin: Secret[int], key: Secret[[byte]]) -> int {
    pin.reveal() + key.reveal().count()
}

fn early_return(flag: bool) -> int {
    s = Secret(value: 424242)
    k = new_key()
    if flag {
        return pass_secret(s, k)
    }
    0
}

fn fail_unwind(boom: bool) -> int fails VaultError {
    s = Secret(value: 999999)
    k = new_key()
    v = Vault(pin: s, label: "primary", key: k)
    if boom {
        fail VaultError(reason: "aborted")
    }
    v.pin.reveal()
}

fn resize_and_cow() -> int {
    k = new_key()
    mut buf = k.reveal()
    for i in 0..2048 {
        buf.push((i % 251).to(byte))
    }
    sub = buf[0..32]
    s = Secret(value: "base-secret-value-0123456789")
    mut text = s.reveal()
    for _ in 0..8 {
        text.push("-more-secret-data")
    }
    part = text[0..20]
    buf.count() + sub.count() + part.byte_count()
}

fn containers_and_regions() -> int {
    mut arr: [Secret[int]] = []
    for i in 0..40 {
        arr.push(Secret(value: 1000 + i))
    }
    last = arr.pop()
    mut map: {str: Secret[int]} = {}
    for i in 0..24 {
        map["k{i}"] = Secret(value: 5000 + i)
    }
    _ = map.remove("k3")
    _ = map.remove("k7")
    mut reg_total = 0
    region scratch {
        rk = new_key()
        rs = Secret(value: "ephemeral-region-secret")
        reg_total = rk.reveal().count() + rs.reveal().byte_count()
    }
    opt: Secret[int]? = Secret(value: 77)
    mut opt_val = 0
    if let x = opt {
        opt_val = x.reveal()
    }
    pair = (Secret(value: 11), Secret(value: random_bytes(32)))
    sum_val = Holding(s: Secret(value: "in-sum"))
    sum_len = match sum_val {
        Empty => 0
        Holding(s) => s.reveal().byte_count()
    }
    mut reassigned = Secret(value: random_bytes(32))
    reassigned = Secret(value: random_bytes(48))
    captured = Secret(value: 55)
    f: fn(int) -> int = x => x + captured.reveal()
    last.reveal() + reg_total + opt_val + pair.0.reveal() + pair.1.reveal().count() + sum_len + reassigned.reveal().count() + f(5)
}

fn auth_and_action() -> bool fails KeyError {
    k = new_key()
    txt = key_text(k)
    k2 = key_of(txt)?
    tok = sign(k2, "account-42", "session", 120)
    got = unsign(k, tok, "session") catch ""
    act = action.token(k, Secret(value: "sess-99"))
    same(k.reveal(), k2.reveal()) and got == "account-42" and act.byte_count() > 20
}

fn decimal_secret() -> decimal[18, 2] {
    amt: Secret[decimal[18, 2]] = Secret(value: 12345.67)
    amt.reveal()
}

fn main() {
    print(early_return(true))
    print(early_return(false))
    print(fail_unwind(true) catch -1)
    print(fail_unwind(false) catch -1)
    print(resize_and_cow())
    print(containers_and_regions())
    print(auth_and_action() catch false)
    print(decimal_secret())
}
"#).unwrap();

    for mode in [&["run", src.to_str().unwrap()][..], &["run", "--debug", src.to_str().unwrap()][..]] {
        let out = fastc(mode, &d);
        assert!(out.status.success(), "mode {mode:?} failed:\n{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout),
            "424274\n0\n-1\n999999\n2132\n1328\ntrue\n12345.67\n",
            "mode {mode:?} output mismatch"
        );
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn secret_cancellation_resumable_frame_wipe() {
    let d = temp_dir("resumable");
    let src = d.join("resumable_secret.fc");
    std::fs::write(&src, r#"import std.secret.{Secret}
import std.auth.{new_key}
import std.time.{sleep, milliseconds}

fn suspended_secret(pin: Secret[int]) -> int {
    k = new_key()
    sleep(milliseconds(1))
    pin.reveal() + k.reveal().count()
}

fn main() {
    print(suspended_secret(Secret(value: 700)))
}
"#).unwrap();

    let emitted = fastc(&["explain-c", src.to_str().unwrap()], &d);
    assert!(emitted.status.success(), "explain-c failed:\n{}", text(&emitted.stderr));
    let c = text(&emitted.stdout);
    assert!(c.contains("suspended_secret_fn__frame"), "expected resumable frame:\n{c}");
    assert!(c.contains("fc_wipe(fc_fr, sizeof *fc_fr);"), "missing frame wipe in __take:\n{c}");
    assert!(c.contains("fc_wipe(fc_p, sizeof(") && c.contains("suspended_secret_fn__frame));"), "missing frame wipe in __free:\n{c}");
    assert!(c.contains("fc_wipe(&fc_f, sizeof fc_f);"), "missing stack frame wipe in direct wrapper:\n{c}");

    for mode in [&["run", src.to_str().unwrap()][..], &["run", "--debug", src.to_str().unwrap()][..]] {
        let out = fastc(mode, &d);
        assert!(out.status.success(), "mode {mode:?} failed:\n{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "732\n");
    }

    // Exercise real task cancellation while both Secret[int] and Secret[[byte]]
    // are live in the suspended frame; --debug asserts zero leaks and
    // fc_secret_live() == 0 at exit.
    let bin = d.join("resumable_secret_dbg");
    let built = fastc(&["build", "--debug", src.to_str().unwrap(), "-o", bin.to_str().unwrap()], &d);
    assert!(built.status.success(), "build --debug failed:\n{}", text(&built.stderr));
    let cancelled = Command::new(&bin)
        .env("FASTC_CANCEL_AT", "1")
        .output()
        .unwrap();
    assert!(
        cancelled.status.success(),
        "cancelled task failed ({:?}):\n{}",
        cancelled.status,
        text(&cancelled.stderr)
    );
    assert!(
        text(&cancelled.stderr).contains("cancelled the root task at suspension 1"),
        "expected cancellation at suspension 1:\n{}",
        text(&cancelled.stderr)
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn secret_negative_compiler_tests() {
    let d = temp_dir("neg");
    let cases: [(&str, &str, &str); 7] = [
        (
            "log",
            "import std.log\nimport std.secret.{Secret}\nfn main() {\n    k = Secret(value: \"x\")\n    log.info(\"k {k}\")\n}\n",
            "isn't written in logs",
        ),
        (
            "encode",
            "import std.json.{encode, JsonError}\nimport std.secret.{Secret}\nfn main() fails JsonError {\n    k = Secret(value: \"x\")\n    _ = encode(k)?\n}\n",
            "Encode",
        ),
        (
            "eq",
            "import std.secret.{Secret}\nfn main() {\n    a = Secret(value: 1)\n    b = Secret(value: 1)\n    print(a == b)\n}\n",
            "can't be compared",
        ),
        (
            "map_key",
            "import std.secret.{Secret}\nfn main() {\n    m: {Secret[int]: int} = {}\n    print(m.count())\n}\n",
            "Hash",
        ),
        (
            "field_read",
            "import std.secret.{Secret}\nfn main() {\n    k = Secret(value: 1)\n    print(k.value)\n}\n",
            "opaque",
        ),
        (
            "spread",
            "import std.secret.{Secret}\nfn main() {\n    k = Secret(value: 1)\n    _ = Secret(...k, value: 2)\n}\n",
            "opaque",
        ),
        (
            "assert_custom_msg",
            "import std.secret.{Secret}\nfn main() {\n    k = Secret(value: \"top-secret\")\n    assert 1 == 1, \"leaked {k}\"\n}\n",
            "isn't written in logs",
        ),
    ];

    for (name, code, want_err) in cases {
        let f = d.join(format!("{name}.fc"));
        std::fs::write(&f, code).unwrap();
        let out = fastc(&["check", f.to_str().unwrap()], &d);
        assert!(!out.status.success(), "case {name} unexpectedly compiled");
        let err = text(&out.stderr);
        assert!(err.contains(want_err), "case {name} missing {want_err:?} in:\n{err}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn assert_visible_and_secret_redaction() {
    let d = temp_dir("assert_redact");

    // 1. Passing assertions on `Secret.reveal()` in normal code and `visible:`
    //    fields inside `test` blocks (aligned with main's ADR 0063 log rule).
    let pass_src = d.join("pass.fc");
    std::fs::write(&pass_src, r#"import std.secret.{Secret, reveal}

type Viewer(id: int)
type ParticipantView(id: int, balance: int) json(visible: [balance: is_owner])

fn is_owner(v: Viewer, p: ParticipantView) -> bool = v.id == p.id
fn get_view() -> ParticipantView = ParticipantView(id: 1, balance: 34902)
fn get_secret() -> Secret[str] = Secret(value: "SUPER-SECRET-TOKEN-XYZ")

fn main() {
    s = Secret(value: "SUPER-SECRET-TOKEN-XYZ")
    assert s.reveal() == "SUPER-SECRET-TOKEN-XYZ"
    assert reveal(s) == "SUPER-SECRET-TOKEN-XYZ"
    assert get_secret().reveal() == "SUPER-SECRET-TOKEN-XYZ"
    print("ok")
}

test "visible and secret assertions" {
    alpha_view = ParticipantView(id: 1, balance: 34902)
    assert alpha_view.balance == 34902
    assert get_view().balance == 34902
    s = Secret(value: "SUPER-SECRET-TOKEN-XYZ")
    assert s.reveal() == "SUPER-SECRET-TOKEN-XYZ"
    assert get_secret().reveal() == "SUPER-SECRET-TOKEN-XYZ"
}
"#).unwrap();
    let out = fastc(&["run", "--debug", pass_src.to_str().unwrap()], &d);
    assert!(out.status.success(), "pass.fc run failed:\n{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "ok\n");
    let out = fastc(&["test", pass_src.to_str().unwrap()], &d);
    assert!(out.status.success(), "pass.fc test failed:\n{}{}", text(&out.stdout), text(&out.stderr));

    // 2. Failing assertion on `Secret.reveal()` in `main` must NEVER disclose secret.
    let sec_fail = d.join("sec_fail.fc");
    std::fs::write(&sec_fail, r#"import std.secret.{Secret}
fn main() {
    s = Secret(value: "SUPER-SECRET-TOKEN-XYZ")
    assert s.reveal() == "expected"
}
"#).unwrap();
    let out = fastc(&["run", sec_fail.to_str().unwrap()], &d);
    assert_eq!(out.status.code(), Some(101));
    let err = text(&out.stderr);
    assert!(err.contains("a secret value, which can't be shown"), "unexpected stderr:\n{err}");
    assert!(!err.contains("SUPER-SECRET-TOKEN-XYZ"), "SECRET LEAKED INTO ASSERT STDERR:\n{err}");

    // 3. Failing assertion on `get_secret().reveal()` and `reveal(s)` inside a
    //    `test` block must also redact so CI test logs never receive secrets.
    let sec_test_fail = d.join("sec_test_fail.fc");
    std::fs::write(&sec_test_fail, r#"import std.secret.{Secret, reveal}
fn get_secret() -> Secret[str] = Secret(value: "SUPER-SECRET-CALL-999")

test "call secret" {
    assert get_secret().reveal() == "expected"
}

test "fn reveal secret" {
    s = Secret(value: "SUPER-SECRET-FN-888")
    assert reveal(s) == "expected"
}
"#).unwrap();
    let out = fastc(&["test", sec_test_fail.to_str().unwrap()], &d);
    assert_eq!(out.status.code(), Some(1));
    let combined = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert_eq!(combined.matches("a secret value, which can't be shown").count(), 4, "unexpected test output:\n{combined}");
    assert!(!combined.contains("SUPER-SECRET-CALL-999"), "SECRET LEAKED INTO TEST OUTPUT:\n{combined}");
    assert!(!combined.contains("SUPER-SECRET-FN-888"), "SECRET LEAKED INTO TEST OUTPUT:\n{combined}");

    // 4. Outside `test` blocks, `visible:` field assertions stay refused at compile time.
    let vis_main = d.join("vis_main.fc");
    std::fs::write(&vis_main, r#"type Viewer(id: int)
type ParticipantView(id: int, balance: int) json(visible: [balance: is_owner])
fn is_owner(v: Viewer, p: ParticipantView) -> bool = v.id == p.id

fn main() {
    alpha_view = ParticipantView(id: 1, balance: 34902)
    assert alpha_view.balance == 99999
}
"#).unwrap();
    let out = fastc(&["check", vis_main.to_str().unwrap()], &d);
    assert!(!out.status.success(), "visible: assert in main unexpectedly compiled");
    assert!(text(&out.stderr).contains("ParticipantView"), "unexpected err:\n{}", text(&out.stderr));

    // 5. `without(Log)` record assertions stay refused at compile time everywhere.
    let card_fail = d.join("card_fail.fc");
    std::fs::write(&card_fail, r#"type Card(number: str, holder: str) without(Log)
test "unlogged" {
    c = Card(number: "4111-SECRET-CARD", holder: "ann")
    assert c.number == "other"
}
"#).unwrap();
    let out = fastc(&["check", card_fail.to_str().unwrap()], &d);
    assert!(!out.status.success(), "without(Log) assert unexpectedly compiled");
    assert!(text(&out.stderr).contains("without(Log)"), "unexpected err:\n{}", text(&out.stderr));

    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn wasm_target_fc_wipe_compiles_cleanly() {
    if !has_tool("clang") {
        return;
    }
    let d = temp_dir("wasm");
    let alloc_c = root().join("runtime/src/alloc.c");
    let out_s = d.join("alloc_wasm.s");
    let out = Command::new("clang")
        .args([
            "--target=wasm32", "-std=gnu11", "-Wall", "-Wextra", "-Werror", "-O2", "-S",
            "-I", root().join("runtime/include").to_str().unwrap(),
            "-I", root().join("runtime/wasm/include").to_str().unwrap(),
        ])
        .arg(&alloc_c)
        .args(["-o", out_s.to_str().unwrap()])
        .output()
        .unwrap();
    if !out.status.success() {
        let err = text(&out.stderr);
        if err.contains("unknown target") || err.contains("unable to create target") {
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        panic!("clang --target=wasm32 failed:\n{err}");
    }
    let asm = std::fs::read_to_string(&out_s).unwrap();
    let body = extract_asm_fn(&asm, "fc_wipe");
    assert!(body.contains("i32.store8"), "wasm fc_wipe missing volatile byte stores:\n{body}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hardening_auth_process_region_and_place_cow() {
    let d = temp_dir("hardening");
    let src = d.join("hardening.fc");
    std::fs::write(&src, r#"import std.auth.{new_key, key_of, sign, unsign, verify_password, needs_rehash}
import std.process.{env_secret}
import std.secret.{Secret}

type Holder(buf: [byte])

fn main() {
    # 1. std.auth sign() saturating expiry (no signed 64-bit overflow panic)
    k = new_key()
    max_tok = sign(k, "long-lived", purpose: "session", lasts: 9223372036854775807)
    min_tok = sign(k, "already-expired", purpose: "session", lasts: -9223372036854775807)
    got_max = unsign(k, max_tok, purpose: "session") catch ""
    got_min = unsign(k, min_tok, purpose: "session") catch "none"
    got_dots = unsign(k, ".".repeat(100000), purpose: "session") catch "none"
    got_extra = unsign(k, "{max_tok}.extra", purpose: "session") catch "none"

    # 2. std.auth key_of() rejects short keys cleanly while still zeroizing them
    mut short_rejected = true
    short_k: Secret[[byte]]? = key_of("AAAAAAAAAAAAAAAAAAAA") catch none
    if let _ = short_k {
        short_rejected = false
    }

    # 3. std.auth phc() rejects oversized `$`-flood and `,`-flood inputs in O(1)
    dollar_flood = "$".repeat(100000)
    commas = ",m=1".repeat(25000)
    comma_flood = "$argon2id$v=19${commas}$aaaaaaaaaaaaaaaa$bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    phc_ok = (not verify_password("pw", dollar_flood)) and needs_rehash(dollar_flood) and (not verify_password("pw", comma_flood)) and needs_rehash(comma_flood)

    # 4. Secret[str].copy() escaping a region (opaque .copy() + secret tracking)
    mut escaped = Secret(value: "")
    region scratch {
        local_sec = Secret(value: "region-secret-42")
        escaped = local_sec.copy()
    }
    esc_len = escaped.reveal().byte_count()

    # 5. std.process.env_secret wraps raw bytes in Secret before UTF-8 decode
    mut env_ok = false
    if let s = (env_secret("FASTC_TEST_HARDEN_SECRET") catch none) {
        env_ok = s.reveal() == "env-secret-value-99"
    }
    mut env_missing = true
    if let _ = (env_secret("FASTC_TEST_HARDEN_MISSING") catch none) {
        env_missing = false
    }

    # 6. Nested place write_le/push_be preserves COW on shared secret-derived bytes
    mut h = Holder(buf: k.reveal())
    h.buf.write_le(0, 0x1122.to(u16))
    h.buf.push_be(0x3344.to(u16))
    cow_ok = k.reveal().count() == 32 and h.buf.count() == 34

    print(got_max, got_min, got_dots, got_extra, short_rejected, phc_ok, esc_len, env_ok, env_missing, cow_ok)
}
"#).unwrap();

    for mode in [&["run", src.to_str().unwrap()][..], &["run", "--debug", src.to_str().unwrap()][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .current_dir(root())
            .args(mode)
            .env("FASTC_CACHE", d.join("cache"))
            .env("FASTC_TEST_HARDEN_SECRET", "env-secret-value-99")
            .env_remove("FASTC_TEST_HARDEN_MISSING")
            .output()
            .unwrap();
        assert!(out.status.success(), "mode {mode:?} failed:\n{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout),
            "long-lived none none none true true 16 true true true\n",
            "mode {mode:?} output mismatch"
        );
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn security_review_regressions() {
    let d = temp_dir("secrev");

    // 1. Generic uncopyable check: `Secret[fn() -> int].copy()` and a tuple
    //    `(Secret[int], Secret[fn() -> int]).copy()` must be refused at check time.
    for (name, code) in [
        (
            "copy_secret_fn",
            "import std.secret.{Secret}\nfn main() {\n    f: fn() -> int = () => 1\n    s = Secret(value: f)\n    _ = s.copy()\n}\n",
        ),
        (
            "copy_tuple_secret_fn",
            "import std.secret.{Secret}\nfn main() {\n    f: fn() -> int = () => 1\n    p = (Secret(value: 1), Secret(value: f))\n    _ = p.copy()\n}\n",
        ),
    ] {
        let f = d.join(format!("{name}.fc"));
        std::fs::write(&f, code).unwrap();
        let out = fastc(&["check", f.to_str().unwrap()], &d);
        assert!(!out.status.success(), "{name} unexpectedly compiled");
        let err = text(&out.stderr);
        assert!(err.contains("function value"), "{name} missing expected error:\n{err}");
    }

    // 2. Nested secret-capturing closures + record holding a secret closure
    //    must propagate `secret = true` after defunctionalization, and a
    //    resumable function whose body uses a temporary Secret across sleep
    //    must wipe its frame.
    let nested = d.join("nested_closures_and_resumable.fc");
    std::fs::write(&nested, r#"import std.secret.{Secret}
import std.time.{sleep, milliseconds}

type Callback(run: fn(int) -> int)

fn make_cb(x: int) -> Callback {
    s = Secret(value: x)
    inner: fn() -> int = () => s.reveal()
    outer: fn(int) -> int = b => inner() + b + 1
    Callback(run: outer)
}

fn secret_temp_across_sleep() -> int {
    combine(Secret(value: 40).reveal(), wait_two())
}

fn wait_two() -> int {
    sleep(milliseconds(1))
    2
}

fn combine(a: int, b: int) -> int = a + b

fn main() {
    cb = make_cb(10)
    print(cb.run(5), secret_temp_across_sleep())
}
"#).unwrap();

    let emitted = fastc(&["explain-c", nested.to_str().unwrap()], &d);
    assert!(emitted.status.success(), "explain-c failed:\n{}", text(&emitted.stderr));
    let c = text(&emitted.stdout);
    assert!(c.contains("Callback_ty = {") && c.contains(".name = \"Callback\"") && c.contains(".secret = true"), "Callback missing .secret = true:\n{c}");
    assert!(c.contains("secret_temp_across_sleep_fn__frame"), "expected resumable frame:\n{c}");
    assert!(c.contains("fc_wipe(fc_fr, sizeof *fc_fr);"), "missing frame wipe for body-temp secret:\n{c}");

    for mode in [&["run", nested.to_str().unwrap()][..], &["run", "--debug", nested.to_str().unwrap()][..]] {
        let out = fastc(mode, &d);
        assert!(out.status.success(), "mode {mode:?} failed:\n{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "16 42\n");
    }

    let _ = std::fs::remove_dir_all(&d);
}

/// A record holding a `Secret` is not marked itself: its secret part is
/// already. Marking walked what the record shares once per path to it, so
/// this chain, whose links each hold the last one twice, never finished.
#[test]
fn a_record_holding_a_secret_is_built_in_one_step() {
    let d = temp_dir("shared");
    let src = d.join("shared.fc");
    std::fs::write(&src, r#"import std.secret.{Secret}
type Tree(kids: [Tree], s: Secret[int])
fn main() {
    mut t = Tree(kids: [], s: Secret(value: 1))
    for _ in 0..64 {
        t = Tree(kids: [t, t], s: Secret(value: 2))
    }
    print(t.kids.count())
}
"#).unwrap();
    let out = fastc(&["run", src.to_str().unwrap()], &d);
    assert_eq!(text(&out.stdout), "2\n", "{}", text(&out.stderr));
}

/// A failed comparison with a secret on one side shows neither side, and an
/// `assert … fails` on a call made with one doesn't show what it returned.
#[test]
fn a_failed_assert_shows_neither_side_of_a_secret_comparison() {
    let d = temp_dir("sides");
    for (name, check) in [
        ("ne", "assert guess != s.reveal()"),
        ("ne_flipped", "assert s.reveal() != guess"),
        ("fails", "assert load(s) fails"),
        ("other_error", "assert check(s, 1) fails Late"),
        ("one_error", "assert one(s) fails Bad(\"no\")"),
    ] {
        let src = d.join(format!("{name}.fc"));
        std::fs::write(&src, format!(r#"import std.secret.{{Secret}}
type Bad(why: str)
type Late(why: str)
fn check(s: Secret[str], n: int) -> int fails Bad | Late {{
    if n == 1 {{ fail Bad(s.reveal()) }}
    if n == 2 {{ fail Late(s.reveal()) }}
    n
}}
fn one(s: Secret[str]) -> int fails Bad {{
    if s.reveal() != "" {{ fail Bad(s.reveal()) }}
    1
}}
fn load(s: Secret[str]) -> str fails Bad {{
    if s.reveal() == "" {{ fail Bad("empty") }}
    s.reveal()
}}
fn main() {{
    guess = "hunter{{2}}"
    s = Secret(value: "hunter{{2}}")
    print(guess.byte_count())
    {check}
}}
"#)).unwrap();
        let out = fastc(&["run", src.to_str().unwrap()], &d);
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "{name}: {err}");
        assert!(err.contains(if name.ends_with("error") { "a value of type Bad, made from a secret" } else { "a secret value, which can't be shown" }) && !err.contains("hunter2"), "{name}: {err}");
    }
}
