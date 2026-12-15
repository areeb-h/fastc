//! ADR 0049's slice panics on each kind of element: a start past the
//! end, a start before 0 and an end past the count, on `[int]`,
//! `[byte]`, `[str]` and an array of records, in both profiles. Each
//! program prints first, so the panic is shown to come where the slice
//! is taken.
use std::process::Command;

const ARRAYS: [(&str, &str); 4] = [
    ("int", "[1, 2, 3]"),
    ("byte", "\"abc\".bytes()"),
    ("str", "[\"a\", \"b\", \"c\"]"),
    ("record", "[P(x: 1), P(x: 2), P(x: 3)]"),
];

#[test]
fn slices_out_of_bounds_panic_with_their_bounds() {
    let dir = std::env::temp_dir().join(format!("fastc-slice-panics-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (kind, array) in ARRAYS {
        for (lo, hi, message) in [("2", "1", "slice 2..1 out of bounds (count 3)"),
                                  ("0 - 1", "2", "slice -1..2 out of bounds (count 3)"),
                                  ("1", "4", "slice 1..4 out of bounds (count 3)")] {
            let src = format!("type P(x: int)\n\nfn main() {{\n    xs = {array}\n    lo = {lo}\n    hi = {hi}\n    print(\"before\")\n    print(xs[lo..hi].count())\n}}\n");
            let file = dir.join(format!("{kind}.fc"));
            std::fs::write(&file, &src).unwrap();
            for profile in [&[][..], &["--debug"][..]] {
                let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("run").args(profile).arg(&file)
                    .env("FASTC_CACHE", dir.join("cache")).output().unwrap();
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(101), "{kind} {lo}..{hi} {profile:?}: {stderr}");
                assert_eq!(String::from_utf8_lossy(&out.stdout), "before\n", "{kind} {lo}..{hi}");
                assert!(stderr.contains(&format!("{kind}.fc:8: {message}")), "{kind} {lo}..{hi} {profile:?}: {stderr}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
