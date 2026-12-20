// Sum of a Vec<i64> by index, repeated. rustc -O sum_int.rs
fn main() {
    let n: usize = 100000;
    let reps: usize = 4000;
    let mut xs: Vec<i64> = (0..n as i64).map(|j| j % 1000 - 500).collect();
    let mut total: i64 = 0;
    for r in 0..reps {
        xs[r % n] += 1;
        let mut s: i64 = 0;
        for i in 0..xs.len() {
            s += xs[i];
        }
        total += s;
    }
    println!("{}", total);
}
