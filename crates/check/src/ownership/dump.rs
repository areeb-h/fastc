//! The facts as text, one line per parameter and binding: what
//! `fastc explain resources --facts` prints and the golden fixtures in
//! `tests/ownership/` are written against.
use super::{Analysis, Binding, Escape, EscapeFact, Facts, FnFacts, Keep, LoopFact, ParamSummary};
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
            let _ = writeln!(out, "  param {}: {}", f.locals[p].name, param(s, e));
        }
        for b in &ff.bindings {
            let _ = writeln!(out, "{}", binding(f, ff, b));
        }
        for l in &ff.loops {
            let _ = writeln!(out, "{}", loop_line(f, l));
        }
    }
    out
}
