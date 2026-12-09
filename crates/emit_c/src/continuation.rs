//! Research-only emitter. Rejects all HIR outside the supported subset.
use fastc_check::{continuation_plan::plan, hir::*};
use std::fmt::Write;

/// Emit a single parameterless task with integer, string and integer-array bindings,
/// and calls to a trusted timer marker taking a checked millisecond duration.
/// The caller supplies zero-initialized frame storage and the scheduler.
/// The generated_init helper registers the appropriate destructor.
/// The caller must initialize the Fastc runtime before dispatch for managed frames.
pub fn emit_timer_task(f: &HFn, timer: usize) -> Option<String> {
    let boundaries = plan(f, |id| id == timer)?;
    if !f.params.is_empty() || boundaries.is_empty()
        || f.locals.iter().any(|l| !matches!(l.ty, Ty::Int | Ty::Str) && !int_array(&l.ty)) {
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
    let managed = f.locals.iter().any(|l| l.ty == Ty::Str || int_array(&l.ty));
    let mut out = String::from("#include \"scheduler.h\"\n#include <inttypes.h>\n#include <stdio.h>\n#include <stdlib.h>\n");
    if managed { out.push_str("#include \"fastc/rt.h\"\n"); }
    out.push_str("typedef struct {\n    unsigned reserved;\n");
    for (i, local) in f.locals.iter().enumerate() {
        if stack.contains(&i) { continue; }
        let ty = if local.ty == Ty::Str { "FcStr *" } else if int_array(&local.ty) { "FcArr *" } else { "int64_t" };
        writeln!(out, "    {ty} v{i};").ok()?;
    }
    out.push_str("} generated_frame;\n");
    if managed {
        out.push_str("void generated_drop(void *ptr) {\n    generated_frame *f = ptr;\n    (void)f;\n");
        for (i, local) in f.locals.iter().enumerate().rev() {
            if stack.contains(&i) { continue; }
            if local.ty == Ty::Str {
                writeln!(out, "    fc_str_release(f->v{i}); f->v{i} = NULL;").ok()?;
            } else if int_array(&local.ty) {
                writeln!(out, "    fc_arr_release(f->v{i}); f->v{i} = NULL;").ok()?;
            }
        }
        out.push_str("}\n");
    }
    out.push_str("void generated_step(fc_task *t, uint64_t now) {\n    generated_frame *f = t->frame;\n    (void)f;\n    switch (t->pc) {\n    case 0:;\n");
    let mut pc = 0u32;
    let mut initialized = std::collections::BTreeSet::new();
    let mut released = std::collections::BTreeSet::new();
    for (statement, stmt) in f.body.stmts.iter().enumerate() {
        match &stmt.kind {
            HStmtKind::Let { local, value } => {
                if *local >= f.locals.len() || value.ty != f.locals[*local].ty || initialized.contains(local) {
                    return None;
                }
                let dst = slot(*local);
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
                    let value = integer(duration, &initialized, &slot)?;
                    writeln!(out, "    int64_t duration_{pc} = {value};").ok()?;
                    writeln!(out, "    if (duration_{pc} < 0 || (uint64_t)duration_{pc} > UINT64_MAX / UINT64_C(1000000)) abort();").ok()?;
                    writeln!(out, "    uint64_t delay_{pc} = (uint64_t)duration_{pc} * UINT64_C(1000000);").ok()?;
                    format!("delay_{pc}")
                };
                // Only built-in strings and integer arrays are eligible.
                // Unsupported HIR causes the entire emission to be discarded.
                for id in initialized.iter().rev().copied() {
                    if released.contains(&id) || last_read.get(&id).is_some_and(|last| *last > statement) { continue; }
                    let release = match &f.locals[id].ty {
                        Ty::Str => "fc_str_release",
                        ty if int_array(ty) => "fc_arr_release",
                        _ => continue,
                    };
                    let src = slot(id);
                    writeln!(out, "    {release}({src}); {src} = NULL;").ok()?;
                    released.insert(id);
                }
                pc = pc.checked_add(1)?;
                writeln!(out, "    if (now > UINT64_MAX - {ns}) abort();\n    if (!fc_task_suspend(t, {pc}, now + {ns})) abort();\n    return;\n    case {pc}:;").ok()?;
            }
            HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print, args), ty: Ty::Unit }) => {
                let [arg] = args.as_slice() else { return None; };
                if let HExprKind::Local(id) = &arg.kind {
                    if arg.ty == Ty::Str && initialized.contains(id) && f.locals.get(*id)?.ty == Ty::Str {
                        let src = slot(*id);
                        writeln!(out, "    fwrite({src}->ptr, 1, {src}->len, stdout); fputc('\\n', stdout);").ok()?;
                        continue;
                    }
                }
                let value = integer(arg, &initialized, &slot)?;
                writeln!(out, "    printf(\"%\" PRId64 \"\\n\", {value});").ok()?;
            }
            HStmtKind::Return(None) => {}
            _ => return None,
        }
    }
    for id in stack.iter().rev() {
        if !initialized.contains(id) || released.contains(id) { continue; }
        let release = match &f.locals[*id].ty {
            Ty::Str => "fc_str_release",
            ty if int_array(ty) => "fc_arr_release",
            _ => continue,
        };
        let src = slot(*id);
        writeln!(out, "    {release}({src}); {src} = NULL;").ok()?;
    }
    out.push_str("    if (!fc_task_finish(t)) abort();\n    return;\n    default: abort();\n    }\n}\n");
    writeln!(out, "void generated_init(fc_task *task, generated_frame *frame) {{\n    *frame = (generated_frame){{0}};\n    fc_task_init(task, frame, generated_step, {});\n}}", if managed { "generated_drop" } else { "NULL" }).ok()?;
    let mut declarations = String::new();
    for id in &stack {
        let ty = match &f.locals[*id].ty { Ty::Str => "FcStr *", ty if int_array(ty) => "FcArr *", _ => "int64_t" };
        writeln!(declarations, "    {ty} stack_v{id} = 0;").ok()?;
        // A dead binding may be assigned but never read.
        writeln!(declarations, "    (void)&stack_v{id};").ok()?;
    }
    out = out.replace("    switch (t->pc)", &format!("{declarations}    switch (t->pc)"));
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
        HFn {
            name: "work".into(), instance: 0, params: vec![], ret: Ty::Unit,
            errs: None, locals: vec![Local { name: "value".into(), ty: Ty::Int,
                kind: LocalKind::Var, mutable: false }],
            body: HBlock { end_line: 4, stmts: vec![
                HStmt { line: 1, kind: HStmtKind::Let { local: 0, value: HExpr { kind: HExprKind::Int(42), ty: Ty::Int } } },
                HStmt { line: 2, kind: HStmtKind::Expr(HExpr { kind: HExprKind::Call(1, vec![HExpr { kind: HExprKind::Int(20), ty: Ty::Int }]), ty: Ty::Unit }) },
                HStmt { line: 3, kind: HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print, vec![HExpr { kind: HExprKind::Local(0), ty: Ty::Int }]), ty: Ty::Unit }) },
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
        for (c, expected) in [(c, &b"42\n"[..]), (compact, &b"7\n42\n9\n"[..]), (dynamic, &b"42\n"[..]), (multiple, &b"7\n9\n"[..]), (managed_native_fixture(&managed_fixture()), &b"hello\n"[..]), (managed_native_fixture(&array_fixture()), &b"6\n"[..]), (managed_native_fixture(&retained_fixture()), &b"hello\nhello\n6\n6\n"[..]), (managed_native_fixture(&transient_fixture()), &b"before\nbefore\n6\n"[..])] {
        std::fs::write(&source, c).unwrap();
        for cc in ["gcc", "clang"] {
            for flags in [&["-O2"][..], &["-O0", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all"][..]] {
            let status = std::process::Command::new(cc).args(["-std=gnu11", "-Wall", "-Wextra", "-Werror"]).args(flags).arg("-I").arg(&root).arg("-I").arg(runtime.join("include")).arg(root.join("scheduler.c")).args(["alloc.c", "fmt.c", "map.c", "rt.c", "str.c"].map(|name| runtime.join("src").join(name))).arg(&source).arg("-lm").arg("-o").arg(&binary).status().unwrap();
            assert!(status.success());
            let output = std::process::Command::new(&binary).output().unwrap();
            assert!(output.status.success(), "compiler={cc}, flags={flags:?}, expected={expected:?}, status={}, stdout={}, stderr={}", output.status, String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert_eq!(output.stdout, expected, "compiler={cc}, flags={flags:?}");
            }
        }
        }
    }
}
