//! Compile-time periodic producer/consumer summaries. Unknown means fallback.
use crate::hir::*;
use crate::semantic::{pipeline_reduce, PipelineReduce};

fn integer(e: &HExpr, param: LocalId, x: i64) -> Option<i64> {
    if e.ty != Ty::Int { return None; }
    match &e.kind {
        HExprKind::Int(k) => Some(*k),
        HExprKind::Local(id) if *id == param => Some(x),
        HExprKind::BitNot(a) => Some(!integer(a, param, x)?),
        HExprKind::Arith(op, a, b) => {
            let (a, b) = (integer(a, param, x)?, integer(b, param, x)?);
            match op {
                Arith::IntAdd => a.checked_add(b),
                Arith::IntSub => a.checked_sub(b),
                Arith::IntMul => a.checked_mul(b),
                Arith::IntMod if b > 0 => a.checked_rem_euclid(b),
                Arith::BitAnd => Some(a & b),
                Arith::BitOr => Some(a | b),
                Arith::BitXor => Some(a ^ b),
                _ => None,
            }
        }
        _ => None,
    }
}

fn predicate(e: &HExpr, param: LocalId, x: i64) -> Option<bool> {
    if e.ty != Ty::Bool { return None; }
    match &e.kind {
        HExprKind::Bool(b) => Some(*b),
        HExprKind::Not(a) => Some(!predicate(a, param, x)?),
        HExprKind::And(a, b) => Some(predicate(a, param, x)? && predicate(b, param, x)?),
        HExprKind::Or(a, b) => Some(predicate(a, param, x)? || predicate(b, param, x)?),
        HExprKind::Cmp(op, a, b) => {
            let (a, b) = (integer(a, param, x)?, integer(b, param, x)?);
            Some(match op {
                Cmp::Eq => a == b, Cmp::Ne => a != b,
                Cmp::Lt => a < b, Cmp::Le => a <= b,
                Cmp::Gt => a > b, Cmp::Ge => a >= b,
            })
        }
        _ => None,
    }
}

fn term(plan: &PipelineReduce<'_>, mut x: i64) -> Option<i64> {
    for stage in &plan.stages {
        let p = stage.lambda.params[0];
        match stage.op {
            Each::Filter => if !predicate(&stage.lambda.body, p, x)? { return Some(0); },
            Each::Map => x = integer(&stage.lambda.body, p, x)?,
            _ => return None,
        }
    }
    Some(x)
}

/// All prefixes including the empty prefix, in widened arithmetic.
#[derive(Default)]
struct Prefix { sum: i128, lo: i128, hi: i128 }

impl Prefix {
    fn push(&mut self, x: i64) {
        self.sum += i128::from(x);
        self.lo = self.lo.min(self.sum);
        self.hi = self.hi.max(self.sum);
    }
}

fn repeat(seed: i64, full: i64, period: &Prefix, tail: &Prefix) -> Option<i64> {
    let seed = i128::from(seed);
    let full = i128::from(full);
    if full > 0 {
        let last = (full - 1) * period.sum;
        i64::try_from(seed + last.min(0) + period.lo).ok()?;
        i64::try_from(seed + last.max(0) + period.hi).ok()?;
    }
    let base = seed + full * period.sum;
    i64::try_from(base + tail.lo).ok()?;
    i64::try_from(base + tail.hi).ok()?;
    i64::try_from(base + tail.sum).ok()
}

fn literal_end(f: &HFn, at: usize, end: &HExpr) -> Option<i64> {
    if end.ty != Ty::Int { return None; }
    match end.kind {
        HExprKind::Int(n) => Some(n),
        HExprKind::Local(id) if !f.locals.get(id)?.mutable => {
            f.body.stmts[..at].iter().find_map(|s| {
                match &s.kind {
                    HStmtKind::Let { local, value } if *local == id => match value.kind {
                        HExprKind::Int(n) => Some(n),
                        _ => None,
                    },
                    _ => None,
                }
            })
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimePeriod {
    pub end: LocalId,
    pub seed: i64,
    /// Cumulative nonnegative sums, including the empty prefix.
    pub prefix: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicPipeline {
    Constant(i64),
    Runtime(RuntimePeriod),
    Signed(SignedPeriod),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedPeriod {
    pub end: LocalId,
    pub seed: i64,
    pub sum: i64,
    pub tails: Vec<i64>,
    pub max_counts: Vec<i64>,
    pub zero_safe: Vec<bool>,
}

fn signed_summary(end: LocalId, seed: i64, terms: &[i64]) -> Option<SignedPeriod> {
    let mut period = Prefix::default();
    for &v in terms {
        period.push(v);
        i64::try_from(period.sum).ok()?;
    }
    let mut plan = SignedPeriod {
        end, seed, sum: i64::try_from(period.sum).ok()?,
        tails: Vec::new(), max_counts: Vec::new(), zero_safe: Vec::new(),
    };
    let mut tail = Prefix::default();
    for (r, &v) in terms.iter().enumerate() {
        // For fixed remainder, safe positive counts form an initial
        // interval: tail extrema shift monotonically with period drift,
        // and every complete period includes all earlier prefixes.
        let mut lo = 0;
        let mut hi = (i64::MAX - r as i64) / terms.len() as i64;
        while lo < hi {
            let mid = lo + (hi - lo) / 2 + 1;
            if repeat(seed, mid, &period, &tail).is_some() { lo = mid; }
            else { hi = mid - 1; }
        }
        plan.tails.push(i64::try_from(tail.sum).ok()?);
        plan.max_counts.push(lo);
        plan.zero_safe.push(repeat(seed, 0, &period, &tail).is_some());
        tail.push(v);
    }
    Some(plan)
}

pub fn fold(f: &HFn, at: usize) -> Option<PeriodicPipeline> {
    let [decl, producer, consumer] = f.body.stmts.get(at..at.checked_add(3)?)? else { return None };
    let HStmtKind::Let { local, value } = &decl.kind else { return None };
    if !matches!(&value.ty, Ty::Array(t) if **t == Ty::Int)
        || !matches!(&value.kind, HExprKind::Array(xs) if xs.is_empty())
        || !f.locals.get(*local)?.mutable { return None; }
    let HStmtKind::ForRange { var: Some(i), start, end, inclusive: false, body } = &producer.kind else { return None };
    if !matches!(start.kind, HExprKind::Int(0)) || f.locals.get(*i)?.mutable { return None; }
    let n = literal_end(f, at, end);
    let runtime_end = match end.kind {
        HExprKind::Local(id) if end.ty == Ty::Int && !f.locals.get(id)?.mutable => Some(id),
        _ => None,
    };
    if n.is_none() && runtime_end.is_none() { return None; }
    let [push] = body.stmts.as_slice() else { return None };
    let HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) = &push.kind else { return None };
    if p.local != *local || !p.path.is_empty() { return None; }
    let HExprKind::Arith(Arith::IntMod, a, b) = &x.kind else { return None };
    if !matches!(a.kind, HExprKind::Local(id) if id == *i) { return None; }
    let HExprKind::Int(k) = b.kind else { return None };
    if !(1..=65536).contains(&k) { return None; }
    let arg = match &consumer.kind {
        HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(_), args), .. }) => {
            let [arg] = args.as_slice() else { return None; };
            arg
        }
        HStmtKind::Return(Some(arg)) if f.ret == Ty::Int => arg,
        _ => return None,
    };
    let HExprKind::Each { op: Each::Reduce, arr, init: Some(init), lambda } = &arg.kind else { return None };
    let plan = pipeline_reduce(arr, init, lambda)?;
    if !matches!(plan.source.kind, HExprKind::Local(id) if id == *local)
        || plan.stages.len() > 16 { return None; }
    let HExprKind::Int(seed) = init.kind else { return None };
    for (pos, stmt) in f.body.stmts.iter().enumerate() {
        if !(at..at+3).contains(&pos) && crate::effects::summarize(stmt).references(*local) {
            return None;
        }
    }
    let Some(n) = n else {
        let end = runtime_end?;
        if seed < 0 || k > 4096 { return None; }
        let terms = (0..k).map(|x| term(&plan, x)).collect::<Option<Vec<_>>>()?;
        if terms.iter().all(|v| *v >= 0) {
            let mut prefix = vec![0i64];
            for v in terms {
                prefix.push(prefix.last()?.checked_add(v)?);
            }
            return Some(PeriodicPipeline::Runtime(RuntimePeriod { end, seed, prefix }));
        }
        if k > 256 { return None; }
        return signed_summary(end, seed, &terms).map(PeriodicPipeline::Signed);
    };
    let n = n.max(0);
    let full = n / k;
    let remainder = n % k;
    let mut period = Prefix::default();
    let mut tail = Prefix::default();
    for x in 0..if full > 0 { k } else { remainder } {
        let v = term(&plan, x)?;
        period.push(v);
        if x < remainder { tail.push(v); }
    }
    let result = repeat(seed, full, &period, &tail)?;
    // Existing C literal spelling for the signed minimum needs a separate audit.
    (result != i64::MIN).then_some(PeriodicPipeline::Constant(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_count_tables_match_ordered_execution() {
        let periods = [
            vec![3, -2, 1], vec![-3, 2, -1], vec![2, -2, 0],
            vec![i64::MAX, -i64::MAX], vec![i64::MIN, i64::MAX],
            vec![-2, 3], vec![1, -2],
        ];
        for terms in periods {
            for seed in [0, 1, -1, i64::MIN, i64::MAX, i64::MAX - 1] {
                let plan = signed_summary(0, seed, &terms).unwrap();
                for n in 0..100 {
                    let q = n / terms.len();
                    let r = n % terms.len();
                    let safe = if q == 0 { plan.zero_safe[r] } else { q as i64 <= plan.max_counts[r] };
                    let expected = (0..n).try_fold(seed, |acc, i| acc.checked_add(terms[i % terms.len()]));
                    let bits = (seed as u64).wrapping_add((q as u64).wrapping_mul(plan.sum as u64))
                        .wrapping_add(plan.tails[r] as u64);
                    assert_eq!(safe.then_some(bits as i64), expected, "terms={terms:?}, seed={seed}, n={n}");
                }
            }
        }
        assert!(signed_summary(0, 0, &[i64::MAX, 1]).is_none());
    }

    #[test]
    fn periodic_prefix_extrema() {
        for terms in [[3, -2, 1], [-3, 2, -1], [2, -2, 0], [i64::MAX, 1, -1]] {
            for seed in [0, -1, i64::MIN, i64::MAX] {
                for n in 0..20 {
                    let mut period = Prefix::default();
                    let mut tail = Prefix::default();
                    for (i, x) in terms.iter().copied().enumerate() {
                        period.push(x);
                        if i < n % terms.len() { tail.push(x); }
                    }
                    let expected = (0..n).try_fold(seed, |acc, i| acc.checked_add(terms[i % terms.len()]));
                    assert_eq!(repeat(seed, (n / terms.len()) as i64, &period, &tail), expected);
                }
            }
        }
    }
}
