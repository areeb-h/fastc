//! Opt-in source-to-native integration. This is not the production compiler ABI.
use super::*;
use fastc_check::{effects::{execution_effects, ExecutionEffects}, visit::by_mut::{walk_expr, NodeMut}};

/// Compile ordinary source through the experimental timer pipeline. `sleep(int)`
/// is bound as an intrinsic only here; it is never executed as an empty function.
/// Supported acyclic calls and joined branches use fresh local IDs and owned results.
/// Unsupported input returns a diagnostic and no generated C.
pub fn emit_source(source: &str, path: &str) -> Result<String, String> {
    let (mut ast, diagnostics) = fastc_syntax::parse(source);
    if !diagnostics.is_empty() { return Err(format!("{diagnostics:?}")); }
    if ast.fns.iter().any(|f| f.name == "sleep") {
        return Err("experimental sleep is reserved; remove the user declaration".into());
    }
    let (intrinsic, diagnostics) = fastc_syntax::parse("fn sleep(milliseconds: int) {}\n");
    if !diagnostics.is_empty() { return Err("invalid intrinsic declaration".into()); }
    let timer = ast.fns.len();
    ast.fns.extend(intrinsic.fns);
    let file = fastc_syntax::SourceFile::new(path, source.to_owned());
    let program = fastc_check::check(&ast, &file).map_err(|d| format!("{d:?}"))?;
    let mut seeds = vec![ExecutionEffects::default(); program.fns.len()];
    seeds[timer].may_suspend = true;
    let effects = execution_effects(&program, &seeds).ok_or("invalid effect table")?;
    if program.fns.iter().zip(&effects).any(|(f, e)| e.may_suspend && fastc_check::defunc::is_dispatch(&program, f)) {
        return Err("a function value may suspend, which isn't supported yet (ADR 0008, point 7)".into());
    }
    // Specializations retain the source name, so bind contracts after checking
    // rather than assuming source and specialized function indices coincide.
    for (function, effect) in program.fns.iter().zip(&effects) {
        if effect.may_suspend && ast.fns.iter().any(|f| f.name == function.name && f.synchronous) {
            return Err(format!("sync function `{}` may suspend (directly or transitively)", function.name));
        }
    }
    if !effects[program.main].may_suspend {
        // A dormant suspending function must never reach the ordinary emitter:
        // its intrinsic body is a signature, not a synchronous implementation.
        if effects.iter().enumerate().any(|(i, e)| i != timer && e.may_suspend) {
            return Ok(crate::emit(&reachable_direct_program(&program, timer)?, path));
        }
        let mut direct = program;
        direct.fns.remove(timer);
        if direct.main > timer { direct.main -= 1; }
        for f in &mut direct.fns {
            fastc_check::visit::by_mut::walk_block(&mut f.body, &mut |node| {
                if let NodeMut::Expr(HExpr { kind: HExprKind::Call(id, _), .. }) = node {
                    if *id > timer { *id -= 1; }
                }
            });
        }
        return Ok(crate::emit(&direct, path));
    }
    let mut fused = HFn { site: None, name: "main".into(), instance: 0, params: vec![], ret: Ty::Unit,
        errs: None, locals: vec![], body: HBlock::default(), line: program.fns[program.main].line };
    if expand(&program, program.main, timer, &[], &mut fused, &mut Vec::new(), &mut FusionBudget { statements: 4096, branches: 0 })?.is_some() {
        return Err("main cannot return a continuation value".into());
    }
    let mut lowered = program;
    let main = lowered.main;
    lowered.fns[main] = fused;
    let has_branches = lowered.fns[main].body.stmts.iter().any(|s| matches!(s.kind, HStmtKind::If { .. } | HStmtKind::While { .. } | HStmtKind::Assign { .. }));
    let mut c = if has_branches { super::graph::emit(&lowered, main, timer) }
        else { emit_timer_task_in_program(&lowered, main, timer) }
        .ok_or("unsupported value, effect or control flow in experimental continuation")?;
    c.push_str("\nint main(void) {\n    fc_rt_init(true);\n    generated_frame frame = {0};\n    fc_task task;\n    generated_init(&task, &frame);\n    bool ok = fc_scheduler_run(&task, 1);\n    return fc_rt_finish(ok && task.state == FC_DONE ? 0 : 1);\n}\n");
    Ok(c)
}

/// Retain the statically reachable checked call graph, then rebuild every call
/// index. Iterative discovery handles recursive groups without recursive DFS.
fn reachable_direct_program(program: &HProgram, timer: usize) -> Result<HProgram, String> {
    use fastc_check::visit::by_ref::{walk_block, Node};
    let mut live = vec![false; program.fns.len()];
    let mut pending = vec![program.main];
    while let Some(id) = pending.pop() {
        if id == timer { return Err("suspension reached the direct emission path".into()); }
        let function = program.fns.get(id).ok_or("invalid reachable function")?;
        if live[id] { continue; }
        live[id] = true;
        walk_block(&function.body, &mut |node| {
            if let Node::Expr(HExpr { kind: HExprKind::Call(target, _), .. }) = node {
                pending.push(*target);
            }
        });
    }
    let mut mapping = vec![None; program.fns.len()];
    let mut fns = Vec::new();
    for (old, function) in program.fns.iter().enumerate() {
        if live[old] { mapping[old] = Some(fns.len()); fns.push(function.clone()); }
    }
    let mut invalid = false;
    for function in &mut fns {
        fastc_check::visit::by_mut::walk_block(&mut function.body, &mut |node| {
            if let NodeMut::Expr(HExpr { kind: HExprKind::Call(target, _), .. }) = node {
                if let Some(Some(new)) = mapping.get(*target) { *target = *new; }
                else { invalid = true; }
            }
        });
    }
    if invalid { return Err("unmapped direct call target".into()); }
    Ok(HProgram { fns, types: program.types.clone(), main: mapping[program.main].ok_or("missing direct entry point")?,
        externs: program.externs.clone(), handles: program.handles.clone(), links: program.links.clone(),
        shims: program.shims.clone(), served: program.served.clone(), log_events: program.log_events.clone(), statements: program.statements.clone(), databases: program.databases.clone(), predicates: program.predicates.clone(), tables: program.tables.clone(), unshown_errors: program.unshown_errors.clone(), constants: program.constants.clone(),
        // Tools read declared signatures from the checked program, not this one.
        generics: Vec::new(), declared: 0 })
}

struct FusionBudget { statements: usize, branches: usize }

fn expand(program: &HProgram, id: usize, timer: usize, arguments: &[HExpr],
    output: &mut HFn, active: &mut Vec<usize>, budget: &mut FusionBudget) -> Result<Option<HExpr>, String> {
    if active.len() >= 64 || active.contains(&id) { return Err("recursive or excessively deep continuation calls are not supported".into()); }
    let f = program.fns.get(id).ok_or("invalid call target")?;
    if f.errs.is_some() || f.is_generic() || f.params.len() != arguments.len() {
        return Err(format!("`{}` requires an unsupported continuation calling convention", f.name));
    }
    if output.locals.len() + f.locals.len() > 4096 { return Err("continuation local budget exceeded".into()); }
    let base = output.locals.len();
    output.locals.extend(f.locals.iter().cloned().map(|mut local| { local.kind = LocalKind::Var; local }));
    for (&parameter, value) in f.params.iter().zip(arguments) {
        push(output, HStmt { line: f.line, kind: HStmtKind::Let { local: base + parameter, value: value.clone() } }, budget)?;
    }
    active.push(id);
    let mut returned = None;
    let mut terminal = false;
    for (index, statement) in f.body.stmts.iter().enumerate() {
        let mut statement = statement.clone();
        match &mut statement.kind {
            HStmtKind::Let { local, value } => {
                *local += base;
                remap(value, base);
                *value = expand_value(program, timer, value, output, active, budget)?;
            }
            HStmtKind::Assign { local, value } => {
                *local += base;
                remap(value, base);
                *value = expand_value(program, timer, value, output, active, budget)?;
            }
            HStmtKind::While { cond, body } => {
                remap(cond, base);
                *body = expand_arm(program, body, (base, timer), output, active, budget)?;
            }
            HStmtKind::If { cond, then, els } => {
                remap(cond, base);
                *then = expand_arm(program, then, (base, timer), output, active, budget)?;
                if let Some(block) = els { *block = expand_arm(program, block, (base, timer), output, active, budget)?; }
            }
            HStmtKind::Expr(value) => remap(value, base),
            HStmtKind::Return(Some(value)) if index + 1 == f.body.stmts.len() => {
                remap(value, base);
                let value = expand_value(program, timer, value, output, active, budget)?;
                if value.ty != f.ret { return Err("continuation result type mismatch".into()); }
                // Bind an owned result exactly once. The ordinary final-read
                // alias transfer then moves it into the caller's binding.
                if output.locals.len() >= 4096 { return Err("continuation local budget exceeded".into()); }
                let local = output.locals.len();
                output.locals.push(Local { name: "continuation_result".into(), ty: value.ty.clone(), kind: LocalKind::Var, mutable: false, borrow: None, by_ref: false, value: false, site: None });
                returned = Some(HExpr { kind: HExprKind::Local(local), ty: value.ty.clone() });
                push(output, HStmt { line: statement.line, kind: HStmtKind::Let { local, value } }, budget)?;
                terminal = true;
                break;
            }
            HStmtKind::Return(None) if index + 1 == f.body.stmts.len() && f.ret == Ty::Unit => {
                terminal = true;
                break;
            }
            _ => return Err(format!("unsupported continuation control flow in `{}` at line {}", f.name, statement.line)),
        }
        if let HStmtKind::Expr(HExpr { kind: HExprKind::Call(target, args), ty: Ty::Unit }) = &statement.kind {
            if *target != timer {
                if expand(program, *target, timer, args, output, active, budget)?.is_some() {
                    return Err("unexpected value from unit continuation call".into());
                }
                continue;
            }
        }
        push(output, statement, budget)?;
    }
    active.pop();
    if f.ret != Ty::Unit && !terminal { return Err(format!("`{}` needs an explicit terminal continuation result", f.name)); }
    Ok(returned)
}

// Expand a lexical arm into the same local-ID space, retaining its control flow.
// Returns inside arms require a separate continuation-return convention.
fn expand_arm(program: &HProgram, block: &HBlock, scope: (usize, usize),
    output: &mut HFn, active: &mut Vec<usize>, budget: &mut FusionBudget) -> Result<HBlock, String> {
    let (base, timer) = scope;
    if budget.branches >= 64 { return Err("continuation branch depth exceeded".into()); }
    budget.branches += 1;
    let start = output.body.stmts.len();
    for original in &block.stmts {
        let mut statement = original.clone();
        match &mut statement.kind {
            HStmtKind::Let { local, value } => {
                *local += base;
                remap(value, base);
                *value = expand_value(program, timer, value, output, active, budget)?;
            }
            HStmtKind::Expr(value) => remap(value, base),
            HStmtKind::Assign { local, value } => {
                *local += base;
                remap(value, base);
                *value = expand_value(program, timer, value, output, active, budget)?;
            }
            HStmtKind::While { cond, body } => {
                remap(cond, base);
                *body = expand_arm(program, body, (base, timer), output, active, budget)?;
            }
            HStmtKind::If { cond, then, els } => {
                remap(cond, base);
                *then = expand_arm(program, then, (base, timer), output, active, budget)?;
                if let Some(block) = els { *block = expand_arm(program, block, (base, timer), output, active, budget)?; }
            }
            _ => return Err(format!("unsupported branch control flow at line {}", statement.line)),
        }
        if let HStmtKind::Expr(HExpr { kind: HExprKind::Call(target, args), ty: Ty::Unit }) = &statement.kind {
            if *target != timer {
                if expand(program, *target, timer, args, output, active, budget)?.is_some() {
                    return Err("unexpected branch call result".into());
                }
                continue;
            }
        }
        push(output, statement, budget)?;
    }
    budget.branches -= 1;
    Ok(HBlock { stmts: output.body.stmts.split_off(start), end_line: block.end_line })
}

// Only an entire binding/return expression can be expanded. Hoisting a call
// from e.g. `checked_arithmetic + call()` could reorder a preceding failure.
fn expand_value(program: &HProgram, timer: usize, value: &HExpr,
    output: &mut HFn, active: &mut Vec<usize>, budget: &mut FusionBudget) -> Result<HExpr, String> {
    let HExprKind::Call(target, arguments) = &value.kind else { return Ok(value.clone()); };
    if *target == timer { return Err("sleep has no continuation result".into()); }
    let returned = expand(program, *target, timer, arguments, output, active, budget)?
        .ok_or("unit continuation call cannot produce a value")?;
    if returned.ty != value.ty { return Err("continuation call result type mismatch".into()); }
    Ok(returned)
}
fn remap(value: &mut HExpr, base: usize) {
    walk_expr(value, &mut |node| { if let NodeMut::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node { *id += base; } });
}
fn push(output: &mut HFn, statement: HStmt, budget: &mut FusionBudget) -> Result<(), String> {
    if budget.statements == 0 { return Err("continuation statement budget exceeded".into()); }
    budget.statements -= 1;
    output.body.stmts.push(statement);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connects_source_effects_fusion_and_ownership() {
        let c = emit_source("fn work(text: str) { sleep(0)\nprint(text) }\nfn main() { work(\"first\")\nwork(\"second\") }", "integration.fc").unwrap();
        assert!(c.contains("fc_task_suspend"));
        assert!(c.contains("live_"));
        assert!(c.contains("int main(void)"));
    }
    #[test]
    fn sync_contracts_are_transitive() {
        for source in ["sync fn main() { sleep(0) }", "fn work() { sleep(0) }\nsync fn main() { work() }"] {
            assert!(emit_source(source, "sync.fc").unwrap_err().contains("may suspend"));
        }
    }
    #[test]
    fn synchronous_programs_use_the_existing_direct_emitter() {
        for source in [
            "sync fn square(x: int) -> int = x * x\nfn main() { print(square(9)) }",
            "fn apply(x: int, f: fn(int) -> int) -> int = f(x)\nfn main() { print(apply(9, it * it)) }",
        ] {
            let c = emit_source(source, "direct.fc").unwrap();
            assert!(!c.contains("scheduler.h"));
            assert!(!c.contains("generated_frame"));
            assert!(!c.contains("fc_task_"));
            let (ast, _) = fastc_syntax::parse(source);
            let file = fastc_syntax::SourceFile::new("direct.fc", source.to_owned());
            let checked = fastc_check::check(&ast, &file).unwrap();
            assert_eq!(c, crate::emit(&checked, "direct.fc"));
        }
    }

    #[test]
    fn dormant_suspension_keeps_the_direct_path() {
        let c = emit_source(include_str!("../../../../research/continuations/direct-reachability.fc"), "reachability.fc").unwrap();
        for forbidden in ["scheduler.h", "generated_frame", "fc_task_", "dormant", "sleep_fn"] {
            assert!(!c.contains(forbidden), "{forbidden}");
        }
        let source = "fn dormant() { sleep(0) }\nfn value() -> int = 42\nfn main() { print(value()) }";
        let c = emit_source(source, "direct.fc").unwrap();
        let baseline = "\nfn value() -> int = 42\nfn main() { print(value()) }";
        let (ast, _) = fastc_syntax::parse(baseline);
        let checked = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("direct.fc", baseline.to_owned())).unwrap();
        assert_eq!(c, crate::emit(&checked, "direct.fc"));
        let generic = "fn dormant(f: fn(int) -> int) { sleep(0)\nprint(f(1)) }\nfn main() { print(1) }";
        let c = emit_source(generic, "generic-dead.fc").unwrap();
        assert!(!c.contains("dormant"));
        assert!(!c.contains("scheduler.h"));
    }
    #[test]
    fn dead_declarations_still_require_valid_types_and_sync_contracts() {
        for source in [
            "sync fn dormant() { sleep(0) }\nfn main() { print(1) }",
            "fn dormant() { sleep(\"bad\") }\nfn main() { print(1) }",
        ] { assert!(emit_source(source, "invalid-dead.fc").is_err()); }
    }
    #[test]
    fn fusion_is_bounded_even_for_exponential_call_graphs() {
        let mut source = String::from("fn leaf() { sleep(0) }\n");
        let mut previous = "leaf".to_owned();
        for i in 0..14 {
            let name = format!("level{i}");
            source.push_str(&format!("fn {name}() {{ {previous}()\n{previous}() }}\n"));
            previous = name;
        }
        source.push_str(&format!("fn main() {{ {previous}() }}"));
        assert!(emit_source(&source, "budget.fc").unwrap_err().contains("budget"));
    }
    #[test]
    fn fuses_owned_results_and_return_forwarding() {
        let c = emit_source(include_str!("../../../../research/continuations/results.fc"), "results.fc").unwrap();
        assert!(c.contains("fc_task_suspend"));
        assert!(c.contains("generated_frame"));
    }
    #[test]
    fn preserves_nested_expression_evaluation_order_by_rejection() {
        let source = "fn count() -> int { sleep(0)\nreturn 1 }\nfn work(divisor: int) { value = 1 // divisor + count()\nprint(value) }\nfn main() { work(0) }";
        let error = emit_source(source, "order.fc").unwrap_err();
        assert!(error.contains("unsupported value"), "{error}");
    }
    #[test]
    fn loop_carried_mutation_uses_owned_replacement() {
        let c = emit_source("fn main() { mut i = 0\nwhile i < 3 { sleep(0)\ni = i + 1 }\nprint(i) }", "mutation.fc").unwrap();
        assert!(c.contains("replacement ="));
        assert!(c.contains("fc_task_suspend"));
    }
    #[test]
    fn restricted_while_uses_cyclic_graph_lowering() {
        let c = emit_source("fn main() { while false { sleep(0) }\nprint(7) }", "loop.fc").unwrap();
        assert!(c.contains("fc_task_suspend"));
        assert!(c.contains("pc = 0; continue;"));
    }
    #[test]
    fn branches_use_checked_graph_lowering() {
        let c = emit_source(include_str!("../../../../research/continuations/branches.fc"), "branches.fc").unwrap();
        assert!(c.contains("switch (pc)"));
        assert!(c.contains("init_"));
    }
    #[test]
    fn branch_fusion_keeps_a_global_statement_budget() {
        let mut source = String::from("fn leaf() { sleep(0) }\n");
        let mut previous = "leaf".to_owned();
        for i in 0..14 {
            let name = format!("branch{i}");
            source.push_str(&format!("fn {name}() {{ if true {{ {previous}() }} else {{ {previous}() }} }}\n"));
            previous = name;
        }
        source.push_str(&format!("fn main() {{ {previous}() }}"));
        assert!(emit_source(&source, "branch-budget.fc").unwrap_err().contains("budget"));
    }
    #[test]
    fn branch_depth_is_bounded_across_inlined_calls() {
        let mut source = String::from("fn leaf() { sleep(0) }\n");
        let mut previous = "leaf".to_owned();
        for i in 0..12 {
            let name = format!("deep{i}");
            let body = format!("{} {previous}() {}", "if true { ".repeat(6), " }".repeat(6));
            source.push_str(&format!("fn {name}() {{ {body} }}\n"));
            previous = name;
        }
        source.push_str(&format!("fn main() {{ {previous}() }}"));
        assert!(emit_source(&source, "depth.fc").unwrap_err().contains("branch depth"));
    }
    #[test]
    fn unsupported_programs_produce_no_c() {
        for source in [
            "fn sleep(ms: int) {}\nfn main() { sleep(0) }",
            "fn main() { sleep(\"bad\") }",
            "fn main() { if true { return }\nsleep(0) }",
            "fn main() { while true { return }\nsleep(0) }",
            "fn work() { sleep(0)\nwork() }\nfn main() { work() }",
            "fn count() -> int { sleep(0)\nreturn 1 }\nfn main() { print(count()) }",
        ] { assert!(emit_source(source, "unsupported.fc").is_err(), "{source}"); }
    }
}
