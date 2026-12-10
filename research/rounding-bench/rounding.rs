fn main() {
    let mut total = 0.0_f64;
    for i in 0..10_000_000 {
        let x = (i % 1024) as f64 / 8.0 - 64.0;
        total = total + x.floor() + x.ceil() + x.trunc();
    }
    println!("{}", total as i64);
}
