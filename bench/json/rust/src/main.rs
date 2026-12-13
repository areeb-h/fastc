//! The std.json benchmark in Rust with serde_json: same data, same output.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Item {
    sku: String,
    qty: i64,
    price_cents: i64,
}

#[derive(Serialize, Deserialize)]
struct Order {
    id: i64,
    customer: String,
    email: String,
    paid: bool,
    note: Option<String>,
    tags: Vec<String>,
    items: Vec<Item>,
    total: f64,
}

fn orders(n: i64) -> Vec<Order> {
    let mut s: u64 = 88172645463325252;
    let mut out = Vec::new();
    for i in 0..n {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let r = (s >> 11) as i64;
        let tags = (0..i % 3).map(|k| format!("t{}", (r >> (8 * k)) % 5)).collect();
        let items = (0..1 + i % 4)
            .map(|k| {
                let x = r >> (5 * k);
                Item { sku: format!("SKU-{}", x % 100000), qty: 1 + x % 9, price_cents: x % 100000 }
            })
            .collect();
        let customer = if i % 7 == 0 { format!("José \"VIP\" {i}") } else { format!("Customer {i}") };
        let note = if i % 3 == 0 { Some("leave at door\nring twice".to_string()) } else { None };
        out.push(Order { id: i, customer, email: format!("user{i}@example.com"), paid: r % 2 == 0, note, tags, items, total: (i % 1000) as f64 + 0.25 });
    }
    out
}

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn main() {
    let n: i64 = env("BENCH_N", "20000").parse().unwrap_or(20000);
    let repeat: usize = env("BENCH_REPEAT", "10").parse().unwrap_or(10);
    let mode = env("BENCH_MODE", "encode");
    let all = orders(n);
    match mode.as_str() {
        "gen" => println!("{}", all.len()),
        "dump" => println!("{}", serde_json::to_string(&all).unwrap()),
        "encode" => {
            let mut bytes = 0;
            for _ in 0..repeat {
                bytes += serde_json::to_string(&all).unwrap().len();
            }
            println!("{bytes}");
        }
        _ => {
            let text = serde_json::to_string(&all).unwrap();
            let mut qty = 0;
            for _ in 0..repeat {
                let back: Vec<Order> = serde_json::from_str(&text).unwrap();
                qty += back.iter().flat_map(|o| o.items.iter()).map(|it| it.qty).sum::<i64>();
            }
            println!("{qty}");
        }
    }
}
