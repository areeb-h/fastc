//! The facts as text, one line per parameter and binding: what
//! `fastc explain resources --facts` prints and the golden fixtures in
//! `tests/ownership/` are written against.
use super::{Analysis, Binding, ChainFact, Form, NoReuse, ReuseFact, Escape, EscapeFact, Facts, FnFacts, Impure, Keep, Kept, LoopFact, MoveFact, NoMove, ParamSummary, Terminal};
use crate::hir::Each;
use crate::hir::{HFn, HProgram};
use std::fmt::Write;

/// The name as written: without the `fcmod_<path>_` prefix module
/// compilation adds, and with a specialized copy's number.
pub fn function_name(f: &HFn) -> String {
    let name = f.name.strip_prefix("fcmod_").and_then(|rest| rest.split_once('_')).map_or(f.name.as_str(), |(_, n)| n);
    if f.instance == 0 { name.to_string() } else { format!("{name}#{}", f.instance) }
}

pub fn escape(e: &EscapeFact) -> String {
    let how = match &e.how {
        Escape::Returned => "returned".to_string(),
        Escape::Raised => "raised as an error".to_string(),
        Escape::Captured => "captured by a function value".to_string(),
        Escape::Extern => "given to C".to_string(),
        Escape::UnknownCall => "passed to a function value".to_string(),
        Escape::KeptBy(g) => format!("kept by `{g}`"),
    };
    format!("{how} at line {}", e.line)
}

pub fn param(p: &ParamSummary, escapes: &[EscapeFact]) -> String {
    let mut words = Vec::new();
    let raised = escapes.iter().any(|e| e.how == Escape::Raised);
    if p.returned && (!raised || escapes.iter().any(|e| e.how == Escape::Returned)) {
        words.push("returned".to_string());
    }
    if p.returned && raised {
        words.push("raised".to_string());
    }
    if p.kept {
        let how: Vec<String> = escapes.iter().filter(|e| !matches!(e.how, Escape::Returned | Escape::Raised)).map(escape).collect();
        words.push(if how.is_empty() { "kept".to_string() } else { format!("kept ({})", how.join(", ")) });
    }
    if words.is_empty() {
        words.push("read".into());
    }
    if p.mutated {
        words.push("mutated".into());
    }
    if p.invalidated {
        words.push("invalidated".into());
    }
    words.join(", ")
}

fn binding(f: &HFn, facts: &FnFacts, b: &Binding) -> String {
    let name = |id: usize| f.locals[id].name.clone();
    let mut parts = vec![if b.owned { "owned".to_string() } else { "param".to_string() }];
    if !b.escapes.is_empty() {
        parts.push(format!("escapes: {}", b.escapes.iter().map(escape).collect::<Vec<_>>().join(", ")));
    }
    if !b.aliases.is_empty() {
        parts.push(format!("aliases {}", b.aliases.iter().map(|&a| name(a)).collect::<Vec<_>>().join(", ")));
    }
    if b.mutated {
        parts.push("mutated".into());
    }
    let uses: Vec<String> = facts.uses.iter().filter(|u| u.local == b.local)
        .map(|u| if u.last { format!("{} last", u.line) } else { u.line.to_string() }).collect();
    parts.push(if uses.is_empty() { "unused".into() } else { format!("uses {}", uses.join(", ")) });
    format!("  {}: {}", name(b.local), parts.join("; "))
}

/// Why a loop keeps its snapshot, or that it needs none.
pub fn loop_reason(f: &HFn, l: &LoopFact) -> String {
    let name = l.binding.map_or(String::new(), |b| format!("`{}`", f.locals[b].name));
    match &l.keep {
        None => format!("nothing in the loop writes {name}"),
        Some(Keep::NotABinding) => "it reads a value that isn't a binding or a field of one".into(),
        Some(Keep::Written(line)) => format!("the loop writes {name} at line {line}"),
        Some(Keep::CallsC(line)) => format!("the loop calls C at line {line}"),
        Some(Keep::MayInvalidate(g, line)) => format!("the loop calls `{g}` at line {line}, which may invalidate storage"),
    }
}

fn loop_line(f: &HFn, l: &LoopFact) -> String {
    let over = l.binding.map_or(String::new(), |b| format!(" over {}", f.locals[b].name));
    let verdict = if l.needs_snapshot() { "snapshot kept" } else { "no snapshot needed" };
    format!("  loop line {}{over}: {verdict}, {}", l.line, loop_reason(f, l))
}

/// What a move takes, as written: `s`, or `s.xs`.
pub fn moved_name(prog: &HProgram, f: &HFn, m: &MoveFact) -> String {
    let local = &f.locals[m.local];
    match (m.field, &local.ty) {
        (None, _) => local.name.clone(),
        (Some(i), crate::Ty::Record(r)) => format!("{}.{}", local.name, prog.types[r.id].fields()[i].0),
        (Some(i), _) => format!("{}.{i}", local.name),
    }
}

/// Why a last use doesn't move.
pub fn no_move_reason(f: &HFn, m: &MoveFact) -> String {
    let name = &f.locals[m.local].name;
    match m.rejected.as_ref() {
        None => format!("`{name}` isn't used again"),
        Some(NoMove::Parameter) => format!("`{name}` is a parameter: the caller owns it"),
        Some(NoMove::Type) => format!("`{name}` may hold a function, a handle or a `Secret`"),
        Some(NoMove::Definition) => format!("`{name}` gets a value other than by `let` or assignment"),
        Some(NoMove::Iterated(line)) => format!("the loop at line {line} iterates `{name}`"),
        Some(NoMove::Bound(line)) => format!("line {line} binds a value read from `{name}`"),
        Some(NoMove::Occurrences) => format!("`{name}` occurs more than once in the statement, or in the one holding it"),
        Some(NoMove::MutArgument) => format!("`{name}` is given to a `mut` parameter, which changes it in place"),
    }
}

fn move_line(prog: &HProgram, f: &HFn, m: &MoveFact) -> String {
    let name = moved_name(prog, f, m);
    if m.field.is_some() {
        return format!("  last use line {} of {name}: proven, `{name}` isn't used again", m.line);
    }
    let verdict = if m.rejected.is_none() { "proven" } else { "not moved" };
    format!("  last use line {} of {}: {verdict}, {}", m.line, f.locals[m.local].name, no_move_reason(f, m))
}

fn op_name(op: Each) -> &'static str {
    match op {
        Each::Map => "map",
        Each::Filter => "filter",
        Each::Reduce => "reduce",
        Each::Any => "any",
        Each::All => "all",
        Each::Find => "find",
        Each::SortBy => "sort_by",
    }
}

/// The chain's steps as written: `filter, map and sum`.
pub fn chain_steps(c: &ChainFact) -> String {
    let mut steps: Vec<&str> = c.stages.iter().map(|&op| op_name(op)).collect();
    steps.push(match c.terminal {
        Terminal::Sum => "sum",
        Terminal::Count => "count",
        Terminal::Each(op) => op_name(op),
    });
    let last = steps.pop().unwrap_or_default();
    format!("{} and {last}", steps.join(", "))
}

/// Why a chain is fused, or why not.
pub fn chain_reason(c: &ChainFact) -> String {
    match &c.kept {
        None => format!("{} in one loop: no temporary arrays", chain_steps(c)),
        Some(Kept::Integer) => "ADR 0018's integer fusion takes it".into(),
        Some(Kept::Start) => "the reduce's starting value changes a variable, so the chain runs first".into(),
        Some(Kept::Stage { stage, why }) => {
            let which = format!("the {} (step {})", op_name(c.stages[*stage]), stage + 1);
            match why {
                Impure::Fails(op) => format!("{which} can fail at {op}"),
                Impure::Calls => format!("{which} calls a function"),
                Impure::Allocates => format!("{which} builds a value or runs a loop"),
                Impure::Unproven => format!("{which} has a form RI1 doesn't prove pure (a match, `catch` or optional)"),
                Impure::Counted => format!("{which} makes a value that needs its own count"),
            }
        }
    }
}

/// Why a `map` or `filter` writes into its source's storage, or why not.
pub fn reuse_reason(f: &HFn, r: &ReuseFact) -> String {
    let name = &f.locals[r.local].name;
    match &r.rejected {
        None if r.form == Form::Reassign => format!("the statement overwrites `{name}`"),
        None => format!("`{name}` isn't used again"),
        Some(NoReuse::Parameter) => format!("`{name}` is a parameter: the caller owns it"),
        Some(NoReuse::Drops) => format!("`{name}`'s elements need dropping"),
        Some(NoReuse::ElementType) => format!("the result's elements aren't `{name}`'s type"),
        Some(NoReuse::Definition) => format!("`{name}` gets a value other than by `let` or assignment"),
        Some(NoReuse::Occurrences) => format!("`{name}` occurs more than once in the statement"),
        Some(NoReuse::NotLast(None)) => format!("not `{name}`'s last use"),
        Some(NoReuse::NotLast(Some(why))) => {
            let m = MoveFact { local: r.local, field: None, stmt: 0, occurrence: 0, line: r.line, address: 0, rejected: Some(why.clone()) };
            format!("not `{name}`'s last use: {}", no_move_reason(f, &m))
        }
    }
}

fn reuse_line(f: &HFn, r: &ReuseFact) -> String {
    let verdict = if r.rejected.is_none() { "reused" } else { "not reused" };
    format!("  reuse line {} of {} ({}): {verdict}, {}", r.line, f.locals[r.local].name, op_name(r.op), reuse_reason(f, r))
}

fn chain_line(c: &ChainFact) -> String {
    let verdict = if c.kept.is_none() { "fused" } else { "kept" };
    format!("  chain line {}: {verdict}, {}", c.line, chain_reason(c))
}

/// Every analysed function's facts, in program order, for the functions
/// `include` accepts by index.
pub fn facts(prog: &HProgram, facts: &Facts, include: &dyn Fn(usize) -> bool) -> String {
    let mut out = String::new();
    for (i, (f, ff)) in prog.fns.iter().zip(&facts.fns).enumerate() {
        let Some(ff) = ff else { continue };
        if !include(i) {
            continue;
        }
        let _ = writeln!(out, "fn {}", function_name(f));
        if let Analysis::Pessimistic(why) = &ff.analysis {
            let _ = writeln!(out, "  no facts: {why}");
        }
        for (&p, s) in f.params.iter().zip(&ff.params) {
            if !f.locals[p].ty.needs_drop() {
                continue;
            }
            let e = ff.bindings.iter().find(|b| b.local == p).map_or(&[][..], |b| &b.escapes);
            let borrow = if f.locals[p].borrow.is_some() { " (borrow)" } else if f.locals[p].by_ref { " (mut)" } else { "" };
            let _ = writeln!(out, "  param {}: {}{borrow}", f.locals[p].name, param(s, e));
        }
        for b in &ff.bindings {
            let _ = writeln!(out, "{}", binding(f, ff, b));
        }
        for l in &ff.loops {
            let _ = writeln!(out, "{}", loop_line(f, l));
        }
        for m in &ff.moves {
            let _ = writeln!(out, "{}", move_line(prog, f, m));
        }
        for c in &ff.chains {
            let _ = writeln!(out, "{}", chain_line(c));
        }
        for r in &ff.reuses {
            let _ = writeln!(out, "{}", reuse_line(f, r));
        }
    }
    out
}
