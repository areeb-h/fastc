mod model;
mod progress;
use progress::Progress;
use model::{binary, Case, Expr, Op, Stage};
use super::{root, fastc_with_direct_tune};
use std::fmt::Write;

fn map(op: Op, n: i64) -> Stage {
    Stage::Map(binary(op, Expr::Input, Expr::Literal(n)))
}

// Small fixed PRNG, independent of the language runtime.
fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[derive(Clone, Copy, Debug)]
struct Mode {
    name: &'static str,
    symbolic: &'static str,
    pred: &'static str,
    simd: &'static str,
    wide: &'static str,
    flags: (&'static str, &'static str, &'static str, &'static str),
    layout_tune: (&'static str, &'static str),
}

const MODES: &[Mode] = &[
    Mode { name: "baseline", symbolic: "0", pred: "0", simd: "0", wide: "0", flags: ("0","0","0","0"), layout_tune: ("0","0") },
    Mode { name: "scalar", symbolic: "1", pred: "0", simd: "0", wide: "0", flags: ("0","0","0","0"), layout_tune: ("0","0") },
    Mode { name: "predicate", symbolic: "1", pred: "1", simd: "0", wide: "0", flags: ("0","0","0","0"), layout_tune: ("0","0") },
    Mode { name: "baseline SIMD", symbolic: "1", pred: "0", simd: "1", wide: "0", flags: ("0","0","0","0"), layout_tune: ("0","0") },
    Mode { name: "wide", symbolic: "1", pred: "0", simd: "1", wide: "1", flags: ("0","1","1","0"), layout_tune: ("0","0") },
    Mode { name: "max", symbolic: "1", pred: "0", simd: "1", wide: "1", flags: ("1","1","1","0"), layout_tune: ("0","0") },
    Mode { name: "direct AVX2", symbolic: "1", pred: "0", simd: "1", wide: "1", flags: ("0","1","1","0"), layout_tune: ("1","0") },
    Mode { name: "direct max tuned", symbolic: "1", pred: "0", simd: "1", wide: "1", flags: ("1","1","1","0"), layout_tune: ("1","1") },
    Mode { name: "mixed", symbolic: "1", pred: "0", simd: "1", wide: "1", flags: ("1","1","1","1"), layout_tune: ("0","0") },
];

fn run(mode: Mode, debug: bool, path: &str) -> std::process::Output {
    let args = if debug { vec!["run", "--debug", path] } else { vec!["run", path] };
    fastc_with_direct_tune(&args, true, Some(mode.symbolic), mode.pred, mode.simd,
        mode.wide, mode.flags, mode.layout_tune)
}

fn corpus() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut state = 0x4be9_d112_c5ac_7f31u64;
    let domains = [
        (0, 255), (-128, 127), (0, 65535), (-32768, 32767),
        (0, 4294967295), (-2147483648, 2147483647),
        (i64::MIN, i64::MAX),
    ];
    for (lo, hi) in domains {
        for len in 0..=33 {
            let values = (0..len).map(|i| match i {
                0 => lo,
                1 => hi,
                _ => {
                    let span = i128::from(hi) - i128::from(lo) + 1;
                    (i128::from(lo) + i128::from(next(&mut state)) % span) as i64
                }
            }).collect();
            let shift = (next(&mut state) % 21) as i64;
            let scale = (next(&mut state) % 5 + 1) as i64;
            let mut stages = vec![Stage::Filter(0, 1000), map(Op::Mul, scale),
                map(Op::Add, shift), Stage::Filter(0, 2000)];
            if len % 3 == 0 { stages.push(map(Op::Sub, shift)); }
            cases.push(Case { values, stages, seed: if len % 5 == 0 { -7 } else { 7 } });
        }
    }
    for len in 0..=33 {
        let values = (0..len).map(|i| match i % 4 {
            0 => i64::MIN, 1 => i64::MAX, _ => next(&mut state) as i64,
        }).collect();
        cases.push(Case { values, stages: vec![map(Op::Mod, 97), map(Op::Mul, 3),
            Stage::Filter(15, 200)], seed: 0 });
    }
    cases
}

#[test]
fn generated_integer_pipeline_oracle() {
    let cases = corpus();
    assert_eq!(cases.len(), 272);
    let mut progress = Progress::new("success", cases.len().div_ceil(68) * MODES.len() * 2);
    // Keep each generated translation unit bounded; one source is reused
    // across the execution matrix to make failures reproducible.
    for (batch, chunk) in cases.chunks(68).enumerate() {
        let mut source = String::from("fn main() {\n");
        let mut expected = String::new();
        for (i, case) in chunk.iter().enumerate() {
            source.push_str(&case.source(&format!("a{i}")));
            writeln!(expected, "{}", case.eval().expect("success corpus")).unwrap();
        }
        source.push_str("}\n");
        let path = root().join("target").join(format!("oracle-{}-{batch}.fc", std::process::id()));
        std::fs::write(&path, source).unwrap();
        // Bounded batches: distinct mode/profile pairs have independent outputs.
        // Join in matrix order so diagnostics and verification counts stay stable.
        let jobs: Vec<_> = MODES.iter().copied()
            .flat_map(|mode| [false, true].map(|debug| (mode, debug))).collect();
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
        for group in jobs.chunks(workers) {
            progress.start(&format!("batch {} | {} concurrent builds", batch + 1, group.len()));
            std::thread::scope(|scope| {
                let handles: Vec<_> = group.iter().map(|&(mode, debug)| {
                    let path = &path;
                    (mode, debug, scope.spawn(move || run(mode, debug, path.to_str().unwrap())))
                }).collect();
                for (mode, debug, handle) in handles {
                    let out = handle.join().expect("oracle build worker");
                    assert!(out.status.success(), "{mode:?} debug={debug} {}: {}", path.display(), String::from_utf8_lossy(&out.stderr));
                    assert!(out.stderr.is_empty(), "{mode:?} {}", String::from_utf8_lossy(&out.stderr));
                    let actual = String::from_utf8_lossy(&out.stdout);
                    if actual != expected {
                        let mismatch = actual.lines().zip(expected.lines()).position(|(a,b)| a != b);
                        panic!("{} debug={debug} batch={batch} local case={mismatch:?} source={}\nexpected={expected}\nactual={actual}", mode.name, path.display());
                    }
                    progress.verified(chunk.len());
                }
            });
        }
        std::fs::remove_file(path).unwrap();
    }
    progress.finish();
}

#[test]
fn integer_pipeline_failure_oracle() {
    let cases = [
        // Stage-major execution must report a later element's first-map
        // failure before an earlier element's second-map failure.
        Case { values: vec![i64::MIN, i64::MAX], stages: vec![map(Op::Add, 1), map(Op::Sub, 2)], seed: 0 },
        Case { values: vec![i64::MAX], stages: vec![Stage::Map(binary(Op::Sub,
            binary(Op::Add, Expr::Input, Expr::Literal(1)), Expr::Literal(1)))], seed: 0 },
        Case { values: vec![i64::MIN], stages: vec![map(Op::Mul, -1)], seed: 0 },
        Case { values: vec![1, 2, 3], stages: vec![Stage::Filter(0, 3)], seed: i64::MAX - 2 },
        Case { values: vec![1, 1, -1], stages: vec![map(Op::Add, 0)], seed: i64::MAX - 1 },
        Case { values: vec![1, 2, 3], stages: vec![Stage::Filter(0, 3), map(Op::Mul, 2)], seed: i64::MAX - 4 },
    ];
    let mut progress = Progress::new("failure", cases.len() * 3 * 2);
    for (i, case) in cases.iter().enumerate() {
        let failure = case.eval().expect_err("failure corpus");
        if i == 0 { assert_eq!(failure.stage, 0); }
        let source = format!("fn main() {{\n    print(12345)\n{}}}\n", case.source("a"));
        let line = source.lines().position(|s| s.contains("print(a")).unwrap() + 1;
        let path = root().join("target").join(format!("oracle-fail-{}-{i}.fc", std::process::id()));
        std::fs::write(&path, source).unwrap();
        let expected = format!("{}:{line}: integer overflow: {}", path.file_name().unwrap().to_string_lossy(), failure.op);
        for &mode in &[MODES[0], MODES[1], MODES[7]] {
            for debug in [false, true] {
                progress.start(&format!("failure case {} | {} | {}", i + 1, mode.name, if debug { "debug" } else { "release" }));
                let out = run(mode, debug, path.to_str().unwrap());
                let stderr = String::from_utf8_lossy(&out.stderr);
                assert_eq!(out.status.code(), Some(101), "{mode:?} {}: {stderr}", path.display());
                assert_eq!(String::from_utf8_lossy(&out.stdout), "12345\n");
                assert!(stderr.contains(&expected), "{mode:?} {} stage={} expected={expected} got={stderr}", path.display(), failure.stage);
                progress.verified(1);
            }
        }
        std::fs::remove_file(path).unwrap();
    }
    progress.finish();
}
