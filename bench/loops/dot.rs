// Dot product of two Vec<f64> by index, repeated. rustc -O dot.rs
fn main() {
    let n: usize = 100000;
    let reps: usize = 4000;
    let mut a: Vec<f64> = (0..n).map(|j| (j % 97) as f64 * 0.01).collect();
    let b: Vec<f64> = (0..n).map(|j| (j % 89) as f64 * 0.02).collect();
    let mut total = 0.0f64;
    for r in 0..reps {
        a[r % n] += 0.5;
        let mut s = 0.0f64;
        for i in 0..a.len() {
            s += a[i] * b[i];
        }
        total += s;
    }
    println!("{:.6}", total);
}
