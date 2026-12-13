//! ADR 0067 RI1's oracle, extending ADR 0032's to records: generated
//! inputs and chains, expected results and first failures from the model,
//! never from the compiler. Each program runs fused and unfused, in debug
//! and release builds; the gate runs it under GCC and Clang.
pub mod model;
use model::{binding, Chain, Failure, Out, Stage, Terminal, Tx, DECLARATION};
use std::fmt::Write;

// Small fixed PRNG, independent of the language runtime.
fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

const NAMES: [&str; 3] = ["a", "b", "c"];

/// Lengths 0 to 33, then all rejected and all kept, with int64 limits in
/// `id` and `big`, the fields only compared, maxed or counted.
pub fn inputs() -> Vec<Vec<Tx>> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut out = Vec::new();
    let make = |len: usize, ok: Option<bool>, state: &mut u64| -> Vec<Tx> {
        (0..len).map(|i| {
            let r = next(state);
            Tx {
                id: match i % 11 { 5 => i64::MAX, 9 => i64::MIN, _ => i as i64 },
                amount: (r % 2001) as i64 - 1000,
                big: match i % 7 { 1 => i64::MAX, 4 => i64::MIN, _ => (next(state) >> 1) as i64 - (1 << 62) },
                ok: ok.unwrap_or(r >> 40 & 1 == 1),
                rate: (next(state) % 50) as f64 / 10.0,
                name: NAMES[(r >> 20) as usize % 3],
            }
        }).collect()
    };
    for len in 0..=33 {
        out.push(make(len, None, &mut state));
    }
    for (len, ok) in [(9, false), (17, false), (9, true), (17, true)] {
        out.push(make(len, Some(ok), &mut state));
    }
    out
}

/// Each terminal, over records, ints, floats and strings; the last one
/// has a stage that can fail, so it is kept, not fused.
pub fn chains() -> Vec<Chain> {
    use Stage::*;
    use Terminal::*;
    let c = |stages: Vec<Stage>, terminal| Chain { stages, terminal };
    vec![
        c(vec![Ok, Amount], Sum),
        c(vec![Ok, Rate], Sum),
        c(vec![Name, StrIs("b")], Count),
        c(vec![NotOk, Big], Max(i64::MIN)),
        c(vec![Big, Above(0)], Count),
        c(vec![Amount], Any(500)),
        c(vec![Ok, Amount], All(-900)),
        c(vec![IdBelow(10)], FindId(3)),
        c(vec![Named("a"), Bits], Add(7)),
        c(vec![Rate, FloatAbove(1.0)], Count),
        c(vec![Ok, Named("c"), Amount, Above(0)], Sum),
        c(vec![Ok], Count),
        c(vec![Times(3)], Sum),
    ]
}

/// A program printing every chain over every input, and its expected
/// output. Panics if a case fails: these are the success corpus.
pub fn success_program(inputs: &[Vec<Tx>], chains: &[Chain]) -> (String, String, usize) {
    let mut source = format!("{DECLARATION}\nfn main() {{\n");
    let mut expected = String::new();
    let mut count = 0;
    for (i, input) in inputs.iter().enumerate() {
        let name = format!("a{i}");
        source.push_str(&binding(&name, input));
        for (j, chain) in chains.iter().enumerate() {
            let out = chain.eval(input).unwrap_or_else(|f| panic!("input {i} chain {j} fails: {}", f.message));
            match out {
                Out::Line(line) => {
                    source.push_str(&chain.source(&name, None));
                    writeln!(expected, "{line}").unwrap();
                }
                Out::Float(f) => {
                    source.push_str(&chain.source(&name, Some(f)));
                    writeln!(expected, "true").unwrap();
                }
            }
            count += 1;
        }
    }
    source.push_str("}\n");
    (source, expected, count)
}

pub struct FailureCase {
    pub why: &'static str,
    pub input: Vec<Tx>,
    pub chain: Chain,
}

fn tx(amount: i64, big: i64, ok: bool) -> Tx {
    Tx { id: 0, amount, big, ok, rate: 0.0, name: "a" }
}

pub fn failures() -> Vec<FailureCase> {
    let m = i64::MAX;
    vec![
        FailureCase {
            // Stage by stage, the map fails at the third element before the
            // sum runs; element by element, the sum would fail first, at
            // the second. Why a chain with a stage that can fail is kept.
            why: "a map failing later than the sum",
            input: vec![tx(4611686018427387903, 0, true), tx(2, 0, true), tx(4611686018427387904, 0, true)],
            chain: Chain { stages: vec![Stage::Times(2)], terminal: Terminal::Sum },
        },
        FailureCase {
            why: "a sum failing at a known element",
            input: vec![tx(0, m - 5, true), tx(0, 3, true), tx(0, 7, false), tx(0, 10, true), tx(0, 1, true)],
            chain: Chain { stages: vec![Stage::Ok, Stage::Big], terminal: Terminal::Sum },
        },
        FailureCase {
            why: "a reduce failing below the minimum",
            input: vec![tx(0, i64::MIN, true), tx(0, 5, false), tx(0, -1, true)],
            chain: Chain { stages: vec![Stage::Ok, Stage::Big], terminal: Terminal::Add(0) },
        },
    ]
}

/// A program printing a sentinel, then the failing chain; the expected
/// first failure and the line it reports.
pub fn failure_program(case: &FailureCase) -> (String, Failure, usize) {
    let failure = case.chain.eval(&case.input).expect_err(case.why);
    let source = format!("{DECLARATION}\nfn main() {{\n    print(12345)\n{}{}}}\n", binding("a", &case.input), case.chain.source("a", None));
    let line = source.lines().position(|l| l.contains("print(a")).unwrap() + 1;
    (source, failure, line)
}
