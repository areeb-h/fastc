// Five-point stencil over a flat 2-D Vec<f64>, repeated. rustc -O stencil.rs
fn main() {
    let w: usize = 512;
    let h: usize = 512;
    let reps: usize = 400;
    let mut g: Vec<f64> = (0..w * h).map(|j| (j % 13) as f64 * 0.1).collect();
    let mut o: Vec<f64> = vec![0.0; w * h];
    let mut total = 0.0f64;
    for r in 0..reps {
        g[r % (w * h)] += 1.0;
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                o[i] = g[i - 1] + g[i + 1] + g[i - w] + g[i + w] - 4.0 * g[i];
            }
        }
        total += o[w + 1] + o[(h - 2) * w + (w - 2)];
    }
    println!("{:.6}", total);
}
