// K7 — word frequency, Rust: `HashMap<String, i64>` and the `entry` API
// (SipHash-1-3). Same corpus and anchor as k7_wordcount.c.
use std::collections::HashMap;

const DEFAULT_N: i64 = 5_000_000;
const MODULUS: i64 = 10_000;

fn main() {
    let n: i64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_N);

    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut s: u64 = 88172645463325252;
    for _ in 0..n {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let id = ((s >> 11) & 9007199254740991) as i64 % MODULUS;
        let w = format!("w{}", id);
        *counts.entry(w).or_insert(0) += 1;
    }

    // `unwrap_or(0)` is the N=0 case: an empty corpus prints 0.
    let max = counts.values().copied().max().unwrap_or(0);
    println!("{}", max);
}
