//! The switches for the emitter's uses of the ownership facts (ADR 0067,
//! research controls): `FASTC_OWNERSHIP_BORROW`, loops reading their array
//! without a snapshot (O2), and `FASTC_OWNERSHIP_MOVE`, moves at the last
//! use (O3). `1` or unset: where the facts prove it safe, except under
//! the canonical profile; `0`: off; `all`: wherever the form allows, with
//! no proof, which is unsound and exists only for the tests showing debug
//! builds catch a wrong fact.
use fastc_emit_c::FactUse;

pub(crate) fn mode(name: &str) -> FactUse {
    if cfg!(feature = "research-controls") && std::env::var(name).as_deref() == Ok("all") {
        return FactUse::Unproven;
    }
    if crate::optimization_flag(name, true) { FactUse::Proven } else { FactUse::Off }
}
