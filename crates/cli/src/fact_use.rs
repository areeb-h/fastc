//! The switches for the emitter's uses of the ownership facts (ADR 0067,
//! research controls): `FASTC_OWNERSHIP_BORROW`, loops reading their array
//! without a snapshot (O2), `FASTC_OWNERSHIP_MOVE`, moves at the last use
//! (O3), `FASTC_PIPELINE_FUSION`, pipelines as one loop (RI1), and
//! `FASTC_OWNERSHIP_REUSE`, a `map` or `filter` writing into its dead
//! source's storage (O4), `FASTC_BOUNDS_AFFINE`, range loops reading and
//! writing at affine indices without bounds checks,
//! `FASTC_OVERFLOW_BLOCKS`, integer sums checked once per block, and
//! `FASTC_NOALIAS`, `restrict` element pointers behind an overlap test
//! (all three ADR 0118), and `FASTC_LOOP_NEST`, two-level loop nests
//! checked once, `FASTC_BOUNDS_MASK`, indices masked into bounds, and
//! `FASTC_ELEMENT_COUNTERS`, array elements growing by literals checked
//! by one pass (all three ADR 0124), and `FASTC_RANGE_FACTS`, checks left
//! out on integer ranges and float bounds, and `FASTC_RANGE_LOOPS`, range
//! loops' plain indices and counters checked once (both ADR 0012; without
//! it only `FASTC_LOOP_NEST` copies loops, and the other loop switches act
//! only in its copies). `1` or unset: where the facts prove it safe,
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

/// The emitter's options, from the research switches.
pub(crate) fn emit_options() -> fastc_emit_c::EmitOptions {
    fastc_emit_c::EmitOptions {
        pipeline_layout: crate::optimization_flag("FASTC_PIPELINE_LAYOUT", true),
        ownership_borrow: mode("FASTC_OWNERSHIP_BORROW"),
        ownership_move: mode("FASTC_OWNERSHIP_MOVE"),
        pipeline_fusion: mode("FASTC_PIPELINE_FUSION"),
        ownership_reuse: mode("FASTC_OWNERSHIP_REUSE"),
        bounds_affine: mode("FASTC_BOUNDS_AFFINE"), overflow_blocks: mode("FASTC_OVERFLOW_BLOCKS"), noalias: mode("FASTC_NOALIAS"),
        loop_outline: crate::optimization_flag("FASTC_LOOP_OUTLINE", true), form_pointers: crate::optimization_flag("FASTC_FORM_POINTERS", true),
        loop_nest: mode("FASTC_LOOP_NEST"), bounds_mask: mode("FASTC_BOUNDS_MASK"),
        range_facts: mode("FASTC_RANGE_FACTS"), range_loops: mode("FASTC_RANGE_LOOPS"),
        element_counters: mode("FASTC_ELEMENT_COUNTERS"), if_chain_else: crate::optimization_flag("FASTC_IF_CHAIN_ELSE", true),
        string_match: crate::optimization_flag("FASTC_STRING_MATCH", true),
        tests: false,
        log_floor: crate::log_build::floor(),
        log_defaults: crate::log_build::defaults(),
        explain: false,
        force_resumable: force_resumable(),
        force_secret: force_secret(),
        no_entry: false,
    }
}

/// `FASTC_FORCE_RESUMABLE` (research controls only): `1` lowers every
/// function with a stackless frame, `yield` also suspends once at every
/// call (ADR 0107 section 10, the differential oracle for slice C1).
fn force_resumable() -> fastc_emit_c::ForceResumable {
    use fastc_emit_c::ForceResumable::*;
    if !cfg!(feature = "research-controls") {
        return Off;
    }
    match std::env::var("FASTC_FORCE_RESUMABLE").as_deref() {
        Err(_) | Ok("" | "0") => Off,
        Ok("1") => Lower,
        Ok("yield") => Yield,
        Ok(other) => {
            eprintln!("error: FASTC_FORCE_RESUMABLE is `{other}`; it must be 0, 1 or yield");
            std::process::exit(2);
        }
    }
}

/// `FASTC_FORCE_SECRET=1` (research controls only): every record, sum,
/// tuple, optional and error set is wiped as one holding a `Secret` is, so
/// each golden program tests that code (`crates/cli/tests/force_secret.rs`).
fn force_secret() -> bool {
    if !cfg!(feature = "research-controls") {
        return false;
    }
    match std::env::var_os("FASTC_FORCE_SECRET").unwrap_or_default().to_string_lossy().as_ref() {
        "" | "0" => false,
        "1" => true,
        other => {
            eprintln!("error: FASTC_FORCE_SECRET is `{other}`; it must be 0 or 1");
            std::process::exit(2);
        }
    }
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
