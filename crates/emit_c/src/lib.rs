//! Typed HIR -> C.
//!
//! Memory (M1 scheme; Perceus-style last-use moves come in M3):
//!   - every heap local owns one reference and is released when its scope ends
//!     (including on `return`, `break` and `continue`)
//!   - function parameters are borrowed; return values are owned
//!   - owned temporaries are released at the end of their statement, unless
//!     moved into a binding, an array, or a return value
//!   - array mutation goes through copy-on-write in the runtime
//!
//! Calls are materialized into temporaries in source order, so C's
//! unspecified argument order never changes behaviour. Every statement is
//! preceded by `#line`, and runtime checks carry their statement's .fc line.

mod byte_order;
mod anon;
pub mod continuation;
mod native_export;
mod runtime_capability;
pub use native_export::{emit_classifier_export, ExportError};
mod affine;
mod noalias;
mod outline;
mod nest;
mod mask;
mod incr;
mod ifchain;
mod keyed;
mod bounds;
mod c;
mod dispatch;
mod decimal;
mod each;
mod expr;
mod extern_call;
mod fail;
mod fallible;
mod facts;
mod frame;
mod frame_c;
mod task_call;
mod frame_reservation;
#[doc(hidden)]
pub use frame_reservation::finite_order as finite_frame_order;
pub use frame::ForceResumable;

/// The C name of function `f` (ADR 0107: its frame is `NAME__frame`).
pub fn c_function_name(f: &HFn) -> String {
    fn_name(f)
}
mod fuse;
mod interval;
mod loop_copy;
mod map;
mod matching;
mod own;
mod par;
mod reuse;
pub mod ops;
mod place;
mod record;
mod region;
mod stmt;
mod string_match;
mod text;
mod vector;
mod writer;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use fastc_check::hir::*;
use fastc_syntax::ast::FmtSpec;

use anon::Anon;
use c::*;

pub fn emit(prog: &HProgram, src_path: &str) -> String {
    emit_with_layout(prog, src_path, false)
}

pub fn emit_with_layout(prog: &HProgram, src_path: &str, pipeline_layout: bool) -> String {
    emit_with_options(prog, src_path, EmitOptions { pipeline_layout, ..EmitOptions::default() })
}

/// How the emitter uses one kind of ownership fact (ADR 0067).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum FactUse {
    /// Not at all: canonical lowering.
    #[default]
    Off,
    /// Where the facts prove it safe.
    Proven,
    /// Wherever the form allows, with no proof. Unsound: only for the
    /// tests showing that debug builds catch a wrong fact.
    Unproven,
}

#[derive(Clone, Copy, Default)]
pub struct EmitOptions {
    pub pipeline_layout: bool,
    /// Loops that read their array without a snapshot (O2).
    pub ownership_borrow: FactUse,
    /// Moves at the last use instead of retains (O3).
    pub ownership_move: FactUse,
    /// Pipelines ending in a reduction as one loop (RI1).
    pub pipeline_fusion: FactUse,
    /// A `map` or `filter` writing into its dead source's storage (O4).
    pub ownership_reuse: FactUse,
    /// Affine indices in range loops without bounds checks (ADR 0118).
    pub bounds_affine: FactUse,
    /// `restrict` element pointers behind a disjointness test (ADR 0118).
    pub noalias: FactUse,
    /// Integer sums in range loops checked once per block (ADR 0118).
    pub overflow_blocks: FactUse,
    /// A loop copy with `restrict` pointers as a function taking them as
    /// parameters (ADR 0124).
    pub loop_outline: bool,
    /// One `restrict` pointer per row of a matrix whose rows a loop
    /// writes, behind the test that they are apart (ADR 0124).
    pub form_pointers: bool,
    /// Two-level loop nests copied whole behind one test (ADR 0124).
    pub loop_nest: FactUse,
    /// Indices `x & m` (or held in a variable only ever so assigned)
    /// trusted behind a test of `m` (ADR 0124).
    pub bounds_mask: FactUse,
    /// Additions of literals to array elements, unchecked behind a pass
    /// over the elements (ADR 0124).
    pub element_counters: FactUse,
    /// Checks left out on integer ranges and float bounds (ADR 0012).
    pub range_facts: FactUse,
    /// Range loops' plain indices and counters checked once (ADR 0012).
    pub range_loops: FactUse,
    /// A default `else` for if-chains of literal assignments (ADR 0124).
    pub if_chain_else: bool,
    /// Restricted literal string classifiers and non-escaping substring views.
    pub string_match: bool,
    /// `main` runs the test function its first argument names (ADR 0052).
    pub tests: bool,
    /// std.log calls below this level are left out of the C, after
    /// checking (`fastc build --log`, ADR 0063 section 6); 0 keeps all.
    pub log_floor: i64,
    /// `#define`s for std/log.c's defaults from the project's `[log]`
    /// table, written before the std shims.
    pub log_defaults: &'static str,
    /// Comments only `fastc explain resources` reads: each array a chain's
    /// stage builds. Never set for a build.
    pub explain: bool,
    /// The research flag lowering every function as resumable (ADR 0107
    /// section 10); off for every build.
    pub force_resumable: ForceResumable,
    /// The research flag treating every record, sum, tuple, optional and
    /// error set as if it held a `Secret`, so the code that wipes them
    /// runs on every program; off for every build.
    pub force_secret: bool,
}

/// The headers and std shims, after the project's std.log defaults when
/// a shim may read them.
fn prelude(prog: &HProgram, options: EmitOptions) -> String {
    let defaults = if prog.shims.is_empty() { "" } else { options.log_defaults };
    extern_call::extern_prelude(prog, defaults)
}

pub fn emit_with_options(prog: &HProgram, src_path: &str, options: EmitOptions) -> String {
    emit_with_function_paths(prog, src_path, options, &HashMap::new())
}

/// Function declaration paths, keyed by HIR name (including specialized copies).
pub fn emit_with_function_paths(prog: &HProgram, src_path: &str, options: EmitOptions, paths: &HashMap<String, String>) -> String {
    emit_whole(prog, src_path, options, paths, false)
}

/// Research-only explain output with target-layout heap-frame bounds.
/// Kept out of the normal build/cache path.
pub fn emit_with_reservation_metadata(prog: &HProgram, src_path: &str, options: EmitOptions,
    paths: &HashMap<String, String>) -> String {
    emit_whole(prog, src_path, options, paths, true)
}

fn emit_whole(prog: &HProgram, src_path: &str, options: EmitOptions,
    paths: &HashMap<String, String>, frame_metadata: bool) -> String {
    let deciding = fastc_check::profile::phase("emit.string_match");
    let views = if options.string_match { string_match::read_only_decisions(prog) } else { Vec::new() };
    drop(deciding);
    let proving = fastc_check::profile::phase("emit.proofs");
    let proofs = Proofs::of(prog, options);
    drop(proving);
    let _p = fastc_check::profile::phase("emit.functions");
    emit_partition(prog, src_path, options, paths, Unit::Whole { frame_metadata }, &views, &proofs)
}

/// What one call of `emit_partition` writes: the whole program, with or
/// without the research frame metadata, or one experimental unit of it.
#[derive(Clone, Copy)]
enum Unit<'a> {
    Whole { frame_metadata: bool },
    Part { owners: &'a [usize], unit: usize },
}

/// What a move takes: a local, or one field of it.
type Moved = (LocalId, Option<usize>);

/// What the ownership facts, computed once per emission for this program,
/// prove: by address in `prog`, so they can't apply to other HIR.
#[derive(Clone, Default)]
struct Proofs {
    /// Loops that need no snapshot.
    loops: HashSet<usize>,
    /// Local reads that are moves.
    moves: HashSet<usize>,
    /// Per function, by its address, the locals with a proven move.
    moved_locals: HashMap<usize, Vec<LocalId>>,
    /// Per function, by its address, the fields of locals with one (O8).
    moved_parts: HashMap<usize, std::collections::BTreeSet<(LocalId, usize)>>,
    /// Per function, by number, the parameters it owns, by place.
    owned: Vec<Vec<bool>>,
    /// Chains to fuse, by their terminal's address.
    chains: HashSet<usize>,
    /// `map` and `filter` to reuse their source, by address.
    reuses: HashMap<usize, fastc_check::ownership::Form>,
    /// For `explain`, every chain's stages, by their address: the chain's
    /// index in its function's facts.
    stages: HashMap<usize, usize>,
    /// For `explain`, every `map` and `filter` that could reuse its
    /// source, by address: its index in its function's facts.
    candidates: HashMap<usize, usize>,
}

impl Proofs {
    fn of(prog: &HProgram, options: EmitOptions) -> Self {
        let borrow = options.ownership_borrow == FactUse::Proven;
        let moving = options.ownership_move == FactUse::Proven;
        let fusing = options.pipeline_fusion;
        let mut out = Self::default();
        let reusing = options.ownership_reuse;
        if !borrow && !moving && fusing == FactUse::Off && reusing == FactUse::Off && !options.explain {
            return out;
        }
        let facts = fastc_check::ownership::analyze(prog);
        if moving {
            // A worker writes no count, and a function value's dispatch and
            // entries are called through one pointer type (dispatch.rs).
            let mut lends = fastc_check::par_lift::worker_functions(prog);
            for e in prog.types.iter().filter_map(|t| t.entries.as_ref()) {
                lends[e.dispatch] = true;
                e.fns.iter().for_each(|&f| lends[f] = true);
            }
            out.owned = facts.fns.iter().enumerate()
                .map(|(i, ff)| ff.as_ref().filter(|_| !lends[i]).map(|ff| ff.owned.clone()).unwrap_or_default()).collect();
        }
        for (f, ff) in prog.fns.iter().zip(&facts.fns) {
            let Some(ff) = ff else { continue };
            if borrow {
                out.loops.extend(ff.loops.iter().filter(|l| !l.needs_snapshot()).map(|l| l.address));
            }
            if moving {
                let proven: Vec<_> = ff.moves.iter().filter(|m| m.rejected.is_none()).collect();
                out.moves.extend(proven.iter().map(|m| m.address));
                let parts = proven.iter().filter_map(|m| Some((m.local, m.field?))).collect();
                out.moved_parts.insert(f as *const HFn as usize, parts);
                let mut locals: Vec<LocalId> = proven.iter().filter(|m| m.field.is_none()).map(|m| m.local).collect();
                locals.sort_unstable();
                locals.dedup();
                out.moved_locals.insert(f as *const HFn as usize, locals);
            }
            let fuses = |c: &&fastc_check::ownership::ChainFact| match fusing {
                FactUse::Off => false,
                FactUse::Proven => c.kept.is_none(),
                FactUse::Unproven => c.kept.is_none() || c.kept_only_for_failure(),
            };
            out.chains.extend(ff.chains.iter().filter(fuses).map(|c| c.address));
            let reuses = |r: &&fastc_check::ownership::ReuseFact| match reusing {
                FactUse::Off => false,
                FactUse::Proven => r.rejected.is_none(),
                FactUse::Unproven => matches!(r.rejected, None | Some(fastc_check::ownership::NoReuse::Occurrences)),
            };
            out.reuses.extend(ff.reuses.iter().filter(reuses).map(|r| (r.address, r.form)));
            if options.explain {
                out.stages.extend(ff.chains.iter().enumerate().flat_map(|(i, c)| c.stage_addresses.iter().map(move |&a| (a, i))));
                out.candidates.extend(ff.reuses.iter().enumerate().map(|(i, r)| (r.address, i)));
            }
        }
        out
    }
}

/// Experimental independent translation units. Each unit declares its own functions and
/// emitted call targets, and defines only its assigned functions. The entry
/// wrapper belongs to exactly one unit. Not used by production builds.
pub fn emit_partitions(prog: &HProgram, src_path: &str, options: EmitOptions,
    paths: &HashMap<String, String>, owners: &[usize], count: usize) -> Option<Vec<String>> {
    if count == 0 || count > prog.fns.len() || owners.len() != prog.fns.len()
        || owners.iter().any(|&owner| owner >= count) || prog.main >= owners.len() {
        return None;
    }
    // Restrict emitted signatures to supported native layouts. Generic templates
    // are never emitted; specialized copies must share their template owner.
    fn supported(t: &Ty) -> bool {
        match t {
            Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Unit | Ty::Str => true,
            Ty::Record(_) | Ty::Sum(_) => true,
            Ty::Array(e) | Ty::Opt(e) => supported(e),
            Ty::Tuple(ts) => ts.iter().all(supported),
            Ty::Map(k, v) => supported(k) && supported(v),
            _ => false,
        }
    }
    // Every unit emits the same nominal definitions; reject unsupported fields.
    if prog.types.iter().filter(|t| !t.template).any(|t| t.variants.iter().any(|v|
        v.fields.iter().any(|(_, ty)| !supported(ty)))) {
        return None;
    }
    let templates: HashMap<_, _> = prog.fns.iter().enumerate()
        .filter(|(_, f)| f.instance == 0 && f.is_generic())
        .map(|(i, f)| (f.name.as_str(), owners[i])).collect();
    if prog.fns.iter().enumerate().any(|(i, f)| f.instance != 0 &&
        (f.is_generic() || templates.get(f.name.as_str()) != Some(&owners[i]))) {
        return None;
    }
    if prog.fns.iter().filter(|f| !f.is_generic()).any(|f| f.errs.as_ref().is_some_and(|es| es.iter().any(|e| !supported(e)))
        || !supported(&f.ret) || f.params.iter().any(|&p| !supported(&f.locals[p].ty))) {
        return None;
    }
    let views = if options.string_match { string_match::read_only_decisions(prog) } else { Vec::new() };
    let proofs = Proofs::of(prog, options);
    Some((0..count).map(|unit| emit_partition(prog, src_path, options, paths,
        Unit::Part { owners, unit }, &views, &proofs)).collect())
}

fn emit_partition(prog: &HProgram, src_path: &str, options: EmitOptions,
    paths: &HashMap<String, String>, unit: Unit<'_>,
    views: &[string_match::ViewDecision], proofs: &Proofs) -> String {
    let (partition, frame_metadata) = match unit {
        Unit::Whole { frame_metadata } => (None, frame_metadata),
        Unit::Part { owners, unit } => (Some((owners, unit)), false),
    };
    let mut g = Gen::new(prog, src_path, options, partition.is_some(), views);
    g.proofs = proofs.clone();
    g.fn_files = prog.fns.iter().map(|f| c_path(paths.get(&f.name).map_or(src_path, String::as_str))).collect();
    let mut protos = String::new();
    if partition.is_none() {
        // Functions that can suspend get stackless frames (ADR 0107, C1).
        // Separate translation units keep the direct lowering.
        g.resumable = fastc_check::suspension::lowering(prog, options.force_resumable != ForceResumable::Off)
            .iter().map(Option::is_some).collect();
        // A part's `__into` version needs no prototype across units, so
        // only whole programs write parts into their caller's buffer.
        g.writers = writer::fused_calls(prog);
        g.writers.retain(|i, _| !g.resumable[*i]);
        g.entry_types = dispatch::entry_types(prog, &g.resumable, &g.writers);
        for (i, f) in prog.fns.iter().enumerate().filter(|(_, f)| !f.is_generic()) {
            let _ = writeln!(protos, "static __attribute__((unused)) {};", g.signature(f));
            if g.writers.contains_key(&i) {
                let _ = writeln!(protos, "static __attribute__((unused)) {};", g.signature_into(f));
            }
            if g.resumable[i] {
                protos.push_str(&g.frame_prototypes(f));
            }
        }
    }
    let mut definitions: Vec<_> = prog.fns.iter().enumerate()
        .filter(|(_, f)| !f.is_generic()).collect();
    if partition.is_some() {
        definitions.retain(|(index, _)| partition.is_some_and(|(owners, unit)| owners[*index] == unit));
        definitions.sort_by_cached_key(|(_, f)| fn_name(f));
    }
    if partition.is_some() {
        for (index, _) in &definitions {
            g.referenced_functions.insert(*index);
            g.defined_functions.insert(*index);
        }
    }
    g.workers = fastc_check::par_lift::worker_functions(prog);
    let lifted = par::lifted_callers(prog);
    for (index, f) in definitions {
        // A lifted work function is in its caller's file (ADR 0117).
        let named = lifted.get(&index).map_or(&f.name, |&c| &prog.fns[c].name);
        g.path = c_path(paths.get(named).map_or(src_path, String::as_str));
        g.in_worker = g.workers.get(index).copied().unwrap_or(false);
        // An entry's match on its own parameter covers its own variant.
        g.in_entry = g.entry_types.iter().find(|(_, es)| es.contains(&index)).map(|(&id, _)| id);
        if g.entry_dispatch(index, f) {
            continue;
        }
        if g.resumable.get(index).copied().unwrap_or(false) {
            g.frame_parent = index;
            g.in_resumable = true;
            g.resumable_function(f);
            g.in_resumable = false;
            continue;
        }
        match g.writers.get(&index) {
            Some(&w) if writer::wraps(f, w) => {
                g.wrapper(f);
                g.function_into(f, w);
            }
            Some(&w) => {
                g.function(f);
                g.function_into(f, w);
            }
            None => g.function(f),
        }
    }
    g.in_entry = None;
    let http_init = if g.http_roots.is_empty() {
        ""
    } else {
        frame_reservation::http(prog, &g.http_roots, &g.frame_edges, &mut protos, &mut g.out);
        "    fc_http_init_costs();\n"
    };
    if frame_metadata && partition.is_none() {
        g.out.push_str(&frame_reservation::emit(prog, &g.resumable));
    }
    let main = &prog.fns[prog.main];
    // An error that reaches the end of `main` is printed with its trace.
    let owns_main = !partition.is_some_and(|(owners, unit)| owners[prog.main] != unit);
    // An error that reaches the end of `main`, or of a test, is printed with its trace.
    // An error whose type can't be shown is named by its type, as in
    // `assert … fails`'s report.
    let mut call = |f: &HFn| match &f.errs {
        Some(errs) if !errs.is_empty() => {
            let res = g.ctype(&Ty::Fail(Box::new(f.ret.clone()), errs.clone()));
            let d = g.desc(&error_of(errs));
            let unshown = prog.unshown_errors.get(&f.name).map_or(&[][..], Vec::as_slice);
            let mut named = String::new();
            for (k, name) in unshown.iter().enumerate() {
                let Some(name) = name else { continue };
                let text = g.str_lit(&format!("a value of type {name}, which can't be shown"));
                let report = format!("fc_trace_fail({}, &(FcStr *){{ {text} }});", g.desc(&Ty::Str));
                if errs.len() == 1 {
                    return format!("{res} r = {}();\n    if (r.tag != 0u) {report}", fn_name(f));
                }
                let _ = write!(named, "\n        if (r.u.err.tag == {k}u) {report}");
            }
            if named.is_empty() {
                return format!("{res} r = {}();\n    if (r.tag != 0u) fc_trace_fail({d}, &r.u.err);", fn_name(f));
            }
            format!("{res} r = {}();\n    if (r.tag != 0u) {{{named}\n        fc_trace_fail({d}, &r.u.err);\n    }}", fn_name(f))
        }
        _ => format!("{}();", fn_name(f)),
    };
    let run = if !owns_main {
        String::new()
    } else if options.tests {
        let mut cases = String::new();
        for f in prog.fns.iter().filter(|f| f.instance == 0) {
            let Some(index) = fastc_syntax::testing::test_index(&f.name) else { continue };
            let _ = write!(cases, "    case {index}: {{\n    {}\n    break;\n    }}\n", call(f).replace('\n', "\n    "));
        }
        format!("switch (fc_test_index) {{\n{cases}    default: return 2;\n    }}")
    } else {
        call(main)
    };
    if partition.is_some() {
        let mut required: Vec<_> = g.referenced_functions.iter().map(|&i| &prog.fns[i]).collect();
        required.sort_by_cached_key(|f| fn_name(f));
        for f in required { let _ = writeln!(protos, "extern {};", g.signature(f)); }
    }
    let types = format!("{}{}", extern_call::handle_defs(prog), g.types());
    if partition.is_some_and(|(owners, unit)| owners[prog.main] != unit) {
        return format!("{}#include \"fastc/rt.h\"\n\n{types}{}\n{protos}\n{}{}{}", prelude(prog, options), g.statics, g.par_defs, g.out, extern_call::extern_checks(prog));
    }
    let heap_free = partition.is_none() && !options.tests && runtime_capability::heap_free(prog);
        // std.process (ADR 0074) reads the arguments its shim is handed here.
    let wants_args = prog.shims.iter().any(|s| s.contains("fastc_process_set_args"));
    let (main_params, index) = if options.tests {
        ("int argc, char **argv", "    int fc_test_index = -1;\n    if (argc == 2) {\n        fc_test_index = 0;\n        for (const char *c = argv[1]; *c; c++) fc_test_index = fc_test_index * 10 + (*c - '0');\n    }\n")
    } else if wants_args {
        ("int argc, char **argv", "    fastc_process_set_args(argc, argv);\n")
    } else {
        ("void", "")
    };
    // A stack overflow names itself in every release program (stack.c);
    // debug builds leave it to AddressSanitizer.
    let release_init = if heap_free { "    fc_stack_guard_init();\n" } else { "    fc_stack_guard_init();\n    fc_rt_init_release();\n" };
    // Only a program with a function that can suspend includes the task
    // runtime, so every other program's C is what it was before C1.
    let tasks = if !g.http_roots.is_empty() {
        "#define FC_HTTP_FRAME_BUDGET 1\n#include \"fastc/task.h\"\n"
    } else if g.resumable.iter().any(|r| *r) { "#include \"fastc/task.h\"\n" } else { "" };
    let release_finish = if heap_free { "0" } else { "fc_rt_finish_release(0)" };
    // std.par's chunk functions call the work functions declared above.
    let par_out = format!("{}{}", g.par_defs, g.out);
    format!(
        "{}/* Generated by fastc {} from {}. */\n#include \"fastc/rt.h\"\n{tasks}\n{}{}\n{}\n{}\
#ifdef FC_DEBUG\n#define FC_DEBUG_ON true\n#else\n#define FC_DEBUG_ON false\n#endif\n\n\
int main({main_params}) {{\n    fc_out_init();\n{index}#ifdef FC_DEBUG\n    fc_rt_init(true);\n#else\n{release_init}#endif\n{http_init}    {run}\n#ifdef FC_DEBUG\n    return fc_rt_finish(0);\n#else\n    return {release_finish};\n#endif\n}}\n{}",
        prelude(prog, options),
        env!("CARGO_PKG_VERSION"),
        src_path,
        types,
        g.statics,
        protos,
        par_out,
        extern_call::extern_checks(prog),
    )
}

#[derive(Clone)]
struct V {
    c: String,
    /// An owned heap temporary registered in a frame (released at statement end unless taken).
    owned: bool,
}

impl V {
    fn plain(c: impl Into<String>) -> V {
        V { c: c.into(), owned: false }
    }
}

struct Gen<'a> {
    prog: &'a HProgram,
    pipeline_layout: bool,
    ownership_borrow: FactUse,
    ownership_move: FactUse,
    bounds_affine: FactUse,
    noalias: FactUse,
    noalias_helper: bool,
    /// Inside a function lowered as resumable (frame.rs), which gets no `restrict`.
    in_resumable: bool,
    /// Arrays read and written through `restrict` pointers in the current copy.
    restrict: Vec<(LocalId, String)>,
    /// Copies with `restrict` pointers become functions (outline.rs).
    loop_outline: bool,
    /// Functions made of loop copies so far.
    outlined: usize,
    /// A copy's C text is going to its function (outline.rs).
    outlining: bool,
    /// `restrict` pointers declared inside an outlined copy that its
    /// function takes as parameters instead: each with its array.
    outline_extra: Vec<(LocalId, String)>,
    /// One `restrict` pointer per index form of arrays whose forms are
    /// apart (noalias.rs): the array, the form's key and the pointer.
    form_ptrs: Vec<(LocalId, String, String)>,
    form_pointers: bool,
    loop_nest: FactUse,
    bounds_mask: FactUse,
    element_counters: FactUse,
    range_facts: FactUse,
    range_loops: FactUse,
    if_chain_else: bool,
    /// The last `if` of the chain being emitted, and the local it assigns.
    chain_tail: Option<(usize, LocalId)>,
    /// Bodies of the loops inside a nest's copy, by address (nest.rs).
    nest_ready: Vec<usize>,
    overflow_blocks: FactUse,
    proofs: Proofs,
    /// The current function's locals that may be moved: each has a debug
    /// flag, checked on every read.
    moved: HashSet<LocalId>,
    /// Reads of the current statement that are moves, by their C text,
    /// until `take` consumes them.
    pending_moves: HashMap<String, Moved>,
    /// The fields of locals the function moves out of them (O8).
    moved_parts: std::collections::BTreeSet<(LocalId, usize)>,
    /// Arguments of a builtin or `extern` call already read, because a
    /// later argument changes a `mut` variable: `expr` hands each back
    /// once instead of reading it again.
    read_early: Vec<(usize, V)>,
    string_match: bool,
    log_floor: i64,
    /// Per-emission summaries; never reused across different HIR programs.
    read_only_views: Vec<string_match::ViewDecision>,
    referenced_functions: std::collections::BTreeSet<usize>,
    /// Functions with an `__into` version (writer.rs), and how each writes.
    writers: HashMap<usize, writer::Writer>,
    /// The `__into` version being emitted, if one is.
    into: Option<writer::Writer>,
    defined_functions: std::collections::BTreeSet<usize>,
    path: String,
    /// Each function's file, as `#line` names it: where a lambda written
    /// in it reports a panic, wherever its body is compiled.
    fn_files: Vec<String>,
    statics: String,
    str_lits: HashMap<String, String>,
    /// The same, found by the address of a text the program shares (a
    /// constant's uses, ADR 0116), so a use costs no hashing of its
    /// bytes; each entry holds its text, so the address can't be reused.
    shared_lits: HashMap<usize, (std::sync::Arc<str>, String)>,
    ty_descs: HashMap<Ty, String>,
    /// `{}` of each map type: an immortal static (ADR 0098).
    empty_maps: HashMap<Ty, String>,
    /// `sort_by`'s comparison for each key type.
    key_cmps: HashMap<Ty, String>,
    /// `xs.sort()`'s typed sort for each element type (ADR 0110).
    sorts: HashMap<Ty, String>,
    /// Unnamed types (`T?`, error unions, results) by first use.
    anon: RefCell<Anon>,
    out: String,
    indent: usize,
    temp: usize,
    cur_line: usize,
    // per function
    names: Vec<String>,
    local_tys: Vec<Ty>,
    local_mut: Vec<bool>,
    /// Locals named `_x`, which the checker lets the program leave unread.
    local_unread: Vec<bool>,
    /// By-value secret parameters of the current non-resumable function,
    /// wiped on function exit without releasing caller-owned references.
    secret_params: Vec<String>,
    /// Immutable int locals known to be >= 0 here (from guards and ranges).
    /// `x - c` with such an x and a literal c >= 0 can't overflow, so it
    /// needs no check.
    nonneg: Vec<LocalId>,
    /// Bounds on immutable float locals (see `facts`).
    float_bounds: HashMap<LocalId, f64>,
    int_bounds: HashMap<LocalId, interval::Interval>,
    array_bounds: HashMap<LocalId, interval::Interval>,
    narrow: HashMap<LocalId, fastc_check::analysis::IntStorage>,
    /// Counters a loop copy adds to without checks (see `bounds`).
    counted: Vec<LocalId>,
    /// Indexes known to be in bounds here (see `bounds`).
    trusted: Vec<bounds::Trusted>,
    /// The same for affine indices, by the index expression's address
    /// (see `affine`).
    proven_idx: Vec<(LocalId, usize)>,
    /// Index arithmetic the guard proved can't overflow, by address.
    proven_ops: Vec<usize>,
    /// `FC_PROVEN`'s definition is in `statics`.
    proven_helper: bool,
    /// Arrays made unique before the enclosing loop (see `bounds`).
    unique: Vec<LocalId>,
    /// Owned heap values to release when each scope ends.
    scopes: Vec<Vec<(String, Ty)>>,
    /// Owned temporaries pending release at the end of the current statement.
    frames: Vec<Vec<(String, Ty)>>,
    /// Scope depth and frame depth at which each enclosing loop body starts.
    loops: Vec<(usize, usize)>,
    /// For each enclosing loop: the `switch`es open when its body began,
    /// and the label a `break` from inside a later `switch` jumps to (a C
    /// `break` there would only leave the `switch`), once one is needed.
    loop_exits: Vec<(usize, Option<String>)>,
    /// C `switch` statements open around the code being emitted.
    switches: usize,
    /// Static key tables written for `match` dispatch (keyed.rs), for
    /// their names.
    key_tables: usize,
    /// Debug registrations of arrays loops read without a snapshot, with
    /// the scope depth whose exit ends each.
    borrows: Vec<(usize, String)>,
    /// Regions entered and not yet left, outermost first (ADR 0067 O5).
    regions: Vec<region::ActiveRegion>,
    regions_entered: usize,
    /// The allocator for the `.copy()` the statement is about to emit.
    copy_into: Option<String>,
    ret: Ty,
    /// The current function's errors, if it can fail.
    errs: Option<Vec<Ty>>,
    /// Fallible blocks being emitted, innermost last: where a `?` or
    /// `fail` inside one goes instead of leaving the function.
    fail_targets: Vec<fallible::FailTarget>,
    /// Per function: lowered with a stackless frame (ADR 0107, C1).
    resumable: Vec<bool>,
    // Record actual heap child starts during emission, after specialization.
    frame_parent: usize,
    frame_edges: Vec<(usize, usize)>,
    http_roots: std::collections::BTreeSet<usize>,
    /// A resumable function's body is being emitted.
    frame_mode: bool,
    /// Resume points so far in the function being emitted.
    resumes: u32,
    /// The resumable function being emitted uses std.json's scratch
    /// stack: unwinding closes what it opened.
    scratch_unwind: bool,
    /// The resumable function being emitted: at each call, by address, the
    /// owned blocks to free if it is cancelled there.
    owned_blocks: HashMap<usize, Vec<LocalId>>,
    /// Blocks made for a call whose later arguments are still running
    /// (C value, element type): owned by nothing until the call, so
    /// unwinding frees them.
    pending_blocks: Vec<(String, String)>,
    force: ForceResumable,
    /// Every compound value is wiped as a secret (`EmitOptions::force_secret`).
    force_secret: bool,
    /// Function value types whose values hold their entry function, by
    /// type: the entries (`dispatch`).
    entry_types: HashMap<usize, Vec<usize>>,
    /// `zero_init_user` of each type met, once `entry_types` is known: a
    /// type held twice in another is walked once.
    zero_inits: std::cell::RefCell<HashMap<usize, Option<String>>>,
    /// The type whose entry the function being emitted is, if it is one.
    in_entry: Option<usize>,
    /// std.par (ADR 0117): each call's environment and chunk function,
    /// written after the prototypes; empty without a `par` call.
    par_defs: String,
    par_count: usize,
    /// Per function: a worker can run it (`par_lift::worker_functions`).
    workers: Vec<bool>,
    /// The function being emitted is one.
    in_worker: bool,
}

impl<'a> Gen<'a> {
    fn new(prog: &'a HProgram, src_path: &str, options: EmitOptions, canonical: bool,
        views: &[string_match::ViewDecision]) -> Self {
        Self {
            pipeline_layout: options.pipeline_layout,
            ownership_borrow: options.ownership_borrow,
            ownership_move: options.ownership_move,
            bounds_affine: options.bounds_affine,
            noalias: options.noalias,
            noalias_helper: false,
            in_resumable: false,
            restrict: Vec::new(),
            loop_outline: options.loop_outline,
            outlined: 0,
            outlining: false,
            outline_extra: Vec::new(),
            form_ptrs: Vec::new(),
            form_pointers: options.form_pointers,
            loop_nest: options.loop_nest,
            bounds_mask: options.bounds_mask,
            element_counters: options.element_counters,
            range_facts: options.range_facts, range_loops: options.range_loops,
            if_chain_else: options.if_chain_else,
            chain_tail: None,
            nest_ready: Vec::new(),
            overflow_blocks: options.overflow_blocks,
            proofs: Proofs::default(),
            moved: HashSet::new(),
            pending_moves: HashMap::new(),
            moved_parts: Default::default(),
            read_early: Vec::new(),
            string_match: options.string_match,
            log_floor: options.log_floor,
            read_only_views: views.to_vec(),
            referenced_functions: Default::default(),
            writers: HashMap::new(),
            into: None,
            defined_functions: Default::default(),
            prog,
            path: c_path(src_path),
            statics: String::new(),
            str_lits: HashMap::new(),
            shared_lits: HashMap::new(),
            ty_descs: HashMap::new(),
            empty_maps: HashMap::new(),
            key_cmps: HashMap::new(),
            sorts: HashMap::new(),
            anon: RefCell::new(Anon::with_canonical(canonical)),
            out: String::new(),
            indent: 0,
            temp: 0,
            cur_line: 0,
            fn_files: Vec::new(),
            names: Vec::new(),
            local_tys: Vec::new(),
            local_mut: Vec::new(),
            local_unread: Vec::new(),
            secret_params: Vec::new(),
            nonneg: Vec::new(),
            float_bounds: HashMap::new(),
            int_bounds: HashMap::new(),
            array_bounds: HashMap::new(),
            narrow: HashMap::new(),
            counted: Vec::new(),
            trusted: Vec::new(),
            proven_idx: Vec::new(),
            proven_ops: Vec::new(),
            proven_helper: false,
            unique: Vec::new(),
            scopes: Vec::new(),
            frames: Vec::new(),
            loops: Vec::new(),
            loop_exits: Vec::new(),
            switches: 0,
            key_tables: 0,
            borrows: Vec::new(),
            regions: Vec::new(),
            regions_entered: 0,
            copy_into: None,
            ret: Ty::Unit,
            errs: None,
            fail_targets: Vec::new(),
            resumable: vec![false; prog.fns.len()],
            frame_parent: 0,
            frame_edges: Vec::new(),
            http_roots: std::collections::BTreeSet::new(),
            frame_mode: false,
            entry_types: HashMap::new(),
            zero_inits: Default::default(),
            in_entry: None,
            resumes: 0,
            scratch_unwind: false,
            owned_blocks: HashMap::new(),
            pending_blocks: Vec::new(),
            force: options.force_resumable,
            force_secret: options.force_secret,
            par_defs: String::new(),
            par_count: 0,
            workers: Vec::new(),
            in_worker: false,
        }
    }
}

impl Gen<'_> {
    fn line(&mut self, s: impl AsRef<str>) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        // A statement may span several C lines, so checks carry their
        // statement's .fc line explicitly instead of relying on #line.
        // Only the whole token: a user's names always carry a suffix in C
        // (`FC_LOC_`, `FC_LOC_0`) and `c_str` never writes the token.
        let at = format!("__FILE__, {}", self.cur_line);
        push_located(&mut self.out, s.as_ref(), &at);
        self.out.push('\n');
    }

    fn src_line(&mut self, n: usize) {
        self.cur_line = n;
        if n > 0 {
            let _ = writeln!(self.out, "#line {n} {}", self.path);
        }
    }

    fn tmp(&mut self) -> String {
        self.temp += 1;
        format!("t{}", self.temp)
    }

    fn desc(&mut self, t: &Ty) -> String {
        match t {
            Ty::Int => "&fc_t_int".into(),
            Ty::Fixed(f) => format!("&fc_t_{}", f.name()),
            Ty::Float => "&fc_t_float".into(),
            Ty::Bool => "&fc_t_bool".into(),
            Ty::Str => "&fc_t_str".into(),
            Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => format!("&{}_ty", r.c),
            Ty::Opt(_) | Ty::Errs(_) | Ty::Tuple(_) => format!("&{}_ty", self.anon(t)),
            Ty::Decimal(_) | Ty::Array(_) | Ty::Map(..) => {
                if let Some(d) = self.ty_descs.get(t) {
                    return d.clone();
                }
                let shape = match t {
                    Ty::Map(k, v) => format!(".kind = FC_T_MAP, .key = {}, .elem = {}", self.desc(k), self.desc(v)),
                    Ty::Array(e) => format!(".kind = FC_T_ARR, .elem = {}", self.desc(e)),
                    Ty::Decimal(d) => format!(".kind = FC_T_DEC, .size = sizeof({}), .scale = {}", self.ctype(t), d.scale),
                    _ => unreachable!(),
                };
                let name = format!("ty{}", self.ty_descs.len());
                let _ = writeln!(self.statics, "static const FcType {name} = {{ {shape}, .drop = {} }}; /* {} */", t.needs_drop(), t.name());
                let d = format!("&{name}");
                self.ty_descs.insert(t.clone(), d.clone());
                d
            }
            _ => unreachable!(),
        }
    }

    /// `str_lit` for a text of the checked program, found by its address.
    fn shared_lit(&mut self, s: &std::sync::Arc<str>) -> String {
        let at = s.as_ptr() as usize;
        if let Some((_, name)) = self.shared_lits.get(&at) {
            return name.clone();
        }
        let name = self.str_lit(s);
        self.shared_lits.insert(at, (s.clone(), name.clone()));
        name
    }

    fn str_lit(&mut self, s: &str) -> String {
        if let Some(n) = self.str_lits.get(s) {
            return n.clone();
        }
        let name = format!("s{}", self.str_lits.len());
        // Not plain (its bytes aren't after it), so stored as an FcStrX
        // (ADR 0080, L1).
        let _ = writeln!(self.statics, "static FcStrX {name} = {{ {{ {{ -1 }}, {}, {} }}, 0, NULL }};", s.len(), c_str(s));
        let r = format!("(&{name}.s)");
        self.str_lits.insert(s.to_string(), r.clone());
        r
    }

    fn signature(&self, f: &HFn) -> String {
        self.signature_named(f, &fn_name(f))
    }

    /// `f`'s signature under another name.
    fn signature_named(&self, f: &HFn, name: &str) -> String {
        let params: Vec<String> = f
            .params
            .iter()
            // A parameter of type nothing, in a generic copy taking unit
            // for `T`, has no value to pass.
            .filter(|&&p| f.locals[p].ty != Ty::Unit)
            // A `mut` parameter is the caller's variable (ADR 0073).
            .map(|&p| format!("{}{} {}", self.ctype(&f.locals[p].ty), if f.locals[p].by_ref { " *" } else { "" }, local_name(f, p)))
            .collect();
        let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        let ret = match &f.errs {
            Some(errs) => Ty::Fail(Box::new(f.ret.clone()), errs.clone()),
            None => f.ret.clone(),
        };
        format!("{} {name}({params})", self.ctype(&ret))
    }

    // ------------------------------------------------------------ ownership
}

impl Gen<'_> {
    fn narrow_type(&self, id: LocalId) -> Option<(&'static str, &'static str)> {
        use fastc_check::analysis::IntStorage::*;
        Some(match self.narrow.get(&id)? {
            U8 => ("uint8_t", "&fc_t_byte"),
            I8 => ("int8_t", "&fc_t_i8"),
            U16 => ("uint16_t", "&fc_t_u16"),
            I16 => ("int16_t", "&fc_t_i16"),
            U32 => ("uint32_t", "&fc_t_u32"),
            I32 => ("int32_t", "&fc_t_i32"),
            I64 => return None,
        })
    }
}


/// Writes `s` with each `FC_LOC` that stands as a whole C token replaced
/// by `at`; `FC_LOC_0` or `MY_FC_LOC` stays as it is.
fn push_located(out: &mut String, s: &str, at: &str) {
    const TOKEN: &str = "FC_LOC";
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = s.as_bytes();
    let mut done = 0;
    for (i, _) in s.match_indices(TOKEN) {
        let end = i + TOKEN.len();
        let alone = (i == 0 || !ident(bytes[i - 1])) && bytes.get(end).is_none_or(|&b| !ident(b));
        if alone && i >= done {
            out.push_str(&s[done..i]);
            out.push_str(at);
            done = end;
        }
    }
    out.push_str(&s[done..]);
}

#[cfg(test)]
mod partition_tests {
    use super::*;
    fn checked(source: &str) -> HProgram {
        let (ast, diagnostics) = fastc_syntax::parse(source);
        assert!(diagnostics.is_empty());
        fastc_check::check(&ast, &fastc_syntax::SourceFile::new("test.fc", source)).unwrap()
    }

    #[test]
    fn entry_preserves_diagnostic_and_release_lifecycle() {
        let p = checked("fn main() { print(42, 43) }\n");
        let c = emit(&p, "test.fc");
        assert!(c.contains("#ifdef FC_DEBUG\n    fc_rt_init(true);\n#else\n    fc_stack_guard_init();\n    fc_rt_init_release();"));
        assert!(c.contains("#ifdef FC_DEBUG\n    return fc_rt_finish(0);\n#else\n    return fc_rt_finish_release(0);"));
    }

    #[test]
    fn scalar_entry_elides_release_heap_only() {
        let p = checked("fn square(x: int) -> int = x * x\nfn main() { print(square(42)) }\n");
        assert!(runtime_capability::heap_free(&p));
        let c = emit(&p, "test.fc");
        assert!(!c.contains("fc_rt_init_release();"));
        assert!(c.contains("#else\n    fc_stack_guard_init();\n#endif"));
        assert!(c.contains("fc_rt_init(true);"));
        assert!(c.contains("return 0;"));
        let p = checked("fn main() { print(1, 2) }\n");
        assert!(!runtime_capability::heap_free(&p));
        let p = checked("fn main() { print([1, 2]) }\n");
        assert!(!runtime_capability::heap_free(&p));
    }

    #[test]
    fn partition_defines_each_function_once() {
        let p = checked("fn value() -> int = 42\nfn main() { print(value()) }\n");
        let units = emit_partitions(&p, "test.fc", EmitOptions::default(),
            &HashMap::new(), &[0, 1], 2).unwrap();
        assert!(units[0].contains("value_fn(void) {"));
        assert!(!units[1].contains("value_fn(void) {"));
        assert!(units[1].contains("extern int64_t value_fn(void);"));
        assert!(!units[0].contains("int main(void) {"));
        assert!(units[1].contains("int main(void) {"));
    }

    #[test]
    fn partition_accepts_string_abi_and_rejects_invalid_owners() {
        let p = checked("fn value() -> str = \"hello\"\nfn main() { print(value()) }\n");
        assert!(emit_partitions(&p, "test.fc", EmitOptions::default(),
            &HashMap::new(), &[0, 1], 2).is_some());
        assert!(emit_partitions(&p, "test.fc", EmitOptions::default(),
            &HashMap::new(), &[0, 2], 2).is_none());
    }
}

