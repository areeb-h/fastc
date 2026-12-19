// Givens rotations over rows of a row-major Vec<f64>, four per pass, with
// the rows taken as disjoint slices (split_at_mut). rustc -O givens4.rs
fn sweep(z: &mut [f64], n: usize, t: usize) {
    let mut i = n - 2;
    while i >= 3 {
        let a = (i + t) as f64 * 0.001;
        let rot = |x: f64| { let c = 1.0 / (1.0 + x * x).sqrt(); (c, x * c) };
        let (c0, s0) = rot(a);
        let (c1, s1) = rot(a + 0.1);
        let (c2, s2) = rot(a + 0.2);
        let (c3, s3) = rot(a + 0.3);
        let block = &mut z[(i - 3) * n..(i + 2) * n];
        let (r4, rest) = block.split_at_mut(n);
        let (r3, rest) = rest.split_at_mut(n);
        let (r2, rest) = rest.split_at_mut(n);
        let (r1, r0) = rest.split_at_mut(n);
        for k in 0..n {
            let f0 = r0[k];
            let g0 = r1[k];
            r0[k] = s0 * g0 + c0 * f0;
            let f1 = c0 * g0 - s0 * f0;
            let g1 = r2[k];
            r1[k] = s1 * g1 + c1 * f1;
            let f2 = c1 * g1 - s1 * f1;
            let g2 = r3[k];
            r2[k] = s2 * g2 + c2 * f2;
            let f3 = c2 * g2 - s2 * f2;
            let g3 = r4[k];
            r3[k] = s3 * g3 + c3 * f3;
            r4[k] = c3 * g3 - s3 * f3;
        }
        i -= 4;
    }
}

fn main() {
    let n = 1024usize;
    let mut z = vec![0.0f64; n * n];
    for r in 0..n {
        z[r * n + r] = 1.0;
    }
    for t in 0..400 {
        sweep(&mut z, n, t);
    }
    let (mut trace, mut norm) = (0.0f64, 0.0f64);
    for r in 0..n {
        trace += z[r * n + r];
        for c in 0..n {
            norm += z[r * n + c] * z[r * n + c];
        }
    }
    println!("trace {:.6} norm {:.6}", trace, norm);
}
