// Sum of a Vec<f64> by index, repeated. rustc -O sum_float.rs
fn main() {
    let n: usize = 100000;
    let reps: usize = 4000;
    let mut xs: Vec<f64> = (0..n).map(|j| (j % 1000) as f64 * 0.001).collect();
    let mut total = 0.0f64;
    for r in 0..reps {
        xs[r % n] += 1.0;
        let mut s = 0.0f64;
        for i in 0..xs.len() {
            s += xs[i];
        }
        total += s;
    }
    println!("{:.6}", total);
}
