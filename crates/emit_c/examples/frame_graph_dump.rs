//! Canonical output matching compiler/frame_graph_dump.fc.
use fastc_emit_c::finite_frame_order;

fn dump(order: &[usize]) {
    let code = order.iter().fold(0usize, |code, i| code * 4 + i + 1);
    println!("{} {code}", order.len());
}

fn main() {
    for bits in 0..512 {
        let edges: Vec<Vec<usize>> = (0..3).map(|i|
            (0..3).filter(|&j| bits & (1 << (i * 3 + j)) != 0).collect()).collect();
        for mask in 0..8 {
            let unknown: Vec<_> = (0..3).map(|i| mask & (1 << i) != 0).collect();
            dump(&finite_frame_order(&edges, &unknown));
        }
    }
    let edges = vec![vec![1,1], vec![], vec![3], vec![], vec![99],
        vec![usize::MAX], vec![4], vec![5]];
    dump(&finite_frame_order(&edges, &[false,false,false,true,false,false,false,false]));
    let n = 50_000;
    let mut chain: Vec<_> = (1..n).map(|i| vec![i]).collect();
    chain.push(vec![]);
    let order = finite_frame_order(&chain, &vec![false; n]);
    assert!(order.iter().copied().eq((0..n).rev()));
    println!("{} {} {}", order.len(), order[0], order[n - 1]);
}
