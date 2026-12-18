//! Running a test with parameters (ADR 0101): one process tries every
//! input from the seed; when one fails, a second process replays that
//! input alone, which shows its arguments.

use std::path::Path;

use super::{run_case, Case, Options, Outcome, Verdict};

/// The line std.property writes on stderr as each input starts.
const STARTED: &str = "\u{1}property-input ";

pub(super) fn run(bin: &Path, case: &Case, o: &Options) -> Outcome {
    let mut env = vec![("FASTC_PROPERTY_SEED", o.seed.to_string())];
    if let Some(n) = o.inputs {
        env.push(("FASTC_PROPERTY_INPUTS", n.to_string()));
    }
    let mut out = run_case(bin, case, o.timeout, &env);
    let (output, last) = started(&out.output);
    out.output = output;
    let (Verdict::Fail(_), Some(input)) = (&out.verdict, last) else { return out };
    env.push(("FASTC_PROPERTY_INPUT", input.to_string()));
    let replay = run_case(bin, case, o.timeout, &env);
    // A failure the input alone doesn't repeat, like too many skipped
    // inputs, has no input to show.
    if matches!(replay.verdict, Verdict::Fail(_)) {
        if let Some(args) = replay.output.lines().find_map(|l| l.strip_prefix("input: ")) {
            out.input = Some((args.to_string(), input + 1));
        }
    }
    out
}

/// The output without std.property's lines, and the last input started.
fn started(output: &str) -> (String, Option<u64>) {
    let mut kept = String::new();
    let mut last = None;
    for line in output.split_inclusive('\n') {
        match line.strip_prefix(STARTED) {
            Some(n) => last = n.trim_end().parse().ok().or(last),
            None => kept.push_str(line),
        }
    }
    (kept, last)
}

/// A seed for a run that wasn't given one: the clock and the process id,
/// mixed, within what `--seed` accepts.
pub(super) fn new_seed() -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut z = nanos ^ (u64::from(std::process::id()) << 32);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    (z ^ (z >> 31)) & i64::MAX as u64
}

#[cfg(test)]
mod tests {
    use super::started;

    #[test]
    fn progress_lines_are_left_out_and_the_last_is_the_input() {
        let (kept, last) = started("\u{1}property-input 0\nhello\n\u{1}property-input 1\npanic at a.fc:3\n");
        assert_eq!((kept.as_str(), last), ("hello\npanic at a.fc:3\n", Some(1)));
        assert_eq!(started("no inputs\n"), ("no inputs\n".to_string(), None));
    }
}
