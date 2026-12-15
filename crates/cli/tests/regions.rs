//! ADR 0067 O5: regions. RI0's counts on the `requests` workload against
//! the exit criteria; a program without regions emits none of their code;
//! the report; and the sabotage showing a debug build catches an escape the
//! check would refuse.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fastc-regions-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fastc(args: &[&str], vars: &[(&str, &str)], dir: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env_remove("FASTC_REGION_CHECK")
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

/// O5's exit criteria (ADR 0067): without a region the workload makes and
/// frees 36,000 values with a peak of 1,176 bytes, 15,000 retains and
/// 45,000 releases. In one region per request, every value comes from one
/// 4 KiB chunk, kept between requests: one allocation and one free, the
/// peak one chunk, and the counts unchanged because copy-on-write needs
/// them.
#[test]
fn the_requests_workload_makes_its_values_in_one_chunk() {
    let d = dir("requests");
    let cc = d.join("metered-cc");
    std::fs::write(&cc, "#!/bin/sh\nexec cc -DFC_RESOURCE_METRICS \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&cc).status().unwrap();
    let bin = d.join("requests");
    let built = fastc(&["build", "bench/resources/requests.fc", "-o", bin.to_str().unwrap()], &[("CC", cc.to_str().unwrap())], &d);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let out = Command::new(&bin).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "25890\n");
    let err = text(&out.stderr);
    assert!(counter(&err, "allocations") <= 2, "{err}");
    assert!(counter(&err, "frees") <= 2, "{err}");
    assert!(counter(&err, "peak_live_bytes") <= 8192, "{err}");
    assert_eq!(counter(&err, "retains"), 15_000, "{err}");
    assert_eq!(counter(&err, "releases"), 45_000, "{err}");
}

#[test]
fn only_regions_emit_region_code() {
    let d = dir("emit");
    let plain = fastc(&["explain-c", "examples/ownership/borrow.fc"], &[], &d);
    assert!(plain.status.success(), "{}", text(&plain.stderr));
    assert!(!text(&plain.stdout).contains("fc_region") && !text(&plain.stdout).contains("fc_val_copy"));
    let regions = text(&fastc(&["explain-c", "examples/ownership/region.fc"], &[], &d).stdout);
    assert_eq!(regions.matches("fc_region_enter(").count(), 2, "{regions}");
    assert!(regions.contains("fc_val_copy(") && regions.contains(".parent);"), "{regions}");
}

#[test]
fn the_report_shows_each_region_and_copy() {
    let d = dir("report");
    let out = text(&fastc(&["explain", "resources", "examples/ownership/region.fc"], &[], &d).stdout);
    assert!(out.contains("line 6    region         `parse`      values made until the region ends come from its chunks, all freed together when it ends"), "{out}");
    assert!(out.contains("line 16   region         `step`"), "{out}");
    assert!(out.contains("line 20   copy           temporary    a deep copy, made outside region `step`"), "{out}");
    assert!(out.contains("line 8    release        `fields`     end of `fields`'s scope; its memory goes back when region `parse` ends"), "{out}");
    assert!(out.contains("line 20   release        `longest`    `longest` takes a new value: its old one ends\n"), "{out}");
    assert!(out.contains("; regions: 2; copies: 1"), "{out}");
}

/// With the check off, a string made in a region outlives it in `kept`.
/// Debug builds give each value of a region its own block, freed when the
/// region ends, so AddressSanitizer reports the read.
#[test]
fn debug_builds_catch_an_escape_the_check_refuses() {
    let d = dir("sabotage");
    let path = d.join("escape.fc");
    std::fs::write(&path, "fn main() {\n    mut kept = \"start\"\n    region scratch {\n        kept = \"made {1 + 1}\"\n    }\n    print(kept)\n}\n").unwrap();
    let p = path.to_str().unwrap();
    let refused = fastc(&["check", p], &[], &d);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("`kept` is older than region `scratch` and is changed at line 4"), "{}", text(&refused.stderr));
    let unsound = fastc(&["run", "--debug", p], &[("FASTC_REGION_CHECK", "off")], &d);
    assert!(!unsound.status.success());
    assert!(text(&unsound.stderr).contains("heap-use-after-free"), "{}", text(&unsound.stderr));
}
