// Symmetric eigensolver, tql2-style (ADR 0118): Householder
// tridiagonalization (tred2) of a dense n x n matrix stored row-major in a
// flat Vec<f64>, then QL with implicit shifts (tqli), accumulating every
// rotation into the eigenvector matrix z. Checks ||Av - lambda v|| and
// orthonormality on a sample of eigenvectors. rustc -O tql2.rs
fn pythag(a: f64, b: f64) -> f64 {
    let aa = a.abs();
    let ab = b.abs();
    if aa > ab {
        let r = ab / aa;
        aa * (1.0 + r * r).sqrt()
    } else if ab == 0.0 {
        0.0
    } else {
        let r = aa / ab;
        ab * (1.0 + r * r).sqrt()
    }
}

fn tred2(a: &mut [f64], n: usize, d: &mut [f64], e: &mut [f64]) {
    let mut i = n - 1;
    while i > 0 {
        let l = i - 1;
        let mut h = 0.0;
        if l > 0 {
            let mut scale = 0.0;
            for k in 0..i {
                scale += a[i * n + k].abs();
            }
            if scale == 0.0 {
                e[i] = a[i * n + l];
            } else {
                for k in 0..i {
                    a[i * n + k] /= scale;
                    h += a[i * n + k] * a[i * n + k];
                }
                let f = a[i * n + l];
                let g = if f >= 0.0 { -h.sqrt() } else { h.sqrt() };
                e[i] = scale * g;
                h -= f * g;
                a[i * n + l] = f - g;
                let mut f = 0.0;
                for j in 0..i {
                    a[j * n + i] = a[i * n + j] / h;
                    let mut g = 0.0;
                    for k in 0..j + 1 {
                        g += a[j * n + k] * a[i * n + k];
                    }
                    for k in j + 1..i {
                        g += a[k * n + j] * a[i * n + k];
                    }
                    e[j] = g / h;
                    f += e[j] * a[i * n + j];
                }
                let hh = f / (h + h);
                for j in 0..i {
                    let f = a[i * n + j];
                    let g = e[j] - hh * f;
                    e[j] = g;
                    for k in 0..j + 1 {
                        a[j * n + k] -= f * e[k] + g * a[i * n + k];
                    }
                }
            }
        } else {
            e[i] = a[i * n + l];
        }
        d[i] = h;
        i -= 1;
    }
    d[0] = 0.0;
    e[0] = 0.0;
    for i in 0..n {
        if d[i] != 0.0 {
            for j in 0..i {
                let mut g = 0.0;
                for k in 0..i {
                    g += a[i * n + k] * a[k * n + j];
                }
                for k in 0..i {
                    a[k * n + j] -= g * a[k * n + i];
                }
            }
        }
        d[i] = a[i * n + i];
        a[i * n + i] = 1.0;
        for j in 0..i {
            a[j * n + i] = 0.0;
            a[i * n + j] = 0.0;
        }
    }
}

fn tqli(d: &mut [f64], e: &mut [f64], n: usize, z: &mut [f64]) {
    for i in 1..n {
        e[i - 1] = e[i];
    }
    e[n - 1] = 0.0;
    for l in 0..n {
        let mut iter = 0;
        loop {
            let mut m = l;
            while m < n - 1 {
                let dd = d[m].abs() + d[m + 1].abs();
                if e[m].abs() <= 2.220446049250313e-16 * dd {
                    break;
                }
                m += 1;
            }
            if m == l {
                break;
            }
            iter += 1;
            if iter > 60 {
                panic!("too many iterations");
            }
            let mut g = (d[l + 1] - d[l]) / (2.0 * e[l]);
            let mut r = pythag(g, 1.0);
            let sign = if g >= 0.0 { r.abs() } else { -r.abs() };
            g = d[m] - d[l] + e[l] / (g + sign);
            let mut s = 1.0;
            let mut c = 1.0;
            let mut p = 0.0;
            let mut i = m;
            let mut early = false;
            while i > l {
                i -= 1;
                let f = s * e[i];
                let b = c * e[i];
                r = pythag(f, g);
                e[i + 1] = r;
                if r == 0.0 {
                    d[i + 1] -= p;
                    e[m] = 0.0;
                    early = true;
                    break;
                }
                s = f / r;
                c = g / r;
                g = d[i + 1] - p;
                r = (d[i] - g) * s + 2.0 * c * b;
                p = s * r;
                d[i + 1] = g + p;
                g = c * r - b;
                for k in 0..n {
                    let f = z[k * n + i + 1];
                    z[k * n + i + 1] = s * z[k * n + i] + c * f;
                    z[k * n + i] = c * z[k * n + i] - s * f;
                }
            }
            if early {
                continue;
            }
            d[l] -= p;
            e[l] = g;
            e[m] = 0.0;
        }
    }
}

fn main() {
    let n: usize = 512;
    let mut a: Vec<f64> = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            let v = ((i + 1) * (j + 1) % 97) as f64 / 97.0;
            a[i * n + j] = if i == j { v + (i % 13) as f64 } else { v };
        }
    }
    let orig = a.clone();
    let mut d = vec![0.0; n];
    let mut e = vec![0.0; n];
    tred2(&mut a, n, &mut d, &mut e);
    tqli(&mut d, &mut e, n, &mut a);
    let mut trace = 0.0;
    let mut sum = 0.0;
    let mut lo = d[0];
    let mut hi = d[0];
    for i in 0..n {
        trace += orig[i * n + i];
        sum += d[i];
        if d[i] < lo {
            lo = d[i];
        }
        if d[i] > hi {
            hi = d[i];
        }
    }
    let mut residual = 0.0f64;
    let mut ortho = 0.0f64;
    let picks = 8;
    for p in 0..picks {
        let j = p * (n / picks);
        for i in 0..n {
            let mut av = 0.0;
            for k in 0..n {
                av += orig[i * n + k] * a[k * n + j];
            }
            let diff = (av - d[j] * a[i * n + j]).abs();
            if diff > residual {
                residual = diff;
            }
        }
        for q in 0..picks {
            let jj = q * (n / picks);
            let mut dot = 0.0;
            for k in 0..n {
                dot += a[k * n + j] * a[k * n + jj];
            }
            let want = if jj == j { 1.0 } else { 0.0 };
            let err = (dot - want).abs();
            if err > ortho {
                ortho = err;
            }
        }
    }
    println!("trace {:.6} sum {:.6}", trace, sum);
    println!("lowest {:.6} highest {:.6}", lo, hi);
    println!("residual ok {}", residual < 1e-9);
    println!("orthonormal ok {}", ortho < 1e-9);
}
