// One write and four reads in one loop over five Vec<f64>. rustc -O mix4.rs
fn mix(out: &mut [f64], a: &[f64], b: &[f64], c: &[f64], d: &[f64]) {
    for i in 0..out.len() {
        out[i] = a[i] * 1.5 + b[i] * 0.5 - c[i] * 0.25 + d[i] * 0.125;
    }
}

fn main() {
    let n: usize = 4096;
    let reps: usize = 40000;
    let mut out = vec![0.0f64; n];
    let mut a: Vec<f64> = (0..n).map(|j| (j % 7) as f64).collect();
    let b: Vec<f64> = (0..n).map(|j| (j % 11) as f64).collect();
    let c: Vec<f64> = (0..n).map(|j| (j % 13) as f64).collect();
    let d: Vec<f64> = (0..n).map(|j| (j % 17) as f64).collect();
    let mut total = 0.0f64;
    for r in 0..reps {
        a[r % n] += 1.0;
        mix(&mut out, &a, &b, &c, &d);
        total += out[r % n];
    }
    println!("{:.6}", total);
}
