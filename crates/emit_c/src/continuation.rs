//! Research-only emitter. Rejects all HIR outside the supported subset.
use fastc_check::{continuation_plan::{plan, plan_with_failures}, hir::*};
use std::fmt::Write;

/// Emit a single parameterless task with integer, string and integer-array bindings,
/// and calls to a trusted timer marker taking a checked millisecond duration.
/// The caller supplies zero-initialized frame storage and the scheduler.
/// The generated_init helper registers the appropriate destructor.
/// The caller must initialize the Fastc runtime before dispatch for managed frames.
pub fn emit_timer_task(f: &HFn, timer: usize) -> Option<String> {
    emit_task(f, timer, None)
}

mod values;
pub mod pipeline;
mod graph;

/// Checked-program research entry point with canonical layouts and ownership
/// helpers for composite managed values. No production scheduler integration.
pub fn emit_timer_task_in_program(program: &HProgram, function: usize, timer: usize) -> Option<String> {
    let f = program.fns.get(function)?;
    let marker = program.fns.get(timer)?;
    if marker.ret != Ty::Unit || marker.errs.is_some() || marker.params.len() != 1
        || marker.locals.get(marker.params[0])?.ty != Ty::Int || function == timer {
        return None;
    }
    // The contextual verifier bounds expressions and layouts before invoking
    // the generic planner or canonical emitter on potentially malformed HIR.
    let support = values::Support::new(program, f, timer)?;
    emit_task(f, timer, Some(&support))
}

fn emit_task(f: &HFn, timer: usize, support: Option<&values::Support>) -> Option<String> {
    let boundaries = if support.is_some() { plan_with_failures(f, |id| id == timer)? } else { plan(f, |id| id == timer)? };
    if boundaries.is_empty() || (support.is_none() && (!f.params.is_empty()
        || f.locals.iter().any(|l| !matches!(l.ty, Ty::Int | Ty::Str) && !int_array(&l.ty)))) {
        return None;
    }
    // Last explicit read in the supported straight-line subset.
    let mut last_read = std::collections::BTreeMap::new();
    for (statement, stmt) in f.body.stmts.iter().enumerate() {
        fastc_check::visit::by_ref::walk_stmt(stmt, &mut |node| {
            if let fastc_check::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node {
                last_read.insert(*id, statement);
            }
        });
    }
    let mut stack = std::collections::BTreeSet::new();
    for (statement, stmt) in f.body.stmts.iter().enumerate() {
        if let HStmtKind::Let { local, .. } = &stmt.kind {
            if !boundaries.iter().any(|b| statement < b.statement
                    && last_read.get(local).is_some_and(|last| *last > b.statement)) {
                stack.insert(*local);
            }
        }
    }
    let slot = |id: LocalId| if stack.contains(&id) { format!("stack_v{id}") } else { format!("f->v{id}") };
    let managed = f.locals.iter().any(|l| l.ty.needs_drop());
    let zero = |id: LocalId| support.map_or_else(|| if f.locals[id].ty.needs_drop() { "NULL".into() } else { "0".into() }, |s| s.layouts[id].zero.clone());
    let ctype = |id: LocalId| support.map_or_else(|| if f.locals[id].ty == Ty::Str { "FcStr *".into() } else if int_array(&f.locals[id].ty) { "FcArr *".into() } else { "int64_t".into() }, |s| s.layouts[id].ctype.clone());
    let release = |id: LocalId| -> Option<String> {
        if !f.locals[id].ty.needs_drop() { return None; }
        let value = slot(id);
        let drop = support.map_or_else(|| format!("{}({value});", if f.locals[id].ty == Ty::Str { "fc_str_release" } else { "fc_arr_release" }), |s| s.layouts[id].release.replace("@value@", &value));
        Some(format!("{drop} {value} = {};{}", zero(id), if support.is_some() && !stack.contains(&id) { format!(" f->live_{id} = false;") } else { String::new() }))
    };
    let mut out = String::from("#include \"scheduler.h\"\n#include <inttypes.h>\n#include <stdio.h>\n#include <stdlib.h>\n");
    if managed { out.push_str("#include \"fastc/rt.h\"\n"); }
    if let Some(s) = support { out.push_str(&s.preamble); }
    if let Some(error) = support.and_then(|s| s.error_layout.as_ref()) {
        writeln!(out, "typedef {} generated_error;\ntypedef struct {{ bool has_error; generated_error error; size_t line; }} generated_result;", error.ctype).ok()?;
        let drop_owned = error.release.replace("@value@", "(*error)");
        writeln!(out, "void generated_error_drop(generated_error *error) {{ if (error) {{ {drop_owned} *error = {}; }} }}", error.zero).ok()?;
        let drop = error.release.replace("@value@", "result->error");
        writeln!(out, "void generated_result_drop(generated_result *result) {{\n    if (result && result->has_error) {{ {drop} result->error = {}; result->has_error = false; }}\n}}", error.zero).ok()?;
        writeln!(out, "bool generated_take_error(generated_result *result, {} *out) {{\n    if (!result || !out || !result->has_error) return false;\n    *out = result->error; result->error = {}; result->has_error = false; return true;\n}}", error.ctype, error.zero).ok()?;
    }
    out.push_str("typedef struct {\n    uint32_t resume_pc;\n");
    if f.errs.is_some() { out.push_str("    generated_result *result;\n"); }
    for (i, local) in f.locals.iter().enumerate() {
        if stack.contains(&i) { continue; }
        let ty = ctype(i);
        writeln!(out, "    {ty} v{i};").ok()?;
        if support.is_some() && local.ty.needs_drop() { writeln!(out, "    bool live_{i};").ok()?; }
    }
    out.push_str("} generated_frame;\n");
    if managed {
        out.push_str("void generated_drop(void *ptr) {\n    generated_frame *f = ptr;\n    (void)f;\n");
        for (i, local) in f.locals.iter().enumerate().rev() {
            if stack.contains(&i) { continue; }
            if local.ty.needs_drop() {
                let drop = release(i)?;
                if support.is_some() { writeln!(out, "    if (f->live_{i}) {{ {drop} }}").ok()?; }
                else { writeln!(out, "    {drop}").ok()?; }
            }
        }
        out.push_str("}\n");
    }
    let mut declarations = String::new();
    for id in &stack {
        let ty = ctype(*id);
        writeln!(declarations, "    {ty} stack_v{id} = {};", zero(*id)).ok()?;
        // A dead binding may be assigned but never read.
        writeln!(declarations, "    (void)&stack_v{id};").ok()?;
    }
    out.push_str("void generated_step(fc_task *t, uint64_t now) {\n    if (!t || t->state != FC_RUNNING || !t->frame) abort();\n    generated_frame *f = t->frame;\n    if (t->pc != f->resume_pc) abort();\n    (void)f;\n");
    out.push_str(&declarations);
    out.push_str("    switch (t->pc) {\n    case 0:;\n");
    let mut pc = 0u32;
    let mut initialized: std::collections::BTreeSet<_> = f.params.iter().copied().collect();
    let mut released = std::collections::BTreeSet::new();
    for (statement, stmt) in f.body.stmts.iter().enumerate() {
        match &stmt.kind {
            HStmtKind::Let { local, value } => {
                if *local >= f.locals.len() || value.ty != f.locals[*local].ty || initialized.contains(local) {
                    return None;
                }
                let dst = slot(*local);
                if let Some(s) = support {
                    if let HExprKind::Local(id) = &value.kind {
                        if value.ty.needs_drop() && last_read.get(id) == Some(&statement) {
                            let src = slot(*id);
                            writeln!(out, "    {dst} = {src}; {src} = {};", zero(*id)).ok()?;
                            if !stack.contains(id) { writeln!(out, "    f->live_{id} = false;").ok()?; }
                            released.insert(*id);
                        } else {
                            let value = s.layouts[*id].retain.replace("@value@", &slot(*id));
                            writeln!(out, "    {dst} = {value};").ok()?;
                        }
                    } else { writeln!(out, "    {dst} = {};", s.call(statement, &slot)?).ok()?; }
                    if value.ty.needs_drop() && !stack.contains(local) { writeln!(out, "    f->live_{local} = true;").ok()?; }
                    initialized.insert(*local);
                    continue;
                }
                if let HExprKind::Array(items) = &value.kind {
                    if !int_array(&value.ty) { return None; }
                    writeln!(out, "    {dst} = fc_arr_new(&fc_t_int, {});", items.len()).ok()?;
                    for item in items {
                        let item = integer(item, &initialized, &slot)?;
                        writeln!(out, "    {{ int64_t item = {item}; fc_arr_push(&{dst}, &item); }}").ok()?;
                    }
                    initialized.insert(*local);
                    continue;
                }
                // A final-use alias can transfer its owning reference.
                if let HExprKind::Local(id) = &value.kind {
                    if (value.ty == Ty::Str || int_array(&value.ty))
                        && initialized.contains(id) && !released.contains(id)
                        && f.locals.get(*id)?.ty == value.ty
                        && last_read.get(id) == Some(&statement) {
                        let src = slot(*id);
                        writeln!(out, "    {dst} = {src}; {src} = NULL;").ok()?;
                        released.insert(*id);
                        initialized.insert(*local);
                        continue;
                    }
                }
                let value = match &value.kind {
                    HExprKind::Local(id) if int_array(&value.ty) && initialized.contains(id) && f.locals.get(*id)?.ty == value.ty => format!("fc_arr_retain({})", slot(*id)),
                    // A long text (a constant's, used many times) is left to
                    // the general lowering, which writes it once as a static.
                    HExprKind::Str(s) if value.ty == Ty::Str && s.len() > crate::writer::LONG_TEXT => return None,
                    HExprKind::Str(s) if value.ty == Ty::Str => {
                        let bytes = s.as_bytes().iter().map(|b| format!("\\{:03o}", b)).collect::<String>();
                        format!("fc_str_new(\"{bytes}\", {})", s.len())
                    }
                    HExprKind::Local(id) if value.ty == Ty::Str && initialized.contains(id) && f.locals.get(*id)?.ty == Ty::Str => format!("fc_str_retain({})", slot(*id)),
                    _ => integer(value, &initialized, &slot)?,
                };
                writeln!(out, "    {dst} = {value};").ok()?;
                initialized.insert(*local);
            }
            HStmtKind::Expr(HExpr { kind: HExprKind::Call(id, args), ty: Ty::Unit }) if *id == timer => {
                let [duration] = args.as_slice() else { return None; };
                let ns = if let HExprKind::Int(ms) = &duration.kind {
                    if duration.ty != Ty::Int { return None; }
                    format!("UINT64_C({})", u64::try_from(*ms).ok()?.checked_mul(1_000_000)?)
                } else {
                    let value = if let Some(s) = support { s.call(statement, &slot)? } else { integer(duration, &initialized, &slot)? };
                    writeln!(out, "    int64_t duration_{pc} = {value};").ok()?;
                    writeln!(out, "    if (duration_{pc} < 0 || (uint64_t)duration_{pc} > UINT64_MAX / UINT64_C(1000000)) abort();").ok()?;
                    writeln!(out, "    uint64_t delay_{pc} = (uint64_t)duration_{pc} * UINT64_C(1000000);").ok()?;
                    format!("delay_{pc}")
                };
                // Only built-in strings and integer arrays are eligible.
                // Unsupported HIR causes the entire emission to be discarded.
                for id in initialized.iter().rev().copied() {
                    if released.contains(&id) || last_read.get(&id).is_some_and(|last| *last > statement) { continue; }
                    let Some(drop) = release(id) else { continue; };
                    writeln!(out, "    {drop}").ok()?;
                    released.insert(id);
                }
                pc = pc.checked_add(1)?;
                writeln!(out, "    if (now > UINT64_MAX - {ns}) abort();\n    f->resume_pc = {pc};\n    if (!fc_task_suspend(t, {pc}, now + {ns})) abort();\n    return;\n    case {pc}:;").ok()?;
                if support.is_some() {
                    for &id in &initialized {
                        if !stack.contains(&id) && f.locals[id].ty.needs_drop()
                            && !released.contains(&id)
                            && last_read.get(&id).is_some_and(|last| *last > statement) {
                            writeln!(out, "    if (!f->live_{id}) abort();").ok()?;
                        }
                    }
                }
            }
            HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(dest), args), ty: Ty::Unit }) => {
                let fd = match dest { fastc_check::hir::Out::Stdout => 1, fastc_check::hir::Out::Stderr => 2 };
                if let Some(s) = support {
                    writeln!(out, "    {};", s.call(statement, &slot)?).ok()?;
                    continue;
                }
                let [arg] = args.as_slice() else { return None; };
                if let HExprKind::Local(id) = &arg.kind {
                    if arg.ty == Ty::Str && initialized.contains(id) && f.locals.get(*id)?.ty == Ty::Str {
                        let src = slot(*id);
                        writeln!(out, "    fc_out_text_line({src}->ptr, {src}->len, {fd});").ok()?;
                        continue;
                    }
                }
                let value = integer(arg, &initialized, &slot)?;
                writeln!(out, "    fc_out_int_line({value}, {fd});").ok()?;
            }
            HStmtKind::Raise(error) => {
                let s = support?;
                let errors = f.errs.as_ref()?;
                let layout = s.error_layout.as_ref()?;
                let value = s.call(statement, &slot)?;
                let error = if errors.len() == 1 { value } else {
                    let member = errors.iter().position(|ty| *ty == error.ty)?;
                    format!("({}){{ .tag = {member}u, .u.m{member} = {value} }}", layout.ctype)
                };
                writeln!(out, "    f->result->error = {error}; f->result->has_error = true; f->result->line = {};", stmt.line).ok()?;
                for id in stack.iter().rev() {
                    if initialized.contains(id) && !released.contains(id) {
                        if let Some(drop) = release(*id) { writeln!(out, "    {drop}").ok()?; }
                    }
                }
                out.push_str("    if (!fc_task_fail(t)) abort();\n    return;\n");
                // The planner permits only terminal raises. Do not emit a second
                // stack cleanup after this path; the frame destructor owns slots.
                for id in &stack { released.insert(*id); }
            }
            HStmtKind::Return(None) => {}
            _ => return None,
        }
    }
    for id in stack.iter().rev() {
        if !initialized.contains(id) || released.contains(id) { continue; }
        let Some(drop) = release(*id) else { continue; };
        writeln!(out, "    {drop}").ok()?;
    }
    out.push_str("    if (!fc_task_finish(t)) abort();\n    return;\n    default: abort();\n    }\n}\n");
    let mut params = f.params.iter().map(|&id| format!(", {} arg_{id}", ctype(id))).collect::<String>();
    if f.errs.is_some() { params.push_str(", generated_result *result"); }
    writeln!(out, "void generated_init(fc_task *task, generated_frame *frame{params}) {{\n    if (!task || !frame) abort();\n    *frame = (generated_frame){{0}};").ok()?;
    if f.errs.is_some() { out.push_str("    if (!result) abort();\n    *result = (generated_result){0}; frame->result = result;\n"); }
    for &id in &f.params {
        let arg = format!("arg_{id}");
        let value = support.filter(|_| f.locals[id].ty.needs_drop()).map_or_else(|| arg.clone(), |s| s.layouts[id].retain.replace("@value@", &arg));
        writeln!(out, "    frame->v{id} = {value};").ok()?;
        if f.locals[id].ty.needs_drop() { writeln!(out, "    frame->live_{id} = true;").ok()?; }
    }
    writeln!(out, "    fc_task_init(task, frame, generated_step, {});\n}}", if managed { "generated_drop" } else { "NULL" }).ok()?;

    Some(out)
}

fn int_array(ty: &Ty) -> bool {
    matches!(ty, Ty::Array(t) if **t == Ty::Int)
}

fn integer(e: &HExpr, initialized: &std::collections::BTreeSet<LocalId>, slot: &impl Fn(LocalId) -> String) -> Option<String> {
    if e.ty != Ty::Int { return None; }
    match &e.kind {
        HExprKind::Int(i64::MIN) => Some("INT64_MIN".into()),
        HExprKind::Int(n) if *n < 0 => Some(format!("(-INT64_C({}))", n.unsigned_abs())),
        HExprKind::Int(n) => Some(format!("INT64_C({n})")),
        HExprKind::Local(id) if initialized.contains(id) => Some(slot(*id)),
        HExprKind::Builtin(Builtin::SumInt, args) => {
            let [HExpr { kind: HExprKind::Local(id), ty }] = args.as_slice() else { return None; };
            if !int_array(ty) || !initialized.contains(id) { return None; }
            Some(format!("fc_arr_sum_int({}, \"continuation\", 0)", slot(*id)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> HFn {
        HFn { site: None,
            name: "work".into(), instance: 0, params: vec![], ret: Ty::Unit,
            errs: None, locals: vec![Local { name: "value".into(), ty: Ty::Int,
                kind: LocalKind::Var, mutable: false, borrow: None, by_ref: false, value: false, site: None }],
            body: HBlock { end_line: 4, stmts: vec![
                HStmt { line: 1, kind: HStmtKind::Let { local: 0, value: HExpr { kind: HExprKind::Int(42), ty: Ty::Int } } },
                HStmt { line: 2, kind: HStmtKind::Expr(HExpr { kind: HExprKind::Call(1, vec![HExpr { kind: HExprKind::Int(20), ty: Ty::Int }]), ty: Ty::Unit }) },
                HStmt { line: 3, kind: HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(fastc_check::hir::Out::Stdout), vec![HExpr { kind: HExprKind::Local(0), ty: Ty::Int }]), ty: Ty::Unit }) },
            ] }, line: 1,
        }
    }
    fn checked_fixture() -> HFn {
        // The marker is an ordinary checked function, interpreted only by
        // this research harness. Normal compilation does not suspend here.
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n value = 42\n timer_marker(20)\n print(value)\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("continuation.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        assert_eq!(program.fns[0].name, "timer_marker");
        program.fns[program.main].clone()
    }
    #[test]
    fn checked_source_matches_handwritten_hir() {
        assert_eq!(emit_timer_task(&checked_fixture(), 0), emit_timer_task(&fixture(), 1));
        assert!(emit_timer_task(&checked_fixture(), 0).is_some());
    }
    fn managed_fixture() -> HFn {
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n text = \"hello\"\n alias = text\n timer_marker(20)\n print(alias)\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("managed.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        program.fns[program.main].clone()
    }
    fn array_fixture() -> HFn {
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n values = [1, 2, 3]\n alias = values\n timer_marker(20)\n print(alias.sum())\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("array.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        program.fns[program.main].clone()
    }
    fn transient_fixture() -> HFn {
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n text = \"before\"\n print(text)\n timer_marker(20)\n values = [1, 2, 3]\n print(values.sum())\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("transient.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        program.fns[program.main].clone()
    }
    #[test]
    fn transient_managed_values_use_native_storage() {
        let c = emit_timer_task(&transient_fixture(), 0).unwrap();
        assert!(!c.contains("FcStr * v0;"));
        assert!(!c.contains("FcArr * v1;"));
        assert!(c.contains("fc_str_release(stack_v0)"));
        assert!(c.contains("fc_arr_release(stack_v1)"));
    }
    fn retained_fixture() -> HFn {
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n text = \"hello\"\n alias = text\n values = [1, 2, 3]\n other = values\n timer_marker(20)\n print(text)\n print(alias)\n print(values.sum())\n print(other.sum())\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("retained.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        program.fns[program.main].clone()
    }
    #[test]
    fn retains_aliases_when_original_remains_live() {
        let c = emit_timer_task(&retained_fixture(), 0).unwrap();
        assert!(c.contains("fc_str_retain(f->v0)"));
        assert!(c.contains("fc_arr_retain(f->v2)"));
    }
    fn compact_fixture() -> HFn {
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n before = 7\n print(before)\n live = 42\n timer_marker(20)\n print(live)\n after = 9\n print(after)\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("compact.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        program.fns[program.main].clone()
    }
    #[test]
    fn scalar_frame_contains_only_cross_boundary_values() {
        let c = emit_timer_task(&compact_fixture(), 0).unwrap();
        assert!(!c.contains("int64_t v0;"));
        assert!(c.contains("int64_t v1;"));
        assert!(!c.contains("int64_t v2;"));
        assert!(c.contains("stack_v0 = INT64_C(7)"));
        assert!(c.contains("stack_v2 = INT64_C(9)"));
    }
    #[test]
    fn releases_dead_alias_before_suspension() {
        for (f, release) in [(managed_fixture(), "fc_str_release"), (array_fixture(), "fc_arr_release")] {
            let c = emit_timer_task(&f, 0).unwrap();
            let step = c.split("void generated_step").nth(1).unwrap();
            let before = step.split("fc_task_suspend").next().unwrap();
            assert!(before.contains("f->v1 = stack_v0; stack_v0 = NULL;"));
            assert!(!c.contains(" * v0;")); 
            assert!(!before.contains(&format!("{release}(stack_v0)")));
            assert!(!before.contains(&format!("{release}(f->v1)")));
        }
    }
    #[test]
    fn emits_array_frame_cleanup() {
        let c = emit_timer_task(&array_fixture(), 0).unwrap();
        for symbol in ["fc_arr_new", "fc_arr_push", "fc_arr_release", "fc_arr_sum_int"] {
            assert!(c.contains(symbol), "{symbol}");
        }
    }
    #[test]
    fn emits_managed_frame_cleanup() {
        let c = emit_timer_task(&managed_fixture(), 0).unwrap();
        assert!(c.contains("fc_str_new"));
        assert!(!c.contains("fc_str_retain"));
        assert!(c.contains("fc_str_release"));
    }
    #[test]
    fn rejects_invalid_timer_and_unsupported_source() {
        for body in ["timer_marker(-1)", "timer_marker(9223372036854775807)", "timer_marker(1 + 2)", "if true { timer_marker(1) }"] {
            let src = format!("fn timer_marker(_ms: int) {{}}\nfn main() {{\n{body}\n}}\n");
            let (ast, errors) = fastc_syntax::parse(&src);
            assert!(errors.is_empty(), "{errors:?}");
            let file = fastc_syntax::SourceFile::new("invalid_timer.fc", src.to_owned());
            let program = fastc_check::check(&ast, &file).unwrap();
            assert!(emit_timer_task(&program.fns[program.main], 0).is_none(), "{body}");
        }
    }
    #[test]
    fn dynamic_timer_is_evaluated_before_suspension() {
        let mut f = fixture();
        let HStmtKind::Expr(HExpr { kind: HExprKind::Call(_, args), .. }) = &mut f.body.stmts[1].kind else { panic!("timer fixture"); };
        args[0] = HExpr { kind: HExprKind::Local(0), ty: Ty::Int };
        let c = emit_timer_task(&f, 1).unwrap();
        assert!(c.contains("int64_t duration_0 = f->v0;"));
        assert!(c.contains("UINT64_MAX / UINT64_C(1000000)"));
        assert!(c.contains("now + delay_0"));
    }
    #[test]
    fn emits_resume_switch_and_preserves_integer() {
        let f = fixture();
        let c = emit_timer_task(&f, 1).unwrap();
        assert!(c.contains("case 1:"));
        assert!(c.contains("UINT64_C(20000000)"));
        assert!(c.contains("f->v0 = INT64_C(42)"));
        assert!(emit_timer_task(&f, 2).is_none());
    }
    fn multiple_timer_fixture() -> HFn {
        let src = "fn timer_marker(_ms: int) {}\nfn main() {\n first = 7\n timer_marker(1)\n print(first)\n second = 9\n timer_marker(second)\n print(second)\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("multiple_timer.fc", src.to_owned());
        let program = fastc_check::check(&ast, &file).unwrap();
        program.fns[program.main].clone()
    }
    #[test]
    fn multiple_boundaries_have_distinct_resume_states() {
        let c = emit_timer_task(&multiple_timer_fixture(), 0).unwrap();
        assert!(c.contains("case 1:"));
        assert!(c.contains("case 2:"));
        assert!(c.contains("fc_task_suspend(t, 1,"));
        assert!(c.contains("fc_task_suspend(t, 2,"));
    }
    fn managed_native_fixture(f: &HFn) -> String {
        let mut c = emit_timer_task(f, 0).unwrap();
        c.push_str(r#"
#include <assert.h>
static void cancel_other(fc_task *t, uint64_t now) {
    (void)now;
    assert(fc_task_cancel(t->frame));
    assert(fc_task_finish(t));
}
int main(void) {
    fc_rt_init(true);
    generated_frame frames[3] = {0};
    fc_task tasks[4];
    generated_init(&tasks[0], &frames[0]);
    generated_init(&tasks[1], &frames[1]);
    fc_task_init(&tasks[2], &tasks[1], cancel_other, NULL);
    generated_init(&tasks[3], &frames[2]);
    assert(fc_task_cancel(&tasks[3]));
    assert(fc_scheduler_run(tasks, 4));
    assert(tasks[0].state == FC_DONE && tasks[1].state == FC_CANCELLED);
    assert(fc_scheduler_run(tasks, 4));
    return fc_rt_finish(0);
}
"#);
        c
    }
    fn composite_native_fixture() -> String {
        let source = r#"
type Bundle(label: str, values: [str])
type Choice = Empty | Packed(bundle: Bundle)
fn timer_marker(_ms: int) {}
fn work(input: [str]) {
    text = "{input[0]}"
    values = [text, "leaf"]
    mapping = {"item": values}
    bundle = Bundle(label: text, values: values)
    choice = Packed(bundle: bundle)
    maybe: Choice? = choice
    nested = [maybe]
    pair = (choice, mapping)
    weight = 1.5
    ready = true
    narrow: u16 = 65535
    timer_marker(1)
    print(input.count(), bundle.label, nested.count(), mapping.count(), pair.1.count(), weight, ready, narrow)
    later = [bundle]
    timer_marker(1)
    print(later.count(), nested.count(), weight, ready, narrow)
}
fn main() {}
"#;
        let p = values::tests::checked(source);
        let mut c = emit_timer_task_in_program(&p, 1, 0).unwrap();
        c.push_str(r#"
#include <assert.h>
#include <signal.h>
#include <sys/wait.h>
#include <unistd.h>
static void reject_uninitialized_resume(FcArr *input, bool skip_pc_check) {
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
        generated_frame frame;
        fc_task task;
        generated_init(&task, &frame, input);
        task.state = FC_RUNNING;
        task.pc = 1;
        if (skip_pc_check) frame.resume_pc = 1;
        generated_step(&task, 0); /* must abort before reading absent owners */
        _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGABRT);
}
static void cancel_first(fc_task *t, uint64_t now) {
    (void)now;
    fc_task *victim = t->frame;
    assert(victim->state == FC_WAITING && victim->pc == 1);
    assert(fc_task_cancel(victim));
    assert(!fc_task_cancel(victim));
    assert(fc_task_finish(t));
}
static void cancel_second(fc_task *t, uint64_t now) {
    generated_step(t, now);
    if (t->state == FC_WAITING && t->pc == 2) assert(fc_task_cancel(t));
}
int main(void) {
    fc_rt_init(true);
    generated_frame frames[4];
    fc_task tasks[5];
    FcArr *input = fc_arr_new(&fc_t_str, 1);
    FcStr *seed = fc_str_new("seed", 4);
    fc_arr_push(&input, &seed);
    reject_uninitialized_resume(input, false);
    reject_uninitialized_resume(input, true);
    generated_init(&tasks[0], &frames[0], input);
    generated_init(&tasks[1], &frames[1], input);
    fc_task_init(&tasks[2], &tasks[1], cancel_first, NULL);
    generated_init(&tasks[3], &frames[2], input);
    generated_init(&tasks[4], &frames[3], input);
    tasks[4].step = cancel_second;
    assert(fc_task_cancel(&tasks[3])); /* only retained parameters initialized */
    FcStr *extra = fc_str_new("changed", 7);
    fc_arr_push(&input, &extra); /* caller COW must preserve captured parameters */
    assert(input->len == 2);
    fc_arr_release(input);
    /* Establish output order without assuming equal-deadline dispatch order. */
    assert(fc_scheduler_run(tasks, 1));
    assert(fc_scheduler_run(tasks + 1, 4));
    assert(tasks[0].state == FC_DONE);
    assert(tasks[1].state == FC_CANCELLED && tasks[3].state == FC_CANCELLED);
    assert(tasks[4].state == FC_CANCELLED && tasks[4].pc == 2);
    assert(fc_scheduler_run(tasks, 5));
    for (size_t i = 0; i < 4; i++) generated_drop(&frames[i]); /* idempotent */
    return fc_rt_finish(0);
}
"#);
        c
    }
    fn typed_failure_native_fixture(fails: bool, union: bool) -> String {
        let exit = if fails { "return Broken(message: text, items: copy)" } else { "print(copy.count())" };
        let errors = if union { "Broken | Other" } else { "Broken" };
        let source = format!(r#"
type Broken(message: str, items: [str])
type Other(code: int)
fn timer_marker(_ms: int) {{}}
fn work(input: [str]) -> ! {errors} {{
    text = "{{input[0]}}"
    data = [text]
    timer_marker(1)
    copy = data
    timer_marker(1)
    {exit}
}}
fn main() {{}}
"#);
        let p = values::tests::checked(&source);
        let mut c = emit_timer_task_in_program(&p, 1, 0).unwrap();
        c.push_str(r#"
#include <assert.h>
static void cancel_waiting(fc_task *t, uint64_t now) {
    (void)now;
    fc_task *victim = t->frame;
    assert(victim->state == FC_WAITING);
    assert(fc_task_cancel(victim));
    assert(fc_task_finish(t));
}
int main(void) {
    fc_rt_init(true);
    generated_frame frames[3];
    generated_result results[3];
    fc_task tasks[4];
    FcArr *input = fc_arr_new(&fc_t_str, 1);
    FcStr *seed = fc_str_new("seed", 4);
    fc_arr_push(&input, &seed);
    generated_init(&tasks[0], &frames[0], input, &results[0]);
    generated_init(&tasks[1], &frames[1], input, &results[1]);
    fc_task_init(&tasks[2], &tasks[1], cancel_waiting, NULL);
    generated_init(&tasks[3], &frames[2], input, &results[2]);
    assert(fc_task_cancel(&tasks[3]));
    fc_arr_release(input);
    assert(fc_scheduler_run(tasks, 4));
    assert(tasks[1].state == FC_CANCELLED && tasks[3].state == FC_CANCELLED);
    assert(!results[1].has_error && !results[2].has_error);
"#);
        if fails {
            let tag = p.fns[1].errs.as_ref().unwrap().iter().position(|ty| matches!(ty, Ty::Record(r) if r.name == "Broken")).unwrap();
            let payload = if union { format!("error.u.m{tag}") } else { "error".to_owned() };
            let tag_check = if union { format!("assert(error.tag == {tag});") } else { String::new() };
            writeln!(c, r#"
    assert(tasks[0].state == FC_FAILED && !fc_task_fail(&tasks[0]));
    assert(!fc_task_finish(&tasks[0]) && !fc_task_cancel(&tasks[0]));
    assert(results[0].has_error && results[0].line > 0);
    generated_error error;
    assert(generated_take_error(&results[0], &error));
    assert(!generated_take_error(&results[0], &error));
    generated_result_drop(&results[0]);
    {tag_check}
    assert({payload}.message_->len == 4);
    assert(memcmp({payload}.message_->ptr, "seed", 4) == 0);
    assert({payload}.items_->len == 1);
    generated_error_drop(&error);
    generated_error_drop(&error);
"#).unwrap();
        } else {
            c.push_str("    assert(tasks[0].state == FC_DONE && !results[0].has_error);\n");
        }
        c.push_str(r#"
    for (size_t i = 0; i < 3; i++) { generated_result_drop(&results[i]); generated_drop(&frames[i]); }
    assert(fc_scheduler_run(tasks, 4));
    return fc_rt_finish(0);
}
"#);
        c
    }
    fn result_cancellation_native_fixture() -> String {
        let generated = pipeline::emit_source(include_str!("../../../research/continuations/results.fc"), "results.fc").unwrap();
        // Replace only the known top-level launcher in this test, retaining
        // exactly the same generated frame/steps as the complete source run.
        let (body, _) = generated.rsplit_once("\nint main(void) {").unwrap();
        let mut c = body.to_owned();
        c.push_str(r#"
#include <assert.h>
int main(void) {
    fc_rt_init(true);
    for (uint32_t stop = 0; stop <= 7; stop++) {
        generated_frame frame = {0};
        fc_task task;
        generated_init(&task, &frame);
        for (uint32_t step = 0; step < stop; step++) {
            assert(task.state == FC_READY || task.state == FC_WAITING);
            task.state = FC_RUNNING;
            generated_step(&task, 0);
            assert(task.state == FC_WAITING && task.pc == step + 1);
        }
        assert(fc_task_cancel(&task));
        assert(!fc_task_cancel(&task));
        assert(task.state == FC_CANCELLED && !task.frame);
        generated_drop(&frame);
    }
    return fc_rt_finish(0);
}
"#);
        c
    }
    fn branch_cancellation_native_fixture() -> String {
        let generated = pipeline::emit_source(include_str!("../../../research/continuations/branches-cancel.fc"), "branches-cancel.fc").unwrap();
        let (body, _) = generated.rsplit_once("\nint main(void) {").unwrap();
        let mut c = body.to_owned();
        c.push_str(r#"
#include <assert.h>
#include <signal.h>
#include <sys/wait.h>
#include <unistd.h>
static void reject_bad_branch_resume(bool skip_pc_check) {
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
        generated_frame frame = {0};
        fc_task task;
        generated_init(&task, &frame);
        task.state = FC_RUNNING;
        task.pc = 1; /* skip the first work(flag) argument binding */
        if (skip_pc_check) frame.resume_pc = 1;
        /* The skipped binding may reside on the native stack, not in
           the persistent frame. Its initialization guard must still abort. */
        generated_step(&task, 0); /* must abort before reading missing flag */
        _exit(0);
    }
    int status;
    assert(waitpid(child, &status, 0) == child);
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGABRT);
}
int main(void) {
    fc_rt_init(true);
    reject_bad_branch_resume(false);
    reject_bad_branch_resume(true);
    for (uint32_t stop = 0; stop <= 5; stop++) {
        generated_frame frame = {0};
        fc_task task;
        generated_init(&task, &frame);
        uint32_t previous = 0;
        for (uint32_t step = 0; step < stop; step++) {
            task.state = FC_RUNNING;
            generated_step(&task, 0);
            assert(task.state == FC_WAITING && task.pc > previous);
            assert(frame.resume_pc == task.pc);
            previous = task.pc;
        }
        assert(fc_task_cancel(&task));
        assert(!fc_task_cancel(&task));
        assert(task.state == FC_CANCELLED && !task.frame);
        generated_drop(&frame);
    }
    generated_frame frame = {0};
    fc_task task;
    generated_init(&task, &frame);
    assert(fc_scheduler_run(&task, 1) && task.state == FC_DONE);
    generated_drop(&frame);
    return fc_rt_finish(0);
}
"#);
        c
    }
    #[test]
    #[ignore = "requires GCC and Clang; run explicitly for native research validation"]
    fn generated_c_executes_with_native_scheduler() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../research/continuations");
        let dir = std::env::temp_dir().join(format!("fastc-continuation-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(dir.clone());
        let source = dir.join("generated.c");
        let binary = dir.join("generated");
        let mut c = emit_timer_task(&checked_fixture(), 0).unwrap();
        c.push_str("int main(void) { generated_frame frame = {0}; fc_task task; generated_init(&task, &frame); return fc_scheduler_run(&task, 1) ? 0 : 1; }\n");
        let mut dynamic = fixture();
        let HStmtKind::Expr(HExpr { kind: HExprKind::Call(_, args), .. }) = &mut dynamic.body.stmts[1].kind else { panic!("timer fixture"); };
        args[0] = HExpr { kind: HExprKind::Local(0), ty: Ty::Int };
        let mut dynamic = emit_timer_task(&dynamic, 1).unwrap();
        dynamic.push_str("int main(void) { generated_frame frame = {0}; fc_task task; generated_init(&task, &frame); return fc_scheduler_run(&task, 1) ? 0 : 1; }\n");
        let mut compact = emit_timer_task(&compact_fixture(), 0).unwrap();
        compact.push_str("int main(void) { generated_frame frame = {0}; fc_task task; generated_init(&task, &frame); if (sizeof(int64_t) == 8 && _Alignof(int64_t) == 8 && sizeof(unsigned) == 4 && sizeof(frame) != 16) return 2; return fc_scheduler_run(&task, 1) ? 0 : 1; }\n");
        let mut multiple = emit_timer_task(&multiple_timer_fixture(), 0).unwrap();
        multiple.push_str("int main(void) { generated_frame frame = {0}; fc_task task; generated_init(&task, &frame); return fc_scheduler_run(&task, 1) ? 0 : 1; }\n");
        let runtime = root.join("../../runtime");
        let mut native_executions = 0usize;
        for (c, expected) in [(c, &b"42\n"[..]), (compact, &b"7\n42\n9\n"[..]), (dynamic, &b"42\n"[..]), (multiple, &b"7\n9\n"[..]), (managed_native_fixture(&managed_fixture()), &b"hello\n"[..]), (managed_native_fixture(&array_fixture()), &b"6\n"[..]), (managed_native_fixture(&retained_fixture()), &b"hello\nhello\n6\n6\n"[..]), (managed_native_fixture(&transient_fixture()), &b"before\nbefore\n6\n"[..]), (composite_native_fixture(), &b"1 seed 1 1 1 1.5 true 65535\n1 1 1.5 true 65535\n1 seed 1 1 1 1.5 true 65535\n"[..]), (typed_failure_native_fixture(true, true), &b""[..]), (typed_failure_native_fixture(false, true), &b"1\n"[..]), (typed_failure_native_fixture(true, false), &b""[..]), (pipeline::emit_source(include_str!("../../../research/continuations/integration.fc"), "integration.fc").unwrap(), &b"starting\ncaller\ncaller\nstarting\nsecond\nsecond\ncaller\n"[..]), (pipeline::emit_source(include_str!("../../../research/continuations/results.fc"), "results.fc").unwrap(), &b"seed seed seed! seed seed!! seed!!\n"[..]), (result_cancellation_native_fixture(), &b""[..]), (pipeline::emit_source(include_str!("../../../research/continuations/branches.fc"), "branches.fc").unwrap(), &b"left:yes left:shared\nnested\nleft:shared\n2\nright:no right:shared\nright:shared\njoined\nshort\n"[..]), (branch_cancellation_native_fixture(), &b""[..]), (pipeline::emit_source(include_str!("../../../research/continuations/loops.fc"), "loops.fc").unwrap(), &b"seed seed!\n0:0\n0:1\nseed! seed!!\n1:0\n1:1\nseed!! seed!!!\n2:0\n2:1\n3 seed!!!\n"[..]), (pipeline::emit_source(include_str!("../../../research/continuations/direct-reachability.fc"), "reachability.fc").unwrap(), &b"10 120\n"[..]), (pipeline::emit_source("sync fn square(x: int) -> int = x * x\nfn main() { print(square(9)) }", "direct.fc").unwrap(), &b"81\n"[..])] {
        std::fs::write(&source, c).unwrap();
        for cc in ["gcc", "clang"] {
            for flags in [&["-O0", "-g", "-DFC_DEBUG"][..], &["-O2"][..], &["-O0", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all"][..]] {
            let status = std::process::Command::new(cc).args(["-std=gnu11", "-Wall", "-Wextra", "-Werror"]).args(flags).arg("-I").arg(&root).arg("-I").arg(runtime.join("include")).arg(root.join("scheduler.c")).args(["alloc.c", "fmt.c", "map.c", "rt.c", "str.c"].map(|name| runtime.join("src").join(name))).arg(&source).arg("-lm").arg("-o").arg(&binary).status().unwrap();
            assert!(status.success());
            let output = std::process::Command::new(&binary).output().unwrap();
            assert!(output.status.success(), "compiler={cc}, flags={flags:?}, expected={expected:?}, status={}, stdout={}, stderr={}", output.status, String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert_eq!(output.stdout, expected, "compiler={cc}, flags={flags:?}");
            native_executions += 1;
            }
        }
        }
        assert_eq!(native_executions, 120);
        eprintln!("validated native continuation executions={native_executions}");
    }
}
