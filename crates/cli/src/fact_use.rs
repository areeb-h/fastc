//! The switches for the emitter's uses of the ownership facts (ADR 0067,
//! research controls): `FASTC_OWNERSHIP_BORROW`, loops reading their array
//! without a snapshot (O2), `FASTC_OWNERSHIP_MOVE`, moves at the last use
//! (O3), `FASTC_PIPELINE_FUSION`, pipelines as one loop (RI1), and
//! `FASTC_OWNERSHIP_REUSE`, a `map` or `filter` writing into its dead
//! source's storage (O4), `FASTC_BOUNDS_AFFINE`, range loops reading and
//! writing at affine indices without bounds checks,
//! `FASTC_OVERFLOW_BLOCKS`, integer sums checked once per block, and
//! `FASTC_NOALIAS`, `restrict` element pointers behind an overlap test
//! (all three ADR 0118). `1` or unset: where the facts prove it safe,
//! except under the canonical profile; `0`: off; `all`: wherever the form
//! allows, with no proof, which is unsound and exists only for the tests
//! showing a wrong fact is caught, and is refused under the canonical
//! profile as `1` is.
use fastc_emit_c::FactUse;

pub(crate) fn mode(name: &str) -> FactUse {
    if cfg!(feature = "research-controls") && std::env::var(name).as_deref() == Ok("all") {
        if let Err(reason) = sabotage(std::env::var("FASTC_OPT_PROFILE").as_ref().map(String::as_str)) {
            eprintln!("error: {name}: {reason}");
            std::process::exit(2);
        }
        return FactUse::Unproven;
    }
    if crate::optimization_flag(name, true) { FactUse::Proven } else { FactUse::Off }
}

/// Whether `all` may be used under the given `FASTC_OPT_PROFILE`.
fn sabotage(profile: Result<&str, &std::env::VarError>) -> Result<(), &'static str> {
    match profile {
        Err(std::env::VarError::NotPresent) | Ok("auto") => Ok(()),
        Ok("canonical") => Err("explicit enable conflicts with canonical optimization profile"),
        _ => Err("FASTC_OPT_PROFILE must be auto or canonical"),
    }
}

#[test]
fn sabotage_is_refused_under_the_canonical_profile() {
    assert!(sabotage(Err(&std::env::VarError::NotPresent)).is_ok());
    assert!(sabotage(Ok("auto")).is_ok());
    assert!(sabotage(Ok("canonical")).is_err());
    assert!(sabotage(Ok("fast")).is_err());
}
