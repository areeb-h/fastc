//! Opt-in source-to-native integration. This is not the production compiler ABI.
use super::*;
use fastc_check::{effects::{execution_effects, ExecutionEffects}, visit::by_mut::{walk_expr, NodeMut}};

/// Compile ordinary source through the experimental timer pipeline. `sleep(int)`
/// is bound as an intrinsic only here; it is never executed as an empty function.
/// Acyclic, unit-returning, straight-line calls are fused with fresh local IDs.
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
    // Specializations retain the source name, so bind contracts after checking
    // rather than assuming source and specialized function indices coincide.
    for (function, effect) in program.fns.iter().zip(&effects) {
        if effect.may_suspend && ast.fns.iter().any(|f| f.name == function.name && f.synchronous) {
            return Err(format!("sync function `{}` may suspend (directly or transitively)", function.name));
        }
    }
    if !effects[program.main].may_suspend {
        // Remove the synthetic intrinsic before ordinary emission. Any dormant
        // suspending function is rejected until reachability pruning is wired in.
        if effects.iter().enumerate().any(|(i, e)| i != timer && !program.fns[i].is_generic() && e.may_suspend) {
            return Err("unreachable suspending functions are not supported by the experimental direct path".into());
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
    let mut fused = HFn { name: "main".into(), instance: 0, params: vec![], ret: Ty::Unit,
        errs: None, locals: vec![], body: HBlock::default(), line: program.fns[program.main].line };
    expand(&program, program.main, timer, &[], &mut fused, &mut Vec::new())?;
    let mut lowered = program;
    let main = lowered.main;
    lowered.fns[main] = fused;
    let mut c = emit_timer_task_in_program(&lowered, main, timer)
        .ok_or("unsupported value, effect or control flow in experimental continuation")?;
    c.push_str("\nint main(void) {\n    fc_rt_init(true);\n    generated_frame frame = {0};\n    fc_task task;\n    generated_init(&task, &frame);\n    bool ok = fc_scheduler_run(&task, 1);\n    return fc_rt_finish(ok && task.state == FC_DONE ? 0 : 1);\n}\n");
    Ok(c)
}

fn expand(program: &HProgram, id: usize, timer: usize, arguments: &[HExpr],
    output: &mut HFn, active: &mut Vec<usize>) -> Result<(), String> {
    if active.len() >= 64 || active.contains(&id) { return Err("recursive or excessively deep continuation calls are not supported".into()); }
    let f = program.fns.get(id).ok_or("invalid call target")?;
    if f.ret != Ty::Unit || f.errs.is_some() || f.is_generic() || f.params.len() != arguments.len() {
        return Err(format!("`{}` requires an unsupported continuation calling convention", f.name));
    }
    if output.locals.len() + f.locals.len() > 4096 { return Err("continuation local budget exceeded".into()); }
    let base = output.locals.len();
    output.locals.extend(f.locals.iter().cloned().map(|mut local| { local.kind = LocalKind::Var; local }));
    for (&parameter, value) in f.params.iter().zip(arguments) {
        push(output, HStmt { line: f.line, kind: HStmtKind::Let { local: base + parameter, value: value.clone() } })?;
    }
    active.push(id);
    for (index, statement) in f.body.stmts.iter().enumerate() {
        let mut statement = statement.clone();
        match &mut statement.kind {
            HStmtKind::Let { local, value } => {
                *local += base;
                remap(value, base);
            }
            HStmtKind::Expr(value) => remap(value, base),
            HStmtKind::Return(None) if index + 1 == f.body.stmts.len() => break,
            _ => return Err(format!("unsupported continuation control flow in `{}` at line {}", f.name, statement.line)),
        }
        if let HStmtKind::Expr(HExpr { kind: HExprKind::Call(target, args), ty: Ty::Unit }) = &statement.kind {
            if *target != timer {
                expand(program, *target, timer, args, output, active)?;
                continue;
            }
        }
        push(output, statement)?;
    }
    active.pop();
    Ok(())
}
fn remap(value: &mut HExpr, base: usize) {
    walk_expr(value, &mut |node| { if let NodeMut::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node { *id += base; } });
}
fn push(output: &mut HFn, statement: HStmt) -> Result<(), String> {
    if output.body.stmts.len() >= 4096 { return Err("continuation statement budget exceeded".into()); }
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
    fn unsupported_programs_produce_no_c() {
        for source in [
            "fn sleep(ms: int) {}\nfn main() { sleep(0) }",
            "fn main() { sleep(\"bad\") }",
            "fn main() { if true { sleep(0) } }",
            "fn main() { while true { sleep(0) } }",
            "fn work() { sleep(0)\nwork() }\nfn main() { work() }",
            "fn count() -> int { sleep(0)\nreturn 1 }\nfn main() { print(count()) }",
        ] { assert!(emit_source(source, "unsupported.fc").is_err(), "{source}"); }
    }
}
