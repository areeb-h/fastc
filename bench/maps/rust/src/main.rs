//! The Rust side of bench/maps (README.md): the same work as maps.fc with
//! std's HashMap, which also hashes with SipHash-1-3. Shared keys are
//! `Rc<str>`, reference-counted as fastc's strings are.
use std::collections::HashMap;
use std::rc::Rc;

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn small(n: i64, k: usize, keys: &[Rc<str>]) -> i64 {
    let mut maps: Vec<HashMap<Rc<str>, i64>> = Vec::new();
    for i in 0..n {
        let mut m = HashMap::new();
        for (j, key) in keys.iter().enumerate().take(k) {
            m.insert(key.clone(), i + j as i64);
        }
        maps.push(m);
    }
    let mut sum = 0;
    for m in &maps {
        for key in keys.iter().take(k) {
            sum += m[key];
        }
        sum += m.len() as i64;
    }
    sum
}

fn ints(n: i64) -> i64 {
    let mut m = HashMap::new();
    for i in 0..n {
        m.insert(i * 7 + 1, i);
    }
    let mut sum = 0;
    for i in 0..n {
        sum += m[&(i * 7 + 1)];
    }
    sum + m.len() as i64
}

fn strs(n: i64) -> i64 {
    let mut m = HashMap::new();
    for i in 0..n {
        m.insert(format!("s{i}"), i);
    }
    let mut sum = 0;
    for i in 0..n {
        sum += m[&format!("s{i}")];
    }
    sum + m.len() as i64
}

fn main() {
    let mode = env("BENCH_MODE", "small");
    let n: i64 = env("BENCH_N", "100000").parse().unwrap_or(100000);
    let k: usize = env("BENCH_K", "4").parse().unwrap_or(4);
    let keys: Vec<Rc<str>> = (0..32).map(|i| Rc::from(format!("key{i}"))).collect();
    let result = match mode.as_str() {
        "keys" => keys.len() as i64,
        "small" => small(n, k, &keys),
        "ints" => ints(n),
        "strs" => strs(n),
        _ => -1,
    };
    println!("{result}");
}
