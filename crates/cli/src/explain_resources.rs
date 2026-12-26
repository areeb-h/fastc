//! `fastc explain resources` (ADR 0067, slices O1 to O6, experimental): every
//! retain, release, copy and new managed value in the generated C, and
//! every owned block allocated, moved and freed, with the reason the
//! ownership facts give for it. Observational only: the C
//! explained is the C `fastc build` would compile.
use crate::symbols_cli::quote;
use fastc_check::hir::{HFn, HProgram, HStmt, HStmtKind, LocalId, Ty};
use fastc_check::visit::by_ref::{walk_block, Node};
use fastc_check::ownership::{self, dump, Analysis, FnFacts, MoveFact};
use fastc_emit_c::ops::{binding_of, Op, OpKind};
use std::collections::HashMap;
use std::fmt::Write;

mod execution;
mod layout;
mod sql;

const USAGE: &str = "usage: fastc explain resources <file.fc> [--json | --facts]\n       fastc explain layout <file.fc> [Type] [--json]\n       fastc explain sql <file.fc> [--json]";

pub(crate) fn run(args: &[String]) -> i32 {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return 0;
    }
    if args.first().map(String::as_str) == Some("layout") {
        return layout::run(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("sql") {
        return sql::run(&args[1..]);
    }
    let (Some("resources"), Some(file)) = (args.first().map(String::as_str), args.get(1)) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let format = match args.get(2).map(String::as_str) {
        None => Format::Text,
        Some("--json") => Format::Json,
        Some("--facts") => Format::Facts,
        Some(_) => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    if args.len() > 3 {
        eprintln!("{USAGE}");
        return 2;
    }
    let (path, _, prog, c, own) = match checked(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let facts = ownership::analyze(&prog);
    let out = match format {
        Format::Facts => dump::facts(&prog, &facts, &|i| shown(&prog, &own, i)) + &block_facts(&prog, &own),
        _ => {
            let ops = fastc_emit_c::ops::scan(&prog, &c);
            let execution = execution::of(&prog, &c);
            let report = explain(&prog, &facts, &ops, &own, &execution);
            if format == Format::Json { json(&path, &prog, &report, &execution) } else { text(&path, &prog, &report, &execution) }
        }
    };
    print!("{out}");
    0
}

/// `file` checked, with its path, source, program, the C it compiles to
/// and which functions are its own; or the exit code after reporting
/// why not.
type Checked = (String, String, HProgram, String, Vec<bool>);

fn checked(file: &str) -> Result<Checked, i32> {
    let (path, src) = crate::read_source(file)?;
    let parsed = fastc_syntax::parser::parse_module(&src);
    if crate::has_modules(&parsed) {
        // A library module is explained as a program that does nothing
        // with it: an empty `main` after its last line, left out below.
        let library = parsed.2.is_empty() && !crate::module_cli::needs_main(&path, &parsed);
        let (whole, parsed) = if library {
            let whole = format!("{src}\nfn main() {{\n}}\n");
            let parsed = fastc_syntax::parser::parse_module(&whole);
            (whole, parsed)
        } else {
            (src.clone(), parsed)
        };
        let (prog, c, mut own) = crate::module_cli::automatic_explained(&path, &whole, parsed).expect("module entry")?;
        if library {
            own[prog.main] = false;
        }
        return Ok((path, src, prog, c, own));
    }
    let sf = fastc_syntax::SourceFile::new(path.clone(), src.clone());
    match crate::check_parsed(&sf, parsed) {
        Ok(prog) => {
            let c = fastc_emit_c::emit_with_options(&prog, &path, fastc_emit_c::EmitOptions { explain: true, ..crate::emit_options() });
            let own = vec![true; prog.fns.len()];
            Ok((path, src, prog, c, own))
        }
        Err(d) => {
            crate::report(&sf, &d);
            Err(1)
        }
    }
}

/// The program's own functions: those of the entry file, without the
/// dispatch functions defunctionalization adds (they have no line).
fn shown(prog: &HProgram, own: &[bool], index: usize) -> bool {
    own[index] && prog.fns[index].line > 0
}

#[derive(PartialEq, Eq)]
enum Format {
    Text,
    Json,
    Facts,
}

/// The slice of ADR 0067 that could remove an operation.
#[derive(Clone, Copy)]
enum Removable {
    /// O2: a read-only borrow needs no reference.
    O2,
    /// O3: the last use can move instead of sharing.
    O3,
    /// RI1: fusing the chain builds no temporary array.
    RI1,
    /// O4: the result can use its source's storage.
    O4,
}

struct Entry {
    op: Op,
    subject: Option<String>,
    reason: String,
    removable: Option<Removable>,
}

struct FnReport<'a> {
    index: usize,
    facts: &'a FnFacts,
    entries: Vec<Entry>,
}

fn explain<'a>(prog: &HProgram, facts: &'a ownership::Facts, ops: &[Op], own: &[bool],
    execution: &HashMap<usize, execution::Execution>) -> Vec<FnReport<'a>> {
    let mut reports = Vec::new();
    let blocks = fastc_check::linear::facts(prog);
    for (index, f) in prog.fns.iter().enumerate() {
        let Some(ff) = &facts.fns[index] else { continue };
        if !shown(prog, own, index) {
            continue;
        }
        let fops: Vec<&Op> = ops.iter().filter(|o| o.function == index).collect();
        // Which fact each marked array belongs to (`chain 2`, `reuse 0`);
        // the marks aren't listed.
        let stages: HashMap<&str, (&str, usize)> = fops.iter().filter(|o| o.kind == OpKind::Stage)
            .filter_map(|o| {
                let (kind, i) = o.operand.split_once(' ')?;
                Some((o.target.as_deref()?, (kind, i.parse().ok()?)))
            }).collect();
        let fops: Vec<&Op> = fops.into_iter().filter(|o| o.kind != OpKind::Stage).collect();
        let managed_params = f.params.iter().any(|&p| f.locals[p].ty.needs_drop());
        let moved = block_moves(f, index, blocks[index].as_ref());
        if fops.is_empty() && !managed_params && moved.is_empty() && !execution.contains_key(&index) {
            continue;
        }
        let mut temps: HashMap<&str, (String, usize)> = HashMap::new();
        let mut entries = Vec::new();
        let regions = regions(f);
        for (i, op) in fops.iter().enumerate() {
            let subject = match op.kind {
                OpKind::Region => Some(region_name(&op.operand).to_string()),
                OpKind::Copy => None,
                OpKind::BlockAlloc => op.target.as_deref().and_then(|t| binding_of(f, t)).map(|id| f.locals[id].name.clone()),
                _ => binding_of(f, &op.operand).map(|id| f.locals[id].name.clone()),
            };
            let (mut reason, removable) = reason(prog, f, ff, &fops, i, &stages, &mut temps);
            let mut op = (*op).clone();
            // A temporary belongs to the statement that made it, even when
            // its release follows a loop's body.
            if let (OpKind::Release, Some((_, line))) = (op.kind, temps.get(op.operand.as_str())) {
                op.line = *line;
            }
            if op.kind == OpKind::Release {
                let binding = binding_of(f, &op.operand);
                if let Some(r) = regions.iter().find(|r| r.lines.contains(&op.line) && binding.is_none_or(|b| r.inner.contains(&b))) {
                    if let Some(rest) = reason.strip_prefix("frees ") {
                        reason = format!("releases {rest}");
                    }
                    let _ = write!(reason, "; its memory goes back when region `{}` ends", r.name);
                }
            }
            entries.push(Entry { op, subject, reason, removable });
        }
        if !moved.is_empty() {
            entries.extend(moved);
            entries.sort_by_key(|e| e.op.line);
        }
        reports.push(FnReport { index, facts: ff, entries });
    }
    reports
}

/// The linear check's facts (ADR 0067, O6): each block used up, and the
/// state of each block in scope at every way out of a function.
fn block_facts(prog: &HProgram, own: &[bool]) -> String {
    let mut out = String::new();
    for (i, facts) in fastc_check::linear::facts(prog).iter().enumerate() {
        let Some(facts) = facts.as_ref().filter(|_| shown(prog, own, i)) else { continue };
        let f = &prog.fns[i];
        let _ = writeln!(out, "blocks in fn {}", dump::function_name(f));
        for (line, b, how) in &facts.events {
            let _ = writeln!(out, "  line {line}: `{}` {how}", f.locals[*b].name);
        }
        for e in &facts.exits {
            let held: Vec<String> = e.held.iter().map(|(b, s)| format!("`{}` {s}", f.locals[*b].name)).collect();
            let held = if held.is_empty() { "no blocks in scope".to_string() } else { held.join(", ") };
            let _ = writeln!(out, "  exit at line {} ({}): {held}", e.line, e.way);
        }
    }
    out
}

/// The blocks `f` hands on without freeing, which leave no operation in
/// the C: assigned, returned or passed to a function that takes them.
fn block_moves(f: &HFn, function: usize, facts: Option<&fastc_check::linear::BlockFacts>) -> Vec<Entry> {
    let Some(facts) = facts else { return Vec::new() };
    facts.events.iter().filter(|(_, _, how)| how != "freed").map(|(line, b, how)| Entry {
        op: Op { function, line: *line, kind: OpKind::Move, call: String::new(), target: None, operand: String::new(), snapshot: false, cancel: false },
        subject: Some(f.locals[*b].name.clone()),
        reason: format!("the block is {how}; it has one owner, so nothing is counted or copied"),
        removable: None,
    }).collect()
}

/// A region in a function: its lines and the locals its body declares.
struct RegionSpan {
    name: String,
    lines: std::ops::RangeInclusive<usize>,
    inner: Vec<LocalId>,
}

/// The function's regions, innermost first, so a release is credited to
/// the region that frees it.
fn regions(f: &HFn) -> Vec<RegionSpan> {
    let mut out = Vec::new();
    walk_block(&f.body, &mut |n| {
        let Node::Stmt(HStmt { kind: HStmtKind::Region { name, body, .. }, line, .. }) = n else { return };
        let (mut last, mut inner) = (*line, Vec::new());
        walk_block(body, &mut |n| {
            let Node::Stmt(s) = n else { return };
            last = last.max(s.line);
            match &s.kind {
                HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. } => inner.push(*local),
                HStmtKind::ForRange { var: Some(v), .. } | HStmtKind::ForArray { var: Some(v), .. } => inner.push(*v),
                _ => {}
            }
        });
        out.push(RegionSpan { name: name.clone(), lines: *line..=last, inner });
    });
    out
}

/// Why a chain's stage built its array.
fn chain_temporary(c: &ownership::ChainFact) -> (String, Option<Removable>) {
    match c.kept {
        None => (format!("a stage's array, not needed: {} (RI1 is switched off)", dump::chain_reason(c)), Some(Removable::RI1)),
        Some(_) => (format!("a stage's array, kept: {}", dump::chain_reason(c)), None),
    }
}

/// The reuse whose shared-only path `ops[i]` is: the array it builds then,
/// or the release of the source it replaces.
fn fallback<'o>(ops: &[&'o Op], i: usize) -> Option<&'o Op> {
    let op = ops[i];
    ops[..i].iter().rev().take_while(|r| r.line == op.line).copied().find(|r| r.kind == OpKind::Reuse && match op.kind {
        OpKind::Create => op.target.as_deref() == Some(r.call.as_str()),
        _ => op.operand == r.target.as_deref().unwrap_or_default(),
    })
}

/// Why a `map` or `filter` that could reuse its source built a new array.
fn reuse_temporary(f: &HFn, r: &ownership::ReuseFact) -> (String, Option<Removable>) {
    match r.rejected {
        None => (format!("a new array, not needed: {} (O4 is switched off)", dump::reuse_reason(f, r)), Some(Removable::O4)),
        Some(_) => (format!("a new array, not reused: {}", dump::reuse_reason(f, r)), None),
    }
}

/// Whether `m` moves what the C `operand` names: a local, or its field
/// (`s_0.xs_`, `p_0.f1`).
fn moves_operand(prog: &HProgram, f: &HFn, m: &MoveFact, operand: &str) -> bool {
    match (m.field, operand.rsplit_once('.').map(|(_, c)| c)) {
        (Some(i), Some(c)) => c == format!("f{i}") || dump::moved_name(prog, f, m).ends_with(&format!(".{}", c.trim_end_matches('_'))),
        (None, None) => true,
        _ => false,
    }
}

/// Why the emitter wrote `ops[i]`, and which slice could remove it.
fn reason<'o>(prog: &HProgram, f: &HFn, ff: &FnFacts, ops: &[&'o Op], i: usize, stages: &HashMap<&str, (&str, usize)>,
    temps: &mut HashMap<&'o str, (String, usize)>) -> (String, Option<Removable>) {
    let op = ops[i];
    let binding = binding_of(f, &op.operand);
    let complete = ff.analysis == Analysis::Complete;
    let uses = |id| ff.uses.iter().filter(move |u| u.local == id);
    if op.cancel {
        return ("only if the task is cancelled while suspended here: unwinding releases what a return would (ADR 0107)".into(), None);
    }
    match op.kind {
        OpKind::Create | OpKind::Release if fallback(ops, i).is_some() => {
            let name = fallback(ops, i).and_then(|r| binding_of(f, &r.operand)).map_or("the source".into(), |id| format!("`{}`", f.locals[id].name));
            if op.kind == OpKind::Create {
                (format!("a new array, only when {name} is shared or a view"), None)
            } else {
                (format!("{name}'s old array, released only when it was shared"), None)
            }
        }
        OpKind::Create => {
            let mark = op.target.as_deref().and_then(|t| stages.get(t)).copied();
            if let Some(r) = mark.filter(|m| m.0 == "reuse").and_then(|(_, r)| ff.reuses.get(r)) {
                return reuse_temporary(f, r);
            }
            let freed_here = op.target.as_deref().is_some_and(|t| ops[i + 1..].iter()
                .any(|o| o.kind == OpKind::Release && o.operand == t && o.line == op.line));
            if let Some(t) = op.target.as_deref().filter(|_| freed_here) {
                temps.insert(t, ("the temporary built at this line".into(), op.line));
                if let Some(c) = mark.filter(|m| m.0 == "chain").and_then(|(_, c)| ff.chains.get(c)) {
                    return chain_temporary(c);
                }
                return ("built and freed in the same statement".into(), None);
            }
            match op.target.as_deref().and_then(|t| binding_of(f, t)) {
                Some(id) => (format!("a new value for `{}`", f.locals[id].name), None),
                None => ("a new value: the statement's result".into(), None),
            }
        }
        OpKind::Retain if op.snapshot => {
            if let Some(t) = op.target.as_deref() {
                temps.insert(t, ("the loop snapshot".into(), op.line));
            }
            match ff.loops.iter().find(|l| l.line == op.line) {
                Some(l) if !l.needs_snapshot() => (
                    format!("loop snapshot, not needed: {} (O2 is switched off)", dump::loop_reason(f, l)),
                    Some(Removable::O2),
                ),
                Some(l) => (format!("loop snapshot, kept: {}", dump::loop_reason(f, l)), None),
                None if complete => ("loop snapshot of a temporary".into(), None),
                None => ("loop snapshot: the function has no facts".into(), None),
            }
        }
        OpKind::Move => {
            let Some(id) = binding else { return ("hands over a value".into(), None) };
            let name = &f.locals[id].name;
            let here = ff.moves.iter().find(|m| m.local == id && m.line == op.line && m.rejected.is_none() && moves_operand(prog, f, m, &op.operand));
            if let Some(m) = here {
                let name = dump::moved_name(prog, f, m);
                (format!("hands over `{name}` at its last use: no count changes"), None)
            } else {
                (format!("hands over `{name}`, with no proof (FASTC_OWNERSHIP_MOVE=all)"), None)
            }
        }
        OpKind::Stage => ("an array a chain's stage or a candidate for reuse built".into(), None),
        OpKind::Reuse => {
            let name = binding.map_or("its source".to_string(), |id| format!("`{}`", f.locals[id].name));
            match ff.reuses.iter().find(|r| r.line == op.line && r.rejected.is_none()) {
                Some(r) => (format!("writes into {name}'s storage when it's unshared, not a new array: {}", dump::reuse_reason(f, r)), None),
                None => (format!("writes into {name}'s storage, with no proof (FASTC_OWNERSHIP_REUSE=all)"), None),
            }
        }
        OpKind::Fused => match ff.chains.iter().find(|c| c.line == op.line && c.kept.is_none()) {
            Some(c) => (dump::chain_reason(c), None),
            None => ("one loop, with no proof (FASTC_PIPELINE_FUSION=all)".into(), None),
        },
        OpKind::Borrow => match ff.loops.iter().find(|l| l.line == op.line && !l.needs_snapshot()) {
            Some(l) => (format!("the loop reads the array without a snapshot: {}", dump::loop_reason(f, l)), None),
            None => ("the loop reads the array without a snapshot, with no proof (FASTC_OWNERSHIP_BORROW=all)".into(), None),
        },
        OpKind::Retain => {
            let Some(id) = binding else { return ("shares a temporary".into(), None) };
            let name = &f.locals[id].name;
            if f.params.iter().position(|&p| p == id).is_some_and(|i| !ff.owned.get(i).copied().unwrap_or(false)) {
                return (format!("`{name}` is borrowed from the caller, so keeping it takes a reference of its own"), None);
            }
            if !complete {
                return (format!("shares `{name}`"), None);
            }
            // Keeping one field, or each field a spread keeps, isn't a use
            // of the whole value.
            if let Some((_, member)) = op.operand.rsplit_once('.') {
                return match ff.moves.iter().find(|m| m.local == id && m.line == op.line && m.rejected.is_none() && moves_operand(prog, f, m, &op.operand)) {
                    Some(m) => (format!("shares `{}` at its last use: a move would do (O3 is switched off)", dump::moved_name(prog, f, m)), Some(Removable::O3)),
                    None => (format!("shares the {} it takes from `{name}`", if member.ends_with('_') { format!("`{}`", member.trim_end_matches('_')) } else { "part".into() }), None),
                };
            }
            let mut here = ff.moves.iter().filter(|m| m.local == id && m.field.is_none() && m.line == op.line);
            if let Some(m) = here.clone().find(|m| m.rejected.is_none()).or_else(|| here.next()) {
                return match m.rejected {
                    None => (format!("shares `{name}` at its last use: a move would do (O3 is switched off)"), Some(Removable::O3)),
                    Some(_) => (format!("shares `{name}` at its last use, not moved: {}", dump::no_move_reason(f, m)), None),
                };
            }
            match uses(id).filter(|u| u.line > op.line).map(|u| u.line).min() {
                Some(next) => (format!("shares `{name}`, which is used again at line {next}"), None),
                None => (format!("shares `{name}`"), None),
            }
        }
        OpKind::Release => {
            if let Some((what, _)) = temps.get(op.operand.as_str()) {
                return (format!("frees {what}"), None);
            }
            let Some(id) = binding else { return ("frees a temporary at the end of its statement".into(), None) };
            let name = &f.locals[id].name;
            if matches!(f.locals[id].ty, Ty::Handle(_)) {
                return (format!("`{name}` holds a handle, released where its scope ends"), None);
            }
            // A release on a line assigning `name` frees the value it held
            // before; the moves that matter are those of the value freed,
            // made since the release that ended the value before it.
            let mut assigned = Vec::new();
            walk_block(&f.body, &mut |n| if let Node::Stmt(s) = n {
                if matches!(s.kind, HStmtKind::Assign { local, .. } if local == id) { assigned.push(s.line) }
            });
            let replaced = |o: &Op| o.kind == OpKind::Release && binding_of(f, &o.operand) == Some(id) && assigned.contains(&o.line);
            let start = ops[..i].iter().rposition(|o| replaced(o)).map_or(0, |k| k + 1);
            let moved: Vec<String> = ops[start..i].iter().filter(|o| o.kind == OpKind::Move && !o.operand.contains('.') && binding_of(f, &o.operand) == Some(id))
                .map(|o| o.line.to_string()).collect();
            let what = if replaced(op) { format!("`{name}` takes a new value: its old one ends") } else { format!("end of `{name}`'s scope") };
            if !moved.is_empty() {
                return (format!("{what}; nothing to release on paths that moved it (line {})", moved.join(", ")), None);
            }
            if replaced(op) {
                return (what, None);
            }
            match uses(id).map(|u| u.line).max() {
                Some(last) if last < op.line => (format!("{what}; last used at line {last}"), None),
                Some(_) => (what, None),
                None => (format!("{what}; never read"), None),
            }
        }
        OpKind::CopyIfShared => match binding {
            Some(id) => (format!("copies `{}` before changing it if anything shares it", f.locals[id].name), None),
            None => ("copies the value before changing it if anything shares it".into(), None),
        },
        OpKind::Region => ("values made until the region ends come from its chunks, all freed together when it ends".into(), None),
        OpKind::Copy => match op.operand.as_str() {
            "fc_rt_al" => ("a deep copy, made where values outside any region are".into(), None),
            parent => (format!("a deep copy, made outside region `{}`", region_name(parent)), None),
        },
        OpKind::BlockAlloc => match op.target.as_deref().and_then(|t| binding_of(f, t)) {
            Some(id) => (format!("an owned block for `{}`, freed only where the program frees it", f.locals[id].name), None),
            None => ("an owned block, handed on as it is made".into(), None),
        },
        OpKind::BlockFree => match binding {
            Some(id) => (format!("`{}`'s one owner frees it; the linear check proved no path uses it after", f.locals[id].name), None),
            None => ("frees a block".into(), None),
        },
    }
}

fn kind(k: OpKind) -> &'static str {
    match k {
        OpKind::Retain => "retain",
        OpKind::Release => "release",
        OpKind::Create => "create",
        OpKind::CopyIfShared => "copy-if-shared",
        OpKind::Borrow => "no snapshot",
        OpKind::Move => "move",
        OpKind::Fused => "fused",
        OpKind::Reuse => "reuse",
        OpKind::Stage => "stage",
        OpKind::Region => "region",
        OpKind::Copy => "copy",
        OpKind::BlockAlloc => "block alloc",
        OpKind::BlockFree => "block free",
    }
}

/// `region_scratch_1.parent` or `&region_scratch_1` names region `scratch`.
fn region_name(c: &str) -> &str {
    let var = c.trim_start_matches('&').trim_end_matches(".parent").trim_start_matches("region_");
    var.rsplit_once('_').map_or(var, |(name, _)| name)
}

fn removable(r: Removable) -> &'static str {
    match r {
        Removable::O2 => "O2",
        Removable::O3 => "O3",
        Removable::RI1 => "RI1",
        Removable::O4 => "O4",
    }
}

fn param_lines(f: &HFn, ff: &FnFacts) -> Vec<(String, String)> {
    f.params.iter().zip(&ff.params).filter(|(p, _)| f.locals[**p].ty.needs_drop()).map(|(&p, s)| {
        let e = ff.bindings.iter().find(|b| b.local == p).map_or(&[][..], |b| &b.escapes);
        let borrow = if f.locals[p].borrow.is_some() { " (borrow)" } else if f.locals[p].by_ref { " (mut)" } else { "" };
        (f.locals[p].name.clone(), format!("{}{borrow}", dump::param(s, e)))
    }).collect()
}

fn text(path: &str, prog: &HProgram, reports: &[FnReport<'_>], execution: &HashMap<usize, execution::Execution>) -> String {
    let mut out = format!("resources of {path} (experimental, ADR 0067)\n");
    let mut totals = [0usize; 12];
    let (mut o2, mut o3, mut ri1, mut o4) = (0, 0, 0, 0);
    for r in reports {
        let f = &prog.fns[r.index];
        let _ = writeln!(out, "\nfn {} (line {})", dump::function_name(f), f.line);
        if let Some(e) = execution.get(&r.index) {
            let _ = writeln!(out, "{}", execution::text(e));
        }
        if let Analysis::Pessimistic(why) = &r.facts.analysis {
            let _ = writeln!(out, "  no facts, so nothing is marked removable: {why}");
        }
        for (name, mode) in param_lines(f, r.facts) {
            let _ = writeln!(out, "  param {name}: {mode}");
        }
        for e in &r.entries {
            totals[match e.op.kind {
                OpKind::Retain => 0,
                OpKind::Release => 1,
                OpKind::Create => 2,
                OpKind::CopyIfShared => 3,
                OpKind::Borrow => 4,
                OpKind::Move => 5,
                OpKind::Fused => 6,
                OpKind::Reuse => 7,
                OpKind::Region => 8,
                OpKind::Copy => 9,
                OpKind::BlockAlloc => 10,
                OpKind::BlockFree => 11,
                OpKind::Stage => continue,
            }] += 1;
            let subject = e.subject.as_deref().map_or("temporary".to_string(), |s| format!("`{s}`"));
            let mut line = format!("  line {:<4} {:<14} {:<12} {}", e.op.line, kind(e.op.kind), subject, e.reason);
            if let Some(slice) = e.removable {
                match slice {
                    Removable::O2 => o2 += 1,
                    Removable::O3 => o3 += 1,
                    Removable::RI1 => ri1 += 1,
                    Removable::O4 => o4 += 1,
                }
                let _ = write!(line, " [removable: {}]", removable(slice));
            }
            let _ = writeln!(out, "{}", line.trim_end());
        }
    }
    let _ = write!(out, "\n{} retains, {} releases, {} new values, {} copy-if-shared checks; loops without a snapshot: {}; moves: {}; fused chains: {}; reused in place: {}; regions: {}; copies: {}",
        totals[0], totals[1], totals[2], totals[3], totals[4], totals[5], totals[6], totals[7], totals[8], totals[9]);
    if totals[10] + totals[11] > 0 {
        let _ = write!(out, "; blocks allocated: {}, freed: {}", totals[10], totals[11]);
    }
    out.push('\n');
    let _ = writeln!(out, "removable: {o2} snapshots by O2, {o3} retains by O3, {ri1} arrays by RI1, {o4} arrays by O4");
    out
}

fn json(path: &str, prog: &HProgram, reports: &[FnReport<'_>], execution: &HashMap<usize, execution::Execution>) -> String {
    let mut fns = Vec::new();
    for r in reports {
        let f = &prog.fns[r.index];
        let analysis = match &r.facts.analysis {
            Analysis::Complete => "\"complete\"".to_string(),
            Analysis::Pessimistic(why) => format!("{{\"pessimistic\":{}}}", quote(why)),
        };
        let params: Vec<String> = f.params.iter().zip(&r.facts.params).filter(|(p, _)| f.locals[**p].ty.needs_drop())
            .map(|(&p, s)| format!("{{\"name\":{},\"mode\":\"{}\",\"mutated\":{},\"invalidated\":{},\"borrow\":{},\"mut\":{}}}",
                quote(&f.locals[p].name), if s.kept { "kept" } else { "read" }, s.mutated, s.invalidated, f.locals[p].borrow.is_some(), f.locals[p].by_ref)).collect();
        let ops: Vec<String> = r.entries.iter().map(|e| {
            let subject = e.subject.as_deref().map_or("null".to_string(), quote);
            let slice = e.removable.map_or("null".to_string(), |s| format!("\"{}\"", removable(s)));
            format!("{{\"line\":{},\"kind\":\"{}\",\"call\":{},\"binding\":{subject},\"reason\":{},\"removable\":{slice}}}",
                e.op.line, kind(e.op.kind), quote(&e.op.call), quote(&e.reason))
        }).collect();
        let exec = execution.get(&r.index).map_or(String::new(), execution::json);
        fns.push(format!("{{\"name\":{},\"line\":{},\"analysis\":{analysis},\"params\":[{}],\"operations\":[{}]{exec}}}",
            quote(&dump::function_name(f)), f.line, params.join(","), ops.join(",")));
    }
    format!("{{\"schema\":\"fastc.resources.v1\",\"experimental\":true,\"file\":{},\"functions\":[{}]}}\n", quote(path), fns.join(","))
}
