//! ADR 0067 RI1: fusion over pipelines. The chain facts against hand-written
//! expectations; the switch deciding the generated C; the report; the
//! behaviour, fused and not, against an independent oracle; and the
//! sabotage showing the oracle catches a fusion the facts reject.
#![cfg(feature = "research-controls")]

mod record_oracle;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], fusion: Option<&str>, cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env("FASTC_STRICT", "1").env("FASTC_CACHE", cache);
    match fusion {
        Some(mode) => cmd.env("FASTC_PIPELINE_FUSION", mode),
        None => cmd.env_remove("FASTC_PIPELINE_FUSION"),
    };
    cmd.output().unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn cache(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fastc-fusion-{name}-{}", std::process::id()))
}

fn fixtures() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root().join("tests/fusion")).unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "fc"))
        .map(|p| format!("tests/fusion/{}", p.file_name().unwrap().to_string_lossy()))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    names
}

#[test]
fn chain_facts_match_the_hand_written_expectations() {
    let c = cache("facts");
    for f in fixtures() {
        let want = std::fs::read_to_string(root().join(f.replace(".fc", ".chains"))).unwrap();
        let out = fastc(&["explain", "resources", &f, "--facts"], None, &c);
        assert!(out.status.success(), "{f}: {}", String::from_utf8_lossy(&out.stderr));
        let got: String = stdout(&out).lines().filter(|l| l.starts_with("  chain line")).map(|l| format!("{l}\n")).collect();
        assert_eq!(got, want, "{f}");
    }
}

#[test]
fn fixtures_behave_the_same_fused_and_not() {
    let c = cache("behaviour");
    for f in fixtures() {
        let mut seen = None;
        for fusion in ["1", "0"] {
            for debug in [false, true] {
                let args = if debug { vec!["run", "--debug", &f] } else { vec!["run", &f] };
                let out = fastc(&args, Some(fusion), &c);
                assert!(out.status.success() && out.stderr.is_empty(), "{f} fusion={fusion} debug={debug}: {}",
                    String::from_utf8_lossy(&out.stderr));
                let got = stdout(&out);
                assert_eq!(seen.get_or_insert_with(|| got.clone()), &got, "{f} fusion={fusion} debug={debug}");
            }
        }
    }
}

#[test]
fn the_switch_decides_the_generated_c() {
    let c = cache("switch");
    let f = "tests/fusion/chains.fc";
    let fused = |fusion: Option<&str>, profile: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.current_dir(root()).args(["explain-c", f]).env("FASTC_CACHE", &c).env_remove("FASTC_OPT_PROFILE");
        if let Some(v) = fusion {
            cmd.env("FASTC_PIPELINE_FUSION", v);
        }
        if let Some(p) = profile {
            cmd.env("FASTC_OPT_PROFILE", p);
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        stdout(&out).matches("/* fused:").count()
    };
    // Nine fused functions, two specializations of `count_equal` and two
    // chains in `main`.
    assert_eq!(fused(None, None), 13);
    assert_eq!(fused(Some("0"), None), 0);
    assert_eq!(fused(None, Some("canonical")), 0);
    // The unsound setting also fuses the three chains kept only because a
    // stage can fail: at `*`, an index and `//`.
    assert_eq!(fused(Some("all"), None), 16);
}

#[test]
fn the_report_names_fused_and_kept_chains() {
    let c = cache("report");
    let f = "tests/fusion/chains.fc";
    let on = stdout(&fastc(&["explain", "resources", f], None, &c));
    for want in [
        "line 8    fused          `txs`        filter, map and sum in one loop: no temporary arrays",
        "a stage's array, kept: the map (step 1) can fail at *",
        "a stage's array, kept: the filter (step 1) calls a function",
        "fused chains: 13",
        "0 arrays by RI1",
    ] {
        assert!(on.contains(want), "missing `{want}` in\n{on}");
    }
    let off = stdout(&fastc(&["explain", "resources", f], Some("0"), &c));
    for want in [
        "a stage's array, not needed: filter, map and sum in one loop: no temporary arrays (RI1 is switched off) [removable: RI1]",
        "fused chains: 0",
    ] {
        assert!(off.contains(want), "missing `{want}` in\n{off}");
    }
    assert!(!off.contains("  fused  "), "{off}");
}

fn run(path: &Path, fusion: &str, debug: bool, c: &Path) -> Output {
    let p = path.to_str().unwrap();
    let args = if debug { vec!["run", "--debug", p] } else { vec!["run", p] };
    fastc(&args, Some(fusion), c)
}

#[test]
fn generated_record_chains_match_the_oracle() {
    let c = cache("oracle");
    let inputs = record_oracle::inputs();
    let chains = record_oracle::chains();
    assert_eq!((inputs.len(), chains.len()), (38, 13));
    let dir = root().join("target");
    let mut programs = Vec::new();
    for (batch, part) in inputs.chunks(19).enumerate() {
        let (source, expected, count) = record_oracle::success_program(part, &chains);
        let path = dir.join(format!("fusion-oracle-{}-{batch}.fc", std::process::id()));
        std::fs::write(&path, source).unwrap();
        programs.push((path, expected, count));
    }
    let mut compared = 0;
    for (path, expected, count) in &programs {
        for fusion in ["1", "0"] {
            for debug in [false, true] {
                let out = run(path, fusion, debug, &c);
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert!(out.status.success() && stderr.is_empty(), "{} fusion={fusion} debug={debug}: {stderr}", path.display());
                let got = stdout(&out);
                if got != *expected {
                    let at = got.lines().zip(expected.lines()).position(|(a, b)| a != b);
                    panic!("{} fusion={fusion} debug={debug}: first differing line {at:?}", path.display());
                }
                compared += count;
            }
        }
    }
    assert_eq!(compared, 38 * 13 * 4);
    for (path, _, _) in programs {
        std::fs::remove_file(path).unwrap();
    }
}

/// The first failure and its line, or what ran instead.
fn failure_of(path: &Path, fusion: &str, debug: bool, c: &Path) -> Result<String, String> {
    let out = run(path, fusion, debug, c);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.code() != Some(101) || stdout(&out) != "12345\n" {
        return Err(format!("exit {:?}, stdout {:?}, stderr {stderr}", out.status.code(), stdout(&out)));
    }
    Ok(stderr)
}

#[test]
fn first_failures_match_the_oracle() {
    let c = cache("failures");
    for (i, case) in record_oracle::failures().iter().enumerate() {
        let (source, failure, line) = record_oracle::failure_program(case);
        let path = root().join("target").join(format!("fusion-failure-{}-{i}.fc", std::process::id()));
        std::fs::write(&path, source).unwrap();
        let want = format!("{}:{line}: {}", path.file_name().unwrap().to_string_lossy(), failure.message);
        for fusion in ["1", "0"] {
            for debug in [false, true] {
                let got = failure_of(&path, fusion, debug, &c).unwrap_or_else(|e| panic!("{}: {e}", case.why));
                assert!(got.contains(&want), "{} fusion={fusion} debug={debug}: want `{want}`, got {got}", case.why);
            }
        }
        std::fs::remove_file(path).unwrap();
    }
}

/// Fusing the chain the facts keep, with `all`, changes its first failure,
/// and the oracle sees it: a wrong fact wouldn't go unnoticed.
#[test]
fn the_oracle_catches_an_unsound_fusion() {
    let c = cache("sabotage");
    let case = &record_oracle::failures()[0];
    let (source, failure, line) = record_oracle::failure_program(case);
    assert_eq!(failure.message, "integer overflow: 4611686018427387904 * 2");
    let path = root().join("target").join(format!("fusion-sabotage-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    for debug in [false, true] {
        let proven = failure_of(&path, "1", debug, &c).unwrap();
        assert!(proven.contains(&format!("{name}:{line}: {}", failure.message)), "{proven}");
        let unsound = failure_of(&path, "all", debug, &c).unwrap();
        assert!(!unsound.contains(&failure.message), "the unsound fusion kept the failure: {unsound}");
        assert!(unsound.contains(&format!("{name}:{line}: integer overflow: 9223372036854775806 + 4")), "{unsound}");
    }
    std::fs::remove_file(path).unwrap();
}
