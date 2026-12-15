//! ADR 0095: with FASTC_TIMING_FILE set, the compiler records its own
//! checking and emission phases beside the coarse ones; profiling never
//! changes what it produces, and without the variable nothing is written.
use std::{fs, path::Path, process::Command};

fn explain(dir: &Path, file: &str, timing: Option<&Path>) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.arg("explain-c").arg(dir.join(file)).env_remove("FASTC_TIMING_FILE");
    if let Some(t) = timing {
        cmd.env("FASTC_TIMING_FILE", t);
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The phases in the file, in order, each line checked to be
/// `pid<TAB>phase<TAB>microseconds`.
fn phases(timing: &Path) -> Vec<String> {
    fs::read_to_string(timing).unwrap().lines().map(|line| {
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "{line}");
        assert!(fields[0].parse::<u32>().is_ok(), "{line}");
        assert!(fields[2].parse::<u128>().is_ok(), "{line}");
        fields[1].to_owned()
    }).collect()
}

#[test]
fn phases_are_recorded_in_order_without_changing_the_output() {
    let dir = std::env::temp_dir().join(format!("fastc-phase-profile-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("one.fc"), "fn twice(xs: [int]) -> [int] = xs.map(x => x * 2)\n\nfn main() {\n    print(twice([1, 2, 3]))\n}\n").unwrap();
    fs::write(dir.join("lib.fc"), "export fn value() -> int = 42\n").unwrap();
    fs::write(dir.join("main.fc"), "import lib\n\nfn main() {\n    print(lib.value())\n}\n").unwrap();
    for (file, first) in [("one.fc", "check.collect"), ("main.fc", "module_load")] {
        let timing = dir.join(format!("{file}.tsv"));
        let plain = explain(&dir, file, None);
        assert!(!timing.exists());
        assert_eq!(explain(&dir, file, Some(&timing)), plain, "profiling changed the C of {file}");
        let got = phases(&timing);
        let want = [first, "check.collect", "check.bodies", "check.generic", "check.specialize", "check.defunc",
            "check.refusals", "frontend", "emit.string_match", "ownership.analyze", "emit.proofs", "emit.functions", "emit"];
        let want: Vec<&str> = if first == "check.collect" { want[1..].to_vec() } else { want.to_vec() };
        assert_eq!(got, want, "{file}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
