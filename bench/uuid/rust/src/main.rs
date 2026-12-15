//! UUID benchmark (bench/uuid/README.md): the same work as uuid.fc with
//! Rust's `uuid` crate. `uuid-bench MODE N` prints a checksum.
use uuid::Uuid;

fn made(mode: &str, n: usize) -> u64 {
    // v1 and v6 need a node: random, with the multicast bit, as Fastc's.
    let mut node = *Uuid::new_v4().as_bytes().first_chunk::<6>().unwrap();
    node[0] |= 1;
    let mut prev = Uuid::nil();
    let mut later = 0;
    for _ in 0..n {
        let u = match mode {
            "v4" => Uuid::new_v4(),
            "v7" => Uuid::now_v7(),
            "v1" => Uuid::now_v1(&node),
            _ => Uuid::now_v6(&node),
        };
        if u > prev {
            later += 1;
        }
        prev = u;
    }
    later
}

fn named(n: usize) -> u64 {
    let names: Vec<String> = (0..1024).map(|i| format!("name-{i}.example.com")).collect();
    let mut prev = Uuid::nil();
    let mut later = 0;
    for i in 0..n {
        let u = Uuid::new_v5(&Uuid::NAMESPACE_DNS, names[i & 1023].as_bytes());
        if u > prev {
            later += 1;
        }
        prev = u;
    }
    later
}

fn formatted(n: usize, alloc: bool) -> u64 {
    let ids: Vec<Uuid> = (0..1024).map(|_| Uuid::new_v4()).collect();
    let mut sum = 0u64;
    let mut buf = [0u8; 36];
    for i in 0..n {
        let u = &ids[i & 1023];
        sum += if alloc {
            u.to_string().as_bytes()[i % 36] as u64
        } else {
            u.hyphenated().encode_lower(&mut buf).as_bytes()[i % 36] as u64
        };
    }
    sum
}

fn parsed(n: usize) -> u64 {
    let texts: Vec<String> = (0..1024).map(|_| Uuid::new_v4().to_string()).collect();
    let mut prev = Uuid::nil();
    let mut later = 0;
    for i in 0..n {
        let u = Uuid::parse_str(&texts[i & 1023]).unwrap();
        if u > prev {
            later += 1;
        }
        prev = u;
    }
    later
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: usize = a[2].parse().unwrap();
    let r = match a[1].as_str() {
        "v5" => named(n),
        "format" => formatted(n, true),
        "format_buf" => formatted(n, false),
        "parse" => parsed(n),
        m => made(m, n),
    };
    println!("{r}");
}
