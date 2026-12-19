// Count 8-mers over a Vec<u8> DNA sequence, repeated. rustc -O kmer.rs
fn main() {
    let n: usize = 1000000;
    let reps = 40;
    let k: usize = 8;
    let mask: usize = 65535;
    let bases = b"ACGT";
    let mut seq: Vec<u8> = Vec::new();
    let mut state: i64 = 12345;
    for _ in 0..n {
        state = (state * 1103515245 + 12345) % 2147483648;
        seq.push(bases[(state / 65536 % 4) as usize]);
    }
    let mut counts: Vec<i64> = vec![0; mask + 1];
    for _ in 0..reps {
        let mut code: usize = 0;
        for i in 0..seq.len() {
            let b = seq[i];
            let v = if b == b'C' { 1 } else if b == b'G' { 2 } else if b == b'T' { 3 } else { 0 };
            code = ((code << 2) | v) & mask;
            if i >= k - 1 {
                counts[code] += 1;
            }
        }
    }
    let mut best = 0;
    for c in 0..counts.len() {
        if counts[c] > counts[best] {
            best = c;
        }
    }
    println!("{} {} {}", best, counts[best], counts[0]);
}
