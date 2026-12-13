//! The `borrow` check (ADR 0067 O2b): a parameter written `name: borrow T`
//! must be only read, as section 3 defines it, in every compiled copy of
//! its function. The facts decide; where they can't, the annotation is
//! refused, never accepted without proof (section 4).
use super::{analyze_with, Analysis, Budget, Escape, EscapeFact, ParamEvidence};
use crate::hir::{FnSite, HProgram};

pub struct Refusal {
    pub site: FnSite,
    pub message: String,
    pub help: String,
}

pub fn refusals(prog: &HProgram) -> Vec<Refusal> {
    refusals_with(prog, &Budget::default())
}

pub fn refusals_with(prog: &HProgram, budget: &Budget) -> Vec<Refusal> {
    if !prog.fns.iter().any(|f| f.params.iter().any(|&p| f.locals[p].borrow.is_some())) {
        return Vec::new();
    }
    let facts = analyze_with(prog, budget);
    let mut out: Vec<Refusal> = Vec::new();
    for (f, facts) in prog.fns.iter().zip(&facts.fns) {
        let Some(facts) = facts else { continue };
        for (nth, &p) in f.params.iter().enumerate() {
            let Some(site) = f.locals[p].borrow else { continue };
            let name = &f.locals[p].name;
            let message = match &facts.analysis {
                Analysis::Pessimistic(why) => Some(format!("`{name}` can't be shown to be only read: the analysis stopped ({why})")),
                Analysis::Complete => first_reason(name, &facts.evidence[nth]),
            };
            let Some(message) = message else { continue };
            if !out.iter().any(|r| r.site.span.start == site.span.start && r.site.module == site.module) {
                let help = format!("remove `borrow`, or change the function so it only reads `{name}`");
                out.push(Refusal { site, message, help });
            }
        }
    }
    out
}

/// Why the parameter isn't only read: an escape, then a change, then an
/// invalidating call, each at its earliest line. An escape comes first
/// because a value it reaches may also be changed, as an array is by the
/// `push` that stores the parameter before the array is returned.
fn first_reason(name: &str, e: &ParamEvidence) -> Option<String> {
    if let Some(x) = e.escapes.iter().min_by_key(|x| x.line) {
        return Some(escaped(name, x));
    }
    if let Some(line) = e.changed {
        return Some(format!("`{name}`, or storage it may share, is changed at line {line}, so it isn't only read"));
    }
    e.invalidated.map(|line| format!("the call at line {line} may release or replace what `{name}` depends on: it reaches C, a function value, or a function that may"))
}

fn escaped(name: &str, e: &EscapeFact) -> String {
    let line = e.line;
    match &e.how {
        Escape::Returned => format!("`{name}` may be part of the result returned at line {line}, so the caller's value outlives the call through it"),
        Escape::Raised => format!("`{name}` may be part of the error raised at line {line}, so the caller's value outlives the call through it"),
        Escape::Captured => format!("`{name}` is captured at line {line} by a function value, which may outlive the call"),
        Escape::Extern => format!("`{name}` is passed to C at line {line}, which may keep it"),
        Escape::UnknownCall => format!("`{name}` is passed at line {line} to a function value, which may keep it"),
        Escape::KeptBy(callee) => format!("`{name}` is passed at line {line} to `{callee}`, which keeps it"),
    }
}
