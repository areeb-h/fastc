//! Declarations naming one another thousands deep are checked in time in
//! proportion to their number: each declaration's size is counted once,
//! with lists rather than recursion as deep as the chain.
use std::time::{Duration, Instant};

use fastc_check::check;
use fastc_syntax::{parse, SourceFile};

/// `type R0(v: int)`, then each `Rk` holding two arrays of the one before
/// (`generic`: inside `G[…]`), and a variable of the last used `uses` times.
fn chain(depth: usize, uses: usize, generic: bool) -> String {
    let mut s = String::from("type R0(v: int)\n");
    for k in 1..=depth {
        s.push_str(&format!("type R{k}(a: [R{}], b: [R{}])\n", k - 1, k - 1));
    }
    s.push_str("type G[T](v: T)\nfn main() {\n");
    if generic {
        s.push_str(&format!("    x: G[[R{depth}]] = G(v: [])\n    mut n = 0\n"));
    } else {
        s.push_str(&format!("    x: [R{depth}] = []\n    mut n = 0\n"));
    }
    for _ in 0..uses {
        s.push_str(if generic { "    n += x.v.count()\n" } else { "    n += x.count()\n" });
    }
    s.push_str("    print(n)\n}\n");
    s
}

fn checks_quickly(source: String) {
    // A small stack: nothing may recurse as deep as the chain.
    let took = std::thread::Builder::new().stack_size(4 << 20).spawn(move || {
        let (ast, errors) = parse(&source);
        assert!(errors.is_empty(), "{errors:?}");
        let started = Instant::now();
        check(&ast, &SourceFile::new("deep.fc", source.clone())).expect("the chain checks");
        started.elapsed()
    }).unwrap().join().unwrap();
    // Linear work takes well under a second, even in a debug build;
    // work quadratic in the 10,000 declarations takes minutes.
    assert!(took < Duration::from_secs(20), "checking took {took:?}");
}

#[test]
fn ten_thousand_declarations_holding_arrays_of_the_one_before_check_quickly() {
    checks_quickly(chain(10_000, 200, false));
}

#[test]
fn a_generic_type_around_the_chain_checks_quickly() {
    checks_quickly(chain(10_000, 200, true));
}
