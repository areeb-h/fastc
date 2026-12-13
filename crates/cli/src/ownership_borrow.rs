//! `FASTC_OWNERSHIP_BORROW` (research controls): whether loops read their
//! array without a snapshot where the ownership facts prove it safe (ADR
//! 0067, O2). `1` or unset: on, except under the canonical profile; `0`:
//! off; `all`: every loop over a binding, with no proof, which is unsound
//! and exists only for the tests showing debug builds catch a wrong fact.
use fastc_emit_c::Borrowing;

pub(crate) fn mode() -> Borrowing {
    if cfg!(feature = "research-controls") && std::env::var("FASTC_OWNERSHIP_BORROW").as_deref() == Ok("all") {
        return Borrowing::Unproven;
    }
    if crate::optimization_flag("FASTC_OWNERSHIP_BORROW", true) { Borrowing::Proven } else { Borrowing::Off }
}
