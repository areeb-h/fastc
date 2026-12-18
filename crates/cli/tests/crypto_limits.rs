//! ADR 0061: std/crypto.c's Argon2id parameter check, driven from C
//! (tests/crypto/argon2_limits.c) with lengths no Fastc program can build
//! in a test: inputs of 2^32 bytes and more are refused before they are
//! read, under AddressSanitizer and UBSan and at -O2.
use std::{fs, path::PathBuf, process::Command};

#[test]
fn argon2id_refuses_lengths_over_rfc_9106s_limits() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("fastc-crypto-limits-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    for (name, flags) in [("o2", &["-O2"][..]), ("asan", &["-O1", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all"][..])] {
        let exe = dir.join(name);
        let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
        let out = Command::new(cc).args(["-std=gnu11", "-Wall", "-Wextra", "-Werror"]).args(flags)
            .arg(root.join("crates/cli/tests/crypto/argon2_limits.c")).arg("-o").arg(&exe).output().unwrap();
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        let out = Command::new(&exe).output().unwrap();
        assert!(out.status.success(), "{name}: {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "ok\n", "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}
