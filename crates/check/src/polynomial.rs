//! Closed-form summaries of total virtual integer pipelines.
use crate::hir::*;
use crate::semantic::PipelineReduce;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Polynomial {
    pub coefficients: [u64; 3],
    pub max_count: i64,
}

fn normalize(e: &HExpr, param: LocalId, input: [i128; 3]) -> Option<[i128; 3]> {
    if e.ty != Ty::Int { return None; }
    match &e.kind {
        HExprKind::Int(v) => Some([i128::from(*v), 0, 0]),
        HExprKind::Local(id) if *id == param => Some(input),
        HExprKind::Arith(op, a, b) => {
            let a = normalize(a, param, input)?;
            let b = normalize(b, param, input)?;
            let mut out = [0i128; 3];
            match op {
                Arith::IntAdd | Arith::IntSub => {
                    for i in 0..3 {
                        out[i] = if *op == Arith::IntAdd { a[i].checked_add(b[i])? }
                            else { a[i].checked_sub(b[i])? };
                    }
                }
                Arith::IntMul => {
                    for (i, x) in a.iter().enumerate() {
                        for (j, y) in b.iter().enumerate() {
                            if *x == 0 || *y == 0 { continue; }
                            let slot = out.get_mut(i+j)?;
                            *slot = slot.checked_add(x.checked_mul(*y)?)?;
                        }
                    }
                }
                _ => return None,
            }
            Some(out)
        }
        _ => None,
    }
}

fn sum(c: [u64; 3], seed: i64, n: i64) -> Option<i64> {
    if n <= 0 { return Some(seed); }
    let n = n as u128;
    let mut result = u128::try_from(seed).ok()?;
    result = result.checked_add(u128::from(c[0]).checked_mul(n)?)?;
    if c[1] != 0 {
        let linear = n.checked_mul(n-1)? / 2;
        result = result.checked_add(u128::from(c[1]).checked_mul(linear)?)?;
    }
    if c[2] != 0 {
        let square = n.checked_mul(n-1)?.checked_mul(2*n-1)? / 6;
        result = result.checked_add(u128::from(c[2]).checked_mul(square)?)?;
    }
    i64::try_from(result).ok()
}

pub fn summarize(element: &HExpr, index: LocalId, pipeline: &PipelineReduce<'_>, seed: i64, max: i64) -> Option<Polynomial> {
    if seed < 0 { return None; }
    let mut c = normalize(element, index, [0, 1, 0])?;
    for stage in &pipeline.stages {
        if stage.op != Each::Map { return None; }
        c = normalize(&stage.lambda.body, stage.lambda.params[0], c)?;
    }
    let coefficients = [u64::try_from(c[0]).ok()?, u64::try_from(c[1]).ok()?, u64::try_from(c[2]).ok()?];
    if coefficients.iter().any(|&v| v > i64::MAX as u64) { return None; }
    let mut lo = 0;
    let mut hi = max;
    while lo < hi {
        let mid = lo + (hi-lo)/2 + 1;
        if sum(coefficients, seed, mid).is_some() { lo = mid; }
        else { hi = mid-1; }
    }
    (lo > 0).then_some(Polynomial { coefficients, max_count: lo })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_forms_match_ordered_reference() {
        for a in 0..5u64 {
            for b in 0..5u64 {
                for c in 0..5u64 {
                    for n in 0..100i64 {
                        let expected = 7 + (0..n).map(|i| a as i64 + b as i64*i + c as i64*i*i).sum::<i64>();
                        assert_eq!(sum([a,b,c], 7, n), Some(expected));
                    }
                }
            }
        }
        assert_eq!(sum([1,0,0], 0, i64::MAX), Some(i64::MAX));
        assert_eq!(sum([0,1,0], 0, 4294967296), Some(9223372034707292160));
        assert!(sum([0,1,0], 0, 4294967297).is_none());
        assert!(sum([0,0,1], 0, i64::MAX).is_none());
    }
}
