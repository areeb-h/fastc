//! Progress events are independent of the oracle's semantic model.
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

// Internal gate transport, not a public compiler environment setting.
const GATE_PROGRESS: &str = "FASTC_GATE_PROGRESS";

#[derive(Debug, PartialEq, Eq)]
enum Event<'a> {
    Started { ordinal: usize, total: usize, label: &'a str },
    Verified { completed: usize, total: usize, comparisons: usize, elapsed: Duration },
}

fn render(event: Event<'_>) -> String {
    match event {
        Event::Started { ordinal, total, label } =>
            format!("[oracle {ordinal}/{total}] {label}"),
        Event::Verified { completed, total, comparisons, elapsed } =>
            format!("[oracle {completed}/{total}] PASS | {comparisons} comparisons verified | {:.2}s", elapsed.as_secs_f64()),
    }
}

// Separate append-only streams for the two independent tests. Gate reads
// these records, never Cargo's captured human-readable output.
struct Sink(Option<File>);

impl Sink {
    fn open(task: &str) -> Self {
        let Some(dir) = std::env::var_os(GATE_PROGRESS) else { return Self(None); };
        let path = PathBuf::from(dir).join(format!("{task}.tsv"));
        match OpenOptions::new().create_new(true).append(true).open(&path) {
            Ok(file) => Self(Some(file)),
            Err(e) => {
                eprintln!("oracle progress unavailable: {}: {e}", path.display());
                Self(None)
            }
        }
    }

    fn record(&mut self, line: &str) {
        if let Some(file) = &mut self.0 {
            if let Err(e) = file.write_all(line.as_bytes()) {
                eprintln!("oracle progress unavailable: {e}");
                self.0 = None;
            }
        }
    }
}

fn record(phase: &str, completed: usize, total: usize, comparisons: usize,
          elapsed: Duration, label: &str) -> String {
    // Labels are internal ASCII strings, never generated source or diagnostics.
    debug_assert!(!label.contains(['\t', '\n', '\r']));
    format!("1\t{phase}\t{completed}\t{total}\t{comparisons}\t{}\t{label}\n", elapsed.as_millis())
}

pub(super) struct Progress {
    total: usize,
    completed: usize,
    comparisons: usize,
    started: Instant,
    /// Runs started and not yet verified; several run at once.
    active: usize,
    sink: Sink,
}

impl Progress {
    pub(super) fn new(task: &str, total: usize) -> Self {
        Self { total, completed: 0, comparisons: 0, started: Instant::now(),
            active: 0, sink: Sink::open(task) }
    }

    pub(super) fn start(&mut self, label: &str) {
        assert!(self.completed + self.active < self.total);
        self.active += 1;
        self.sink.record(&record("running", self.completed, self.total,
            self.comparisons, self.started.elapsed(), label));
        eprintln!("{}", render(Event::Started {
            ordinal: self.completed + 1, total: self.total, label,
        }));
    }

    pub(super) fn verified(&mut self, comparisons: usize) {
        assert!(self.active > 0);
        self.active -= 1;
        self.completed += 1;
        self.comparisons += comparisons;
        let elapsed = self.started.elapsed();
        self.sink.record(&record("verified", self.completed, self.total,
            self.comparisons, elapsed, "-"));
        eprintln!("{}", render(Event::Verified {
            completed: self.completed, total: self.total,
            comparisons: self.comparisons, elapsed,
        }));
    }

    pub(super) fn finish(self) {
        assert_eq!(self.active, 0);
        assert_eq!(self.completed, self.total);
    }
}

#[test]
fn progress_plain_rendering() {
    assert_eq!(render(Event::Started { ordinal: 1, total: 72, label: "baseline" }),
        "[oracle 1/72] baseline");
    assert_eq!(render(Event::Verified { completed: 1, total: 72, comparisons: 68,
        elapsed: Duration::from_millis(1250) }),
        "[oracle 1/72] PASS | 68 comparisons verified | 1.25s");
}

#[test]
fn progress_wire_record() {
    assert_eq!(record("running", 0, 72, 0, Duration::from_millis(5), "baseline"),
        "1\trunning\t0\t72\t0\t5\tbaseline\n");
    assert_eq!(record("verified", 1, 72, 68, Duration::from_millis(1250), "-"),
        "1\tverified\t1\t72\t68\t1250\t-\n");
}

#[test]
#[should_panic]
fn progress_rejects_unstarted_completion() {
    Progress::new("invariant-test", 1).verified(68);
}
