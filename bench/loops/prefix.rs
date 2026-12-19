// Prefix sum into a second Vec<i64>, repeated. rustc -O prefix.rs
fn main() {
    let n: usize = 100000;
    let reps: usize = 4000;
    let mut xs: Vec<i64> = (0..n as i64).map(|j| j % 7 - 3).collect();
    let mut ps: Vec<i64> = vec![0; n];
    let mut total: i64 = 0;
    for r in 0..reps {
        xs[r % n] += 1;
        let mut run: i64 = 0;
        for i in 0..xs.len() {
            run += xs[i];
            ps[i] = run;
        }
        total += ps[n - 1];
    }
    println!("{}", total);
}
