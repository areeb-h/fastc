//! Each function's execution class (ADR 0107 section 12, slice C1):
//! Resumable functions, the chain of calls that makes each one resumable,
//! and the bytes of its frame. Direct functions are listed as before, with
//! nothing added.
//!
//! The frame's size is the C compiler's: the C explained is compiled once
//! more as a probe whose `main` prints `sizeof` of each frame and runs none
//! of the program. When the probe can't be built the size is left out.
use fastc_check::hir::HProgram;
use fastc_check::ownership::dump;
use fastc_check::suspension::{self, Reason};
use std::collections::HashMap;

pub(super) struct Execution {
    /// Declared names, from this function to the one that sleeps; empty
    /// under the research flag that lowers every function.
    pub chain: Vec<String>,
    pub frame_bytes: Option<usize>,
}

/// The program's Resumable functions, by index.
pub(super) fn of(prog: &HProgram, c: &str) -> HashMap<usize, Execution> {
    let force = crate::emit_options().force_resumable != fastc_emit_c::ForceResumable::Off;
    let reasons = suspension::lowering(prog, force);
    if reasons.iter().all(Option::is_none) {
        return HashMap::new();
    }
    let sizes = frame_sizes(c).unwrap_or_default();
    reasons.iter().enumerate().filter_map(|(i, r)| {
        r.as_ref()?;
        let chain = match r { Some(Reason::Forced) => Vec::new(), _ => suspension::chain(&reasons, i).iter().map(|&f| dump::function_name(&prog.fns[f])).collect() };
        Some((i, Execution { chain, frame_bytes: sizes.get(&fastc_emit_c::c_function_name(&prog.fns[i])).copied() }))
    }).collect()
}

/// One line for the text report.
pub(super) fn text(e: &Execution) -> String {
    let mut line = "  execution: resumable".to_string();
    if !e.chain.is_empty() {
        line.push_str(&format!(" ({}, which suspends)", e.chain.join(" -> ")));
    }
    if let Some(bytes) = e.frame_bytes {
        line.push_str(&format!("; frame {bytes} bytes"));
    }
    line
}

/// The `execution` member of the JSON report.
pub(super) fn json(e: &Execution) -> String {
    let chain: Vec<String> = e.chain.iter().map(|n| crate::symbols_cli::quote(n)).collect();
    format!(",\"execution\":{{\"class\":\"resumable\",\"chain\":[{}],\"frame_bytes\":{}}}",
        chain.join(","), e.frame_bytes.map_or("null".to_string(), |b| b.to_string()))
}

/// The size of every frame in `c`, by function C name, from a probe built
/// with the C compiler.
fn frame_sizes(c: &str) -> Option<HashMap<String, usize>> {
    let frames: Vec<&str> = c.lines().filter_map(|l| l.strip_prefix("typedef struct ")?.strip_suffix("__frame {")).collect();
    let mut probe = c.replacen("\nint main(", "\nint fastc_explained_main(", 1);
    probe.push_str("\nint main(void) {\n");
    for f in &frames {
        probe.push_str(&format!("    printf(\"{f} %zu\\n\", sizeof({f}__frame));\n"));
    }
    probe.push_str("    return 0;\n}\n");
    crate::prepare_cache().ok()?;
    let dir = crate::cache_dir().join("explain-frames");
    std::fs::create_dir_all(&dir).ok()?;
    let exe = dir.join(format!("{:016x}", crate::hash_of(&probe)));
    crate::build_c(&probe, crate::Mode::Fast, &exe).ok()?;
    let out = std::process::Command::new(&exe).output().ok()?;
    let _ = std::fs::remove_file(&exe);
    out.status.success().then_some(())?;
    Some(String::from_utf8_lossy(&out.stdout).lines()
        .filter_map(|l| { let (n, b) = l.split_once(' ')?; Some((n.to_string(), b.parse().ok()?)) }).collect())
}
