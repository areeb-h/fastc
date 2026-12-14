//! Canonical value emission shared with the experimental continuation backend.
use super::*;
use crate::{EmitOptions, Gen};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Layout {
    pub ctype: String,
    pub zero: String,
    pub retain: String,
    pub release: String,
}
struct Evaluation { name: String, reads: Vec<LocalId> }
pub(super) struct Support {
    pub preamble: String,
    pub layouts: Vec<Layout>,
    pub error_layout: Option<Layout>,
    evaluations: BTreeMap<usize, Evaluation>,
}

impl Support {
    pub fn call(&self, statement: usize, slot: &impl Fn(LocalId) -> String) -> Option<String> {
        let evaluation = self.evaluations.get(&statement)?;
        Some(format!("{}({})", evaluation.name,
            evaluation.reads.iter().map(|&id| slot(id)).collect::<Vec<_>>().join(", ")))
    }
    pub fn new(program: &HProgram, f: &HFn, timer: usize) -> Option<Self> {
        if f.locals.len() > 4096 || f.body.stmts.len() > 4096
            || f.params.iter().any(|&id| id >= f.locals.len()) { return None; }
        for local in &f.locals {
            if !supported_type(program, &local.ty, &mut BTreeSet::new(), 0) { return None; }
        }
        // Type descriptors are emitted by the existing backend, which sees the
        // complete checked nominal table, including recursively managed fields.
        for (id, ty) in program.types.iter().enumerate() {
            if ty.variants.is_empty() || (!ty.sum && ty.variants.len() != 1) { return None; }
            let reference = TyRef { id, name: ty.name.clone(), c: ty.c.clone(), drop: ty.drop, args: Vec::new() };
            let ty = if ty.sum { Ty::Sum(reference) } else { Ty::Record(reference) };
            if !supported_type(program, &ty, &mut BTreeSet::new(), 0) { return None; }
        }
        if let Some(errors) = &f.errs {
            if errors.is_empty() || errors.iter().collect::<std::collections::HashSet<_>>().len() != errors.len()
                || errors.iter().any(|ty| !supported_type(program, ty, &mut BTreeSet::new(), 0)) { return None; }
        }
        let mut budget = 16384usize;
        // Validate every expression before handing any synthetic HIR to the
        // canonical emitter. Unknown calls, mutation and failures stay rejected.
        for stmt in &f.body.stmts {
            match &stmt.kind {
                HStmtKind::Let { value, .. } | HStmtKind::Raise(value) => if !value_supported(program, f, value, &mut budget, 0) { return None; },
                HStmtKind::Expr(HExpr { ty: Ty::Unit, kind: HExprKind::Builtin(Builtin::Print(_), args) }) => {
                    if !args.iter().all(|e| value_supported(program, f, e, &mut budget, 0)) { return None; }
                }
                HStmtKind::Expr(HExpr { ty: Ty::Unit, kind: HExprKind::Call(id, args) }) if *id == timer => {
                    let [duration] = args.as_slice() else { return None };
                    if duration.ty != Ty::Int || !value_supported(program, f, duration, &mut budget, 0) { return None; }
                }
                HStmtKind::Return(None) => {}
                _ => return None,
            }
        }
        if plan_with_failures(f, |id| id == timer)?.is_empty() { return None; }
        let mut generator = Gen::new(program, "continuation.fc", EmitOptions::default(), false, &[]);
        let layouts = f.locals.iter().map(|local| {
            let ty = &local.ty;
            Layout { ctype: generator.ctype(ty), zero: generator.zero(ty),
                retain: if ty.needs_drop() { generator.retain(ty, "@value@") } else { "@value@".into() },
                release: if ty.needs_drop() { generator.release(ty, "@value@") } else { String::new() } }
        }).collect();
        let error_layout = f.errs.as_ref().map(|errors| {
            let ty = error_of(errors);
            Layout { ctype: generator.ctype(&ty), zero: generator.zero(&ty),
                retain: if ty.needs_drop() { generator.retain(&ty, "@value@") } else { "@value@".into() },
                release: if ty.needs_drop() { generator.release(&ty, "@value@") } else { String::new() } }
        });
        let mut evaluations = BTreeMap::new();
        let mut prototypes = String::new();
        for (statement, stmt) in f.body.stmts.iter().enumerate() {
            let (expr, print) = match &stmt.kind {
                HStmtKind::Let { value: HExpr { kind: HExprKind::Local(_), .. }, .. } => continue,
                HStmtKind::Let { value, .. } | HStmtKind::Raise(value) => (value, false),
                HStmtKind::Expr(e @ HExpr { kind: HExprKind::Builtin(Builtin::Print(_), _), .. }) => (e, true),
                HStmtKind::Expr(HExpr { kind: HExprKind::Call(_, args), .. }) => {
                    if matches!(args[0].kind, HExprKind::Int(_)) { continue; }
                    (&args[0], false)
                },
                HStmtKind::Return(None) => continue,
                _ => return None,
            };
            let mut reads = BTreeSet::new();
            fastc_check::visit::by_ref::walk_expr(expr, &mut |node| {
                if let fastc_check::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node { reads.insert(*id); }
            });
            let reads: Vec<_> = reads.into_iter().collect();
            let remap: BTreeMap<_, _> = reads.iter().enumerate().map(|(to, from)| (*from, to)).collect();
            let mut value = expr.clone();
            fastc_check::visit::by_mut::walk_expr(&mut value, &mut |node| {
                if let fastc_check::visit::by_mut::NodeMut::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node { *id = remap[id]; }
            });
            let mut name = format!("__fc_cont_value_{statement}");
            while program.fns.iter().any(|f| f.name == name) { name.push('_'); }
            let body = if print { vec![HStmt { line: stmt.line, kind: HStmtKind::Expr(value) }, HStmt { line: stmt.line, kind: HStmtKind::Return(None) }] }
                else { vec![HStmt { line: stmt.line, kind: HStmtKind::Return(Some(value)) }] };
            let helper = HFn { site: None, name, instance: 0, params: (0..reads.len()).collect(), ret: expr.ty.clone(), errs: None,
                locals: reads.iter().map(|&id| { let mut local = f.locals[id].clone(); local.kind = LocalKind::Param; local.mutable = false; local }).collect(),
                body: HBlock { stmts: body, end_line: stmt.line }, line: stmt.line };
            let symbol = crate::c::fn_name(&helper);
            writeln!(prototypes, "static __attribute__((unused)) {};", generator.signature(&helper)).ok()?;
            generator.function(&helper);
            evaluations.insert(statement, Evaluation { name: symbol, reads });
        }
        let types = generator.types();
        let preamble = format!("#include \"fastc/rt.h\"\n{types}{}\n{}\n", generator.statics, format_args!("{prototypes}{}", generator.out));
        Some(Self { preamble, layouts, error_layout, evaluations })
    }
}

fn supported_type(p: &HProgram, ty: &Ty, visiting: &mut BTreeSet<usize>, depth: usize) -> bool {
    if depth > 64 { return false; }
    match ty {
        Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Str => true,
        Ty::Array(t) | Ty::Opt(t) => supported_type(p, t, visiting, depth + 1),
        Ty::Map(k, v) => matches!(**k, Ty::Int | Ty::Fixed(_) | Ty::Bool | Ty::Str)
            && supported_type(p, v, visiting, depth + 1),
        Ty::Tuple(ts) => ts.iter().all(|t| supported_type(p, t, visiting, depth + 1)),
        Ty::Record(r) | Ty::Sum(r) => {
            let Some(t) = p.types.get(r.id) else { return false };
            if t.name != r.name || t.drop != r.drop || t.sum != matches!(ty, Ty::Sum(_))
                || t.drop != t.variants.iter().any(|v| v.fields.iter().any(|(_, ty)| ty.needs_drop()))
                || !finite_layout(p, ty, &mut BTreeSet::new(), 0) { return false; }
            if !visiting.insert(r.id) { return true; }
            let ok = t.variants.iter().all(|v| v.fields.iter().all(|(_, t)| supported_type(p, t, visiting, depth + 1)));
            visiting.remove(&r.id); ok
        }
        _ => false,
    }
}

fn value_supported(p: &HProgram, f: &HFn, e: &HExpr, budget: &mut usize, depth: usize) -> bool {
    if depth > 64 || *budget == 0 || !supported_type(p, &e.ty, &mut BTreeSet::new(), 0) { return false; }
    *budget -= 1;
    let mut check = |e: &HExpr| value_supported(p, f, e, budget, depth + 1);
    match &e.kind {
        HExprKind::Local(id) => f.locals.get(*id).is_some_and(|l| l.ty == e.ty),
        HExprKind::Int(_) => e.ty.is_integer(),
        HExprKind::Float(_) => e.ty == Ty::Float,
        HExprKind::Bool(_) => e.ty == Ty::Bool,
        HExprKind::Str(_) => e.ty == Ty::Str,
        HExprKind::Interp(pieces) => e.ty == Ty::Str && pieces.iter().all(|piece| match piece {
            HPiece::Lit(_) => true, HPiece::Hole(value, None) => check(value), _ => false,
        }),
        HExprKind::Array(values) => matches!(&e.ty, Ty::Array(t) if values.iter().all(|v| v.ty == **t && check(v))),
        HExprKind::Map(entries) => matches!(&e.ty, Ty::Map(k, v) if entries.iter().all(|(a,b)| a.ty == **k && b.ty == **v && check(a) && check(b))),
        HExprKind::Tuple(values) => matches!(&e.ty, Ty::Tuple(ts) if ts.len() == values.len() && ts.iter().zip(values).all(|(t,v)| *t == v.ty && check(v))),
        HExprKind::Record { spread, fields } => {
            let Ty::Record(r) = &e.ty else { return false };
            let Some(t) = p.types.get(r.id) else { return false };
            let Some(v) = t.variants.first() else { return false };
            let mut indices = BTreeSet::new();
            spread.as_ref().is_none_or(|base| base.ty == e.ty && check(base))
                && (spread.is_some() || fields.len() == v.fields.len())
                && fields.iter().all(|(id, value)| indices.insert(*id) && v.fields.get(*id).is_some_and(|(_,ty)| *ty == value.ty) && check(value))
        }
        HExprKind::Variant { tag, fields } => {
            let Ty::Sum(r) = &e.ty else { return false };
            let Some(t) = p.types.get(r.id).and_then(|t| t.variants.get(*tag)) else { return false };
            let mut indices = BTreeSet::new();
            fields.len() == t.fields.len() && fields.iter().all(|(id, value)| indices.insert(*id) && t.fields.get(*id).is_some_and(|(_,ty)| *ty == value.ty) && check(value))
        }
        HExprKind::Some(value) => matches!(&e.ty, Ty::Opt(t) if value.ty == **t && check(value)),
        HExprKind::None => matches!(e.ty, Ty::Opt(_)),
        HExprKind::Field(value, index) => {
            let field = match &value.ty {
                Ty::Tuple(ts) => ts.get(*index),
                Ty::Record(r) => p.types.get(r.id).and_then(|t| t.variants.first()).and_then(|v| v.fields.get(*index)).map(|(_,t)| t),
                _ => None,
            };
            field == Some(&e.ty) && check(value)
        }
        HExprKind::Index { arr, index, .. } => matches!(&arr.ty, Ty::Array(t) if **t == e.ty && index.ty == Ty::Int && check(arr) && check(index)),
        HExprKind::Key { map, key } => matches!(&map.ty, Ty::Map(k,v) if **v == e.ty && **k == key.ty && check(map) && check(key)),
        HExprKind::Builtin(Builtin::ArrCount, args) => matches!(args.as_slice(), [a] if e.ty == Ty::Int && matches!(a.ty, Ty::Array(_)) && check(a)),
        HExprKind::Builtin(Builtin::SumInt, args) => matches!(args.as_slice(), [a] if e.ty == Ty::Int && matches!(&a.ty, Ty::Array(t) if **t == Ty::Int) && check(a)),
        HExprKind::Builtin(Builtin::Map(MapOp::Count), args) => matches!(args.as_slice(), [a] if e.ty == Ty::Int && matches!(a.ty, Ty::Map(..)) && check(a)),
        HExprKind::Cmp(_, a, b) => e.ty == Ty::Bool && a.ty == b.ty
            && matches!(a.ty, Ty::Int | Ty::Bool) && check(a) && check(b),
        HExprKind::Not(a) => e.ty == Ty::Bool && a.ty == Ty::Bool && check(a),
        HExprKind::And(a, b) | HExprKind::Or(a, b) => e.ty == Ty::Bool
            && a.ty == Ty::Bool && b.ty == Ty::Bool && check(a) && check(b),
        HExprKind::Arith(Arith::IntAdd | Arith::IntSub | Arith::IntMul | Arith::IntDiv | Arith::IntMod, a, b) =>
            e.ty == Ty::Int && a.ty == Ty::Int && b.ty == Ty::Int && check(a) && check(b),
        _ => false,
    }
}

// Managed arrays/maps are indirections. Inline nominal/tuple/optional cycles
// cannot have a finite native layout, even if an untrusted HIR table says so.
fn finite_layout(p: &HProgram, ty: &Ty, stack: &mut BTreeSet<usize>, depth: usize) -> bool {
    if depth > 64 { return false; }
    match ty {
        Ty::Record(r) | Ty::Sum(r) => {
            if !stack.insert(r.id) { return false; }
            let result = p.types.get(r.id).is_some_and(|t| t.variants.iter()
                .all(|v| v.fields.iter().all(|(_, ty)| finite_layout(p, ty, stack, depth + 1))));
            stack.remove(&r.id); result
        }
        Ty::Opt(t) => finite_layout(p, t, stack, depth + 1),
        Ty::Tuple(ts) => ts.iter().all(|t| finite_layout(p, t, stack, depth + 1)),
        _ => true,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(crate) fn checked(source: &str) -> HProgram {
        let (ast, diagnostics) = fastc_syntax::parse(source);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        fastc_check::check(&ast, &fastc_syntax::SourceFile::new("values.fc", source.to_owned())).unwrap()
    }
    #[test]
    fn rejects_infinite_layout_and_deep_value_before_generic_walk() {
        let source = "type Boxed(text: str)\nfn timer_marker(_ms: int) {}\nfn work(input: Boxed) {\ntimer_marker(1)\nprint(input)\n}\nfn main() {}\n";
        let mut p = checked(source);
        let ty = p.fns[1].locals[0].ty.clone();
        let Ty::Record(r) = &ty else { panic!("record"); };
        p.types[r.id].variants[0].fields[0].1 = ty.clone();
        assert!(emit_timer_task_in_program(&p, 1, 0).is_none());
        let mut p = checked("fn timer_marker(_ms: int) {}\nfn main() {\nvalue = 1\ntimer_marker(1)\nprint(value)\n}\n");
        let mut value = HExpr { ty: Ty::Int, kind: HExprKind::Int(1) };
        for _ in 0..128 {
            value = HExpr { ty: Ty::Int, kind: HExprKind::Arith(Arith::IntAdd,
                Box::new(value), Box::new(HExpr { ty: Ty::Int, kind: HExprKind::Int(1) })) };
        }
        let HStmtKind::Let { value: original, .. } = &mut p.fns[p.main].body.stmts[0].kind else { panic!("binding"); };
        *original = value;
        assert!(emit_timer_task_in_program(&p, p.main, 0).is_none());
    }
    #[test]
    fn rejects_unproven_value_effects_and_wrong_nominal_metadata() {
        for body in ["mut xs = [1]\nxs.push(2)\ntimer_marker(1)\nprint(xs)",
            "value = unknown()\ntimer_marker(1)\nprint(value)",
            "if true { timer_marker(1) }"] {
            let p = checked(&format!("fn timer_marker(_ms: int) {{}}\nfn unknown() -> int = 1\nfn main() {{\n{body}\n}}\n"));
            assert!(emit_timer_task_in_program(&p, p.main, 0).is_none());
        }
        let mut p = checked("type Boxed(text: str)\nfn timer_marker(_ms: int) {}\nfn main() {\nx = Boxed(text: \"hi\")\ntimer_marker(1)\nprint(x)\n}\n");
        assert!(emit_timer_task_in_program(&p, p.main, 0).is_some());
        let Ty::Record(r) = &mut p.fns[p.main].locals[0].ty else { panic!("record"); };
        r.name = "wrong".into();
        assert!(emit_timer_task_in_program(&p, p.main, 0).is_none());
    }
}

