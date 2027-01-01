//! Canonical output matching compiler/drivers/frame_graph_dump.fc.
use fastc_emit_c::finite_frame_order;

fn dump(order: &[usize], bounds: &[i64]) {
    let code = order.iter().fold(0usize, |code, i| code * 4 + i + 1);
    let bounds = bounds.iter().map(i64::to_string).collect::<Vec<_>>().join(" ");
    println!("{} {code} {bounds}", order.len());
}

// Independent small-graph fixed point, not the Fastc port's leaf-first
// algorithm. No path can have a finite bound until every dependency has
// one. The oracle uses checked_add rather than subtraction to check size.
fn weighted_oracle(edges: &[Vec<usize>], unknown: &[bool], weights: &[i64], ceiling: i64) -> Vec<i64> {
    let mut bounds = vec![-1i64; edges.len()];
    for _ in 0..edges.len() {
        for i in 0..edges.len() {
            if unknown[i] || weights[i] < 0 {
                continue;
            }
            let mut largest = 0;
            let mut finite = true;
            for &j in &edges[i] {
                match bounds.get(j) {
                    Some(&v) if v >= 0 => largest = largest.max(v),
                    _ => { finite = false; break; }
                }
            }
            if finite {
                if let Some(v) = weights[i].checked_add(largest).filter(|v| *v <= ceiling) {
                    bounds[i] = v;
                }
            }
        }
    }
    bounds
}

fn main() {
    for bits in 0..512 {
        let edges: Vec<Vec<usize>> = (0..3).map(|i|
            (0..3).filter(|&j| bits & (1 << (i * 3 + j)) != 0).collect()).collect();
        for mask in 0..8 {
            let unknown: Vec<_> = (0..3).map(|i| mask & (1 << i) != 0).collect();
            dump(&finite_frame_order(&edges, &unknown),
                 &weighted_oracle(&edges, &unknown, &[0,16,32], 32));
        }
    }
    let edges = vec![vec![1,1], vec![], vec![3], vec![], vec![99],
        vec![usize::MAX], vec![4], vec![5]];
    let unknown = [false,false,false,true,false,false,false,false];
    dump(&finite_frame_order(&edges, &unknown),
         &weighted_oracle(&edges, &unknown, &[16;8], 64));
    let huge = vec![vec![1], vec![], vec![0], vec![], vec![3], vec![5]];
    let flags = [false;6];
    let weights = [1, i64::MAX, 0, -1, 16, 0];
    let bounds = weighted_oracle(&huge, &flags, &weights, i64::MAX);
    assert_eq!(bounds, vec![-1, i64::MAX, -1, -1, -1, -1]);
    dump(&finite_frame_order(&huge, &flags), &bounds);
    let n = 50_000;
    let mut chain: Vec<_> = (1..n).map(|i| vec![i]).collect();
    chain.push(vec![]);
    let order = finite_frame_order(&chain, &vec![false; n]);
    assert!(order.iter().copied().eq((0..n).rev()));
    // The exact weighted answer of a linear chain is closed-form.
    println!("{} {} {} {} 16", order.len(), order[0], order[n - 1], n*16);
}
