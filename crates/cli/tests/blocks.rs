//! ADR 0067 O6: owned blocks. RI0's counts on the `blocks` workload against
//! the exit criteria; the report and its facts; and the sabotage showing a
//! debug build catches what the linear check refuses.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fastc-blocks-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fastc(args: &[&str], vars: &[(&str, &str)], dir: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env_remove("FASTC_LINEAR_CHECK")
        .env("FASTC_STRICT", "1").env("FASTC_CACHE", dir.join("cache")).envs(vars.iter().copied());
    cmd.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The counter named `key` in a `fastc_resources` line.
fn counter(stderr: &str, key: &str) -> u64 {
    let line = stderr.lines().rev().find_map(|l| l.strip_prefix("fastc_resources "))
        .unwrap_or_else(|| panic!("no fastc_resources line in {stderr:?}"));
    let at = line.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("no {key} in {line}")) + key.len() + 3;
    line[at..].split([',', '}']).next().unwrap().parse().unwrap()
}

/// O6's exit criteria (ADR 0067): with arrays, `buffers` makes 200
/// allocations, 83,892,840 bytes, a peak of 3,145,896 bytes and 40 clones.
/// With blocks, each 1 MiB buffer is allocated once, written in place by
/// the function it is handed to and freed before the next: 40 allocations
/// and frees of 1,048,576 bytes, one live at a time, nothing counted or
/// cloned, in both profiles.
#[test]
fn the_blocks_workload_allocates_each_buffer_once() {
    let d = dir("workload");
    let cc = d.join("metered-cc");
    std::fs::write(&cc, "#!/bin/sh\nexec cc -DFC_RESOURCE_METRICS \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
    for profile in ["canonical", "auto"] {
        let bin = d.join(format!("blocks-{profile}"));
        let built = fastc(&["build", "bench/resources/blocks.fc", "-o", bin.to_str().unwrap()],
            &[("CC", cc.to_str().unwrap()), ("FASTC_OPT_PROFILE", profile)], &d);
        assert!(built.status.success(), "{}", text(&built.stderr));
        let out = Command::new(&bin).output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout), "5111763922\n", "{profile}");
        let err = text(&out.stderr);
        assert_eq!(counter(&err, "allocations"), 40, "{profile}: {err}");
        assert_eq!(counter(&err, "frees"), 40, "{profile}: {err}");
        assert_eq!(counter(&err, "bytes_allocated"), 41_943_040, "{profile}: {err}");
        assert!(counter(&err, "peak_live_bytes") <= 1_052_672, "{profile}: {err}");
        assert_eq!(counter(&err, "array_clones"), 0, "{profile}: {err}");
        assert_eq!(counter(&err, "retains"), 0, "{profile}: {err}");
        assert_eq!(counter(&err, "releases"), 0, "{profile}: {err}");
    }
}

#[test]
fn the_report_shows_each_block_allocated_moved_and_freed() {
    let d = dir("report");
    let out = text(&fastc(&["explain", "resources", "examples/ownership/blocks.fc"], &[], &d).stdout);
    assert!(out.contains("block alloc    `scratch`    an owned block for `scratch`, freed only where the program frees it"), "{out}");
    assert!(out.contains("move           `scratch`    the block is handed to `stamp`; it has one owner, so nothing is counted or copied"), "{out}");
    assert!(out.contains("move           `out`        the block is returned"), "{out}");
    assert!(out.contains("block free     `stamped`    `stamped`'s one owner frees it"), "{out}");
    assert!(out.contains("; blocks allocated: 1, freed: 1\n"), "{out}");
    let facts = text(&fastc(&["explain", "resources", "examples/ownership/blocks.fc", "--facts"], &[], &d).stdout);
    assert!(facts.contains("blocks in fn checksum\n  exit at line"), "{facts}");
    assert!(facts.contains("(return): `buf` borrowed\n"), "{facts}");
    assert!(facts.contains("(end): `scratch` handed to `stamp` at line"), "{facts}");
}

/// With the check off, each misuse it refuses reaches the program, and a
/// debug build reports it: freeing twice panics on the live-block set, a
/// leak is reported by the tracker, and AddressSanitizer reports a read
/// after free.
#[test]
fn debug_builds_catch_what_the_linear_check_refuses() {
    let d = dir("sabotage");
    let cases = [
        ("twice", "    memory.free(b)\n    memory.free(b)\n", "`b` is freed at line 6 after it was already freed at line 5",
            "ownership fact violated (compiler bug): a block was freed twice"),
        ("leak", "    print(b[0])\n", "`b` still holds a block when the function ends, at line 6", "memory leak detected"),
        ("after", "    memory.free(b)\n    print(b[0])\n", "`b` is used at line 6 after it was freed at line 5", "heap-use-after-free"),
    ];
    for (name, body, refusal, caught) in cases {
        let path = d.join(format!("{name}.fc"));
        std::fs::write(&path, format!("import std.memory\n\nfn main() {{\n    b = memory.alloc(int, 4)\n{body}}}\n")).unwrap();
        let p = path.to_str().unwrap();
        let refused = fastc(&["check", p], &[], &d);
        assert!(!refused.status.success(), "{name}");
        assert!(text(&refused.stderr).contains(refusal), "{name}: {}", text(&refused.stderr));
        let unsound = fastc(&["run", "--debug", p], &[("FASTC_LINEAR_CHECK", "off")], &d);
        assert!(!unsound.status.success(), "{name}");
        assert!(text(&unsound.stderr).contains(caught), "{name}: {}", text(&unsound.stderr));
    }
}
