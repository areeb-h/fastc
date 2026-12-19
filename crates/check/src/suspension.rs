//! Which functions are lowered as resumable (ADR 0107, slice C1).
//!
//! A function is Resumable when it can reach a suspension point through
//! direct calls; every other function stays a direct C call with the code it
//! had before. In C1 the one suspension point that waits is std.time's
//! `sleep` (its C shim `fastc_time_sleep`). Function values are lowered to
//! sum types and plain calls before this runs (`defunc`), so direct calls
//! are the only edges. A call from code that can't suspend (a C callback, an
//! `__into` writer) runs the callee to its end as a task of its own, so its
//! sleep blocks the thread as it did before C1.
//!
//! `force` (the research flag `FASTC_FORCE_RESUMABLE`) lowers every
//! emitted function as resumable: the differential oracle of section 10,
//! under which every program must print exactly what it prints otherwise.

use crate::hir::*;
use crate::visit::by_ref::{walk_block, Node};

/// The C name of std.time's sleep, the C1 suspension point.
pub const SLEEP_SHIM: &str = "fastc_time_sleep";

/// Why a function is Resumable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// It calls std.time's sleep shim itself.
    Sleeps,
    /// It calls this Resumable function.
    Calls(usize),
    /// `FASTC_FORCE_RESUMABLE` lowers every function as Resumable.
    Forced,
}

/// One entry per HIR function: `None` for Direct.
pub fn lowering(program: &HProgram, force: bool) -> Vec<Option<Reason>> {
    let n = program.fns.len();
    if force {
        // A std.par worker runs on pool threads, with no frame to suspend.
        let workers = crate::par_lift::worker_functions(program);
        return program.fns.iter().enumerate().map(|(i, f)| (!f.is_generic() && !workers[i]).then_some(Reason::Forced)).collect();
    }
    let sleep = program.externs.iter().position(|e| e.name == SLEEP_SHIM && !e.konst);
    let mut reasons = vec![None; n];
    let mut callers = vec![Vec::new(); n];
    let mut queue = std::collections::VecDeque::new();
    for (i, f) in program.fns.iter().enumerate() {
        if f.is_generic() {
            continue;
        }
        let mut sleeps = false;
        // A call std.http runs as a task of its own (`task_call`, C2)
        // suspends that task, not its caller.
        let mut tasks = std::collections::HashSet::new();
        walk_block(&f.body, &mut |node| {
            if let Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::TaskCall, args), .. }) = node {
                if let Some(mut a) = args.first() {
                    while let HExprKind::Inline { body, .. } = &a.kind {
                        a = body;
                    }
                    tasks.insert(a as *const HExpr);
                }
            }
        });
        walk_block(&f.body, &mut |node| {
            if let Node::Expr(e) = node {
                match &e.kind {
                    HExprKind::Call(..) if tasks.contains(&(e as *const HExpr)) => {}
                    HExprKind::Call(target, _) if *target < n => callers[*target].push(i),
                    HExprKind::ExternCall(x, _) if Some(*x) == sleep => sleeps = true,
                    _ => {}
                }
            }
        });
        if sleeps {
            reasons[i] = Some(Reason::Sleeps);
            queue.push_back(i);
        }
    }
    // Breadth first, so each reason names a shortest chain to a sleep.
    while let Some(callee) = queue.pop_front() {
        for &caller in &callers[callee] {
            if reasons[caller].is_none() && !program.fns[caller].is_generic() {
                reasons[caller] = Some(Reason::Calls(callee));
                queue.push_back(caller);
            }
        }
    }
    reasons
}

/// Execution-effect seeds for checking `sync fn` contracts: every function
/// that calls the sleep shim may suspend, so a `sync fn` reaching one is
/// refused (the contract and the lowering agree on what suspends).
pub fn seeds(program: &HProgram) -> Vec<crate::effects::ExecutionEffects> {
    let reasons = lowering(program, false);
    reasons.iter().map(|r| crate::effects::ExecutionEffects {
        may_suspend: *r == Some(Reason::Sleeps),
        may_block: false,
    }).collect()
}

/// The help for a `sync fn` that may suspend: the calls that reach a
/// suspension point, when they are direct calls.
pub fn contract_help(program: &HProgram, f: usize) -> String {
    let reasons = lowering(program, false);
    let names: Vec<String> = chain(&reasons, f).iter().map(|&i| {
        let name = program.fns[i].name.as_str();
        // Without the module prefix (`fcmod_<hex>_`) module checking adds.
        format!("`{}`", name.strip_prefix("fcmod_").and_then(|r| r.split_once('_')).map_or(name, |(_, n)| n))
    }).collect();
    if names.len() > 1 {
        format!("{}, which suspends; remove `sync`, or don't sleep here", names.join(" calls "))
    } else {
        "it may reach a suspension point; remove `sync`".to_string()
    }
}

/// The chain of calls that makes function `f` Resumable, from `f` to the
/// function that sleeps; empty for a Direct or forced function.
pub fn chain(reasons: &[Option<Reason>], f: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = f;
    while let Some(reason) = reasons.get(at).copied().flatten() {
        out.push(at);
        match reason {
            Reason::Calls(next) if !out.contains(&next) => at = next,
            Reason::Sleeps => return out,
            _ => return Vec::new(),
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(src: &str) -> HProgram {
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("suspension.fc", src.to_owned());
        crate::check(&ast, &file).unwrap()
    }

    const SLEEPS: &str = "extern \"time.h\" {\n    fn fastc_time_sleep(ns: i64)\n}\nfn nap() { fastc_time_sleep(1) }\n";

    #[test]
    fn sleep_makes_its_callers_resumable_and_nothing_else() {
        let p = checked(&format!("{SLEEPS}fn middle() {{ nap() }}\nfn leaf() -> int = 1\nfn main() {{\n    middle()\n    print(leaf())\n}}\n"));
        let at = |name: &str| p.fns.iter().position(|f| f.name == name).unwrap();
        let reasons = lowering(&p, false);
        assert_eq!(reasons[at("nap")], Some(Reason::Sleeps));
        assert_eq!(reasons[at("middle")], Some(Reason::Calls(at("nap"))));
        assert_eq!(reasons[p.main], Some(Reason::Calls(at("middle"))));
        assert_eq!(reasons[at("leaf")], None);
        assert_eq!(chain(&reasons, p.main), vec![p.main, at("middle"), at("nap")]);
        assert!(chain(&reasons, at("leaf")).is_empty());
    }

    #[test]
    fn programs_that_never_sleep_stay_direct() {
        let p = checked("fn twice(x: int) -> int = x * 2\nfn main() { print(twice(2)) }\n");
        assert!(lowering(&p, false).iter().all(Option::is_none));
        assert!(lowering(&p, true).iter().all(|r| *r == Some(Reason::Forced)));
    }

    #[test]
    fn sync_contracts_see_the_sleep() {
        let p = checked(&format!("{SLEEPS}fn my_middle() {{ nap() }}\nfn main() {{ my_middle() }}\n"));
        let at = |name: &str| p.fns.iter().position(|f| f.name == name).unwrap();
        let seeds = seeds(&p);
        assert!(seeds[at("nap")].may_suspend && !seeds[at("my_middle")].may_suspend);
        assert_eq!(contract_help(&p, at("my_middle")), "`my_middle` calls `nap`, which suspends; remove `sync`, or don't sleep here");
    }

    #[test]
    fn recursion_through_a_sleep_converges() {
        let p = checked(&format!("{SLEEPS}fn a(n: int) {{\n    if n > 0 {{ b(n - 1) }}\n}}\nfn b(n: int) {{\n    nap()\n    a(n)\n}}\nfn main() {{ a(3) }}\n"));
        let at = |name: &str| p.fns.iter().position(|f| f.name == name).unwrap();
        let reasons = lowering(&p, false);
        for name in ["a", "b", "nap", "main"] {
            assert!(reasons[at(name)].is_some(), "{name}");
        }
        assert_eq!(chain(&reasons, at("a")), vec![at("a"), at("b"), at("nap")]);
    }
}
