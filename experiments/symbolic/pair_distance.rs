//! Independent symbolic reduction model. None means retain checked loop.
fn histogram(values: &[i64], lo: i64, hi: i64, initial: i64) -> Option<i64> {
    let span = i128::from(hi) - i128::from(lo);
    if !(0..4096).contains(&span) { return None; }
    let n = values.len() as u128;
    if n < 2 { return Some(initial); }
    let pairs = n.checked_mul(n-1)? / 2;
    let room = (i128::from(i64::MAX) - i128::from(initial)) as u128;
    if pairs.checked_mul(span as u128)? > room { return None; }
    let k = span as usize + 1;
    let mut counts = [0u64; 4096];
    for &x in values {
        let offset = i128::from(x) - i128::from(lo);
        if !(0..=span).contains(&offset) { return None; }
        counts[offset as usize] += 1;
    }
    let (mut prefix, mut total) = (0u128, 0u128);
    for &count in &counts[..k-1] {
        prefix += u128::from(count);
        total += prefix * (n-prefix);
    }
    i64::try_from(i128::from(initial) + total as i128).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reference(xs: &[i64], initial: i64) -> Option<i64> {
        let mut s = initial;
        for (i, &x) in xs.iter().enumerate() {
            for &y in &xs[i+1..] {
                s = s.checked_add(x.checked_sub(y)?.checked_abs()?)?;
            }
        }
        Some(s)
    }

    #[test]
    fn exhaustive() {
        for n in 0..=7 {
            for mut code in 0..5usize.pow(n) {
                let mut xs = Vec::new();
                for _ in 0..n {
                    xs.push((code % 5) as i64 - 2);
                    code /= 5;
                }
                for initial in [-100, 0, 100] {
                    assert_eq!(histogram(&xs, -2, 2, initial), reference(&xs, initial));
                }
            }
        }
    }

    #[test]
    fn boundaries() {
        for lo in [i64::MIN, -10, 0, i64::MAX-4095] {
            let xs = [lo, lo+4095, lo+1, lo];
            assert_eq!(histogram(&xs, lo, lo+4095, -5), reference(&xs, -5));
        }
        assert_eq!(histogram(&[0, 1], 0, 1, i64::MAX), None);
        assert_eq!(histogram(&[0, 2], 0, 1, 0), None);
        assert_eq!(histogram(&[0, 1], i64::MIN, i64::MAX, 0), None);
        assert_eq!(histogram(&[4, 4], 4, 4, i64::MAX), Some(i64::MAX));
        assert_eq!(histogram(&[], 0, 1, i64::MAX), Some(i64::MAX));
    }

    #[test]
    fn randomized() {
        let mut seed = 0x123456789abcdef0u64;
        for n in 2..128 {
            let xs: Vec<_> = (0..n).map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed % 1000) as i64 - 500
            }).collect();
            assert_eq!(histogram(&xs, -500, 499, -123), reference(&xs, -123));
        }
    }
}
