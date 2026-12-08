//! Progress events are independent of the oracle's semantic model.
use std::time::{Duration, Instant};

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

pub(super) struct Progress {
    total: usize,
    completed: usize,
    comparisons: usize,
    started: Instant,
    active: bool,
}

impl Progress {
    pub(super) fn new(total: usize) -> Self {
        Self { total, completed: 0, comparisons: 0, started: Instant::now(), active: false }
    }

    pub(super) fn start(&mut self, label: &str) {
        assert!(!self.active && self.completed < self.total);
        self.active = true;
        eprintln!("{}", render(Event::Started {
            ordinal: self.completed + 1, total: self.total, label,
        }));
    }

    pub(super) fn verified(&mut self, comparisons: usize) {
        assert!(self.active);
        self.active = false;
        self.completed += 1;
        self.comparisons += comparisons;
        eprintln!("{}", render(Event::Verified {
            completed: self.completed, total: self.total,
            comparisons: self.comparisons, elapsed: self.started.elapsed(),
        }));
    }

    pub(super) fn finish(self) {
        assert!(!self.active);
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
#[should_panic]
fn progress_rejects_unstarted_completion() {
    Progress::new(1).verified(68);
}
