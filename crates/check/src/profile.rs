//! An opt-in profile of the compiler's own phases (ADR 0095): how long
//! each check and emission phase takes, one record per run of it. Off
//! unless the driver calls `enable`; then each `phase` guard records its
//! name and elapsed time when it ends. Off, a guard reads one thread-local
//! flag and nothing else, so ordinary builds pay nothing measurable.
use std::cell::{Cell, RefCell};
use std::time::Instant;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static RECORDS: RefCell<Vec<(&'static str, u128)>> = const { RefCell::new(Vec::new()) };
}

/// Start recording on this thread.
pub fn enable() {
    ON.with(|on| on.set(true));
}

/// The records since the last call, oldest first: each phase's name and
/// microseconds.
pub fn take() -> Vec<(&'static str, u128)> {
    RECORDS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

/// Times the phase `name` until the guard is dropped.
pub fn phase(name: &'static str) -> Phase {
    Phase { name, started: ON.with(|on| on.get()).then(Instant::now) }
}

pub struct Phase {
    name: &'static str,
    started: Option<Instant>,
}

impl Drop for Phase {
    fn drop(&mut self) {
        if let Some(started) = self.started {
            let micros = started.elapsed().as_micros();
            RECORDS.with(|r| r.borrow_mut().push((self.name, micros)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_only_when_enabled() {
        drop(phase("off"));
        assert!(take().is_empty());
        enable();
        drop(phase("a"));
        {
            let _b = phase("b");
        }
        let names: Vec<_> = take().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["a", "b"]);
        assert!(take().is_empty());
    }
}
