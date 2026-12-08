//! Range facts that drop checks which can't fail: immutable int locals
//! known to be >= 0, so `x - c` needs no overflow check, and bounds on
//! float values, so comparing them needs no NaN check (ADR 0012).

use super::*;

impl Gen<'_> {
    pub(crate) fn is_nonneg(&self, e: &HExpr) -> bool {
        match e.kind {
            HExprKind::Int(v) => v >= 0,
            HExprKind::Local(id) => self.nonneg.contains(&id),
            _ => false,
        }
    }

    pub(crate) fn assume(&mut self, facts: Vec<LocalId>) -> usize {
        let mark = self.nonneg.len();
        self.nonneg.extend(facts);
        mark
    }

    /// Locals known non-negative when `cond` is true, and when it's false.
    /// Only immutable int locals compared with a literal qualify.
    pub(crate) fn facts(&self, cond: &HExpr) -> (Vec<LocalId>, Vec<LocalId>) {
        let HExprKind::Cmp(op, l, r) = &cond.kind else { return (vec![], vec![]) };
        let (HExprKind::Local(x), HExprKind::Int(k)) = (&l.kind, &r.kind) else { return (vec![], vec![]) };
        if l.ty != Ty::Int || self.local_mut[*x] {
            return (vec![], vec![]);
        }
        let (k, x) = (*k, *x);
        match op {
            Cmp::Lt if k >= 0 => (vec![], vec![x]),  // else: x >= k >= 0
            Cmp::Le if k >= -1 => (vec![], vec![x]), // else: x > k >= -1
            Cmp::Ge if k >= 0 => (vec![x], vec![]),
            Cmp::Gt if k >= -1 => (vec![x], vec![]),
            _ => (vec![], vec![]),
        }
    }

    /// An upper bound on `|e|` that holds whenever `e` is evaluated, or
    /// none. Rounding is monotonic, so the value never exceeds the bound
    /// computed in floats; a finite bound means only finite arithmetic
    /// ran, so `e` isn't NaN.
    pub(crate) fn float_bound(&self, e: &HExpr) -> Option<f64> {
        let b = match &e.kind {
            HExprKind::Float(v) => v.abs(),
            HExprKind::Builtin(Builtin::IntToFloat, _) => 18446744073709551616.0,
            HExprKind::FloatNeg(x) => self.float_bound(x)?,
            HExprKind::Local(id) => *self.float_bounds.get(id)?,
            HExprKind::Arith(op, a, b) => match op {
                Arith::FloatAdd | Arith::FloatSub => self.float_bound(a)? + self.float_bound(b)?,
                Arith::FloatMul => self.float_bound(a)? * self.float_bound(b)?,
                Arith::FloatDiv => match b.kind {
                    HExprKind::Float(c) if c != 0.0 => self.float_bound(a)? / c.abs(),
                    _ => return None,
                },
                _ => return None,
            },
            _ => return None,
        };
        b.is_finite().then_some(b)
    }

    /// Prove a bounded additive recurrence by induction, then emit a
    /// private unchecked worker. The original function remains the fallback.
    pub(crate) fn recurrence_worker(&mut self, f: &HFn) -> Option<(String, i64)> {
        let [p] = f.params.as_slice() else { return None };
        if f.ret != Ty::Int || f.errs.is_some() || f.locals[*p].ty != Ty::Int || f.locals[*p].mutable {
            return None;
        }
        let [stmt] = f.body.stmts.as_slice() else { return None };
        let HStmtKind::Return(Some(e)) = &stmt.kind else { return None };
        let HExprKind::IfElse(cond, base, recur) = &e.kind else { return None };
        let HExprKind::Cmp(Cmp::Lt, n, limit) = &cond.kind else { return None };
        let HExprKind::Int(k) = limit.kind else { return None };
        if !matches!(n.kind, HExprKind::Local(id) if id == *p)
            || !matches!(base.kind, HExprKind::Local(id) if id == *p)
            || !(1..=64).contains(&k)
        {
            return None;
        }
        let HExprKind::Arith(Arith::IntAdd, a, b) = &recur.kind else { return None };
        let offset = |e: &HExpr| -> Option<i64> {
            let HExprKind::Call(id, args) = &e.kind else { return None };
            if !std::ptr::eq(self.prog.fns.get(*id)?, f) {
                return None;
            }
            let [arg] = args.as_slice() else { return None };
            let HExprKind::Arith(Arith::IntSub, x, d) = &arg.kind else { return None };
            let HExprKind::Int(d) = d.kind else { return None };
            (matches!(x.kind, HExprKind::Local(id) if id == *p) && (1..=k).contains(&d)).then_some(d)
        };
        let (a, b) = (offset(a)?, offset(b)?);
        // Exact finite induction: all recursive arguments decrease and
        // stay nonnegative. Every intermediate sum must fit in int.
        let mut values = Vec::<i64>::new();
        for i in 0..=256i64 {
            let v = if i < k {
                i
            } else {
                let Some(v) = values[(i - a) as usize].checked_add(values[(i - b) as usize]) else { break };
                v
            };
            values.push(v);
        }
        let bound = values.len() as i64 - 1;
        if bound < k {
            return None;
        }
        let worker = format!("{}_rec_proven", fn_name(f));
        self.line(format!("static int64_t {worker}(int64_t n) {{"));
        self.line(format!("    return n < {k} ? n : {worker}(n - {a}) + {worker}(n - {b});"));
        self.line("}");
        Some((worker, bound))
    }
}
