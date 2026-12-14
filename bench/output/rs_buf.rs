use std::io::Write;
fn main() {
    let out = std::io::stdout();
    let mut w = std::io::BufWriter::with_capacity(65536, out.lock());
    for i in 0..1000000 { writeln!(w, "line {i} of the output").unwrap(); }
    for i in 0..1000000 { writeln!(w, "{i}").unwrap(); }
}
