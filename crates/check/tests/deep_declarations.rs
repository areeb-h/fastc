//! Declarations naming one another thousands deep are checked in time in
//! proportion to their number: each declaration's size is counted once,
//! with lists rather than recursion as deep as the chain, and every type
//! too large is refused in one pass.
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

/// Checks `source` on a small stack, in well under 20 seconds, and gives
/// the errors' messages.
fn check_quickly(source: String) -> Vec<String> {
    // A small stack: nothing may recurse as deep as the chain.
    let (took, messages) = std::thread::Builder::new().stack_size(4 << 20).spawn(move || {
        let (ast, errors) = parse(&source);
        assert!(errors.is_empty(), "{errors:?}");
        let started = Instant::now();
        let messages = match check(&ast, &SourceFile::new("deep.fc", source.clone())) {
            Ok(_) => Vec::new(),
            Err(ds) => ds.into_iter().map(|d| d.message).collect(),
        };
        (started.elapsed(), messages)
    }).unwrap().join().unwrap();
    // Linear work takes well under a second, even in a debug build;
    // work quadratic in the thousands of declarations takes minutes.
    assert!(took < Duration::from_secs(20), "checking took {took:?}");
    messages
}

fn checks_quickly(source: String) {
    let messages = check_quickly(source);
    assert!(messages.is_empty(), "{messages:?}");
}

#[test]
fn ten_thousand_declarations_holding_arrays_of_the_one_before_check_quickly() {
    checks_quickly(chain(10_000, 200, false));
}

#[test]
fn a_generic_type_around_the_chain_checks_quickly() {
    checks_quickly(chain(10_000, 200, true));
}

/// `B10` of 4095 values in place, then `count` records each holding three
/// of it, too large, and an array of the one before.
fn rounds(count: usize) -> String {
    let mut s = String::from("type B0(a: int, b: int)\n");
    for k in 1..=10 {
        s.push_str(&format!("type B{k}(a: B{}, b: B{})\n", k - 1, k - 1));
    }
    s.push_str("type R0(x: B10, y: B10, z: B10)\n");
    for k in 1..count {
        s.push_str(&format!("type R{k}(p: [R{}], x: B10, y: B10, z: B10)\n", k - 1));
    }
    s.push_str("fn main() {\n    print(1)\n}\n");
    s
}

#[test]
fn eight_thousand_too_large_declarations_are_refused_in_one_pass() {
    let messages = check_quickly(rounds(8000));
    assert!(!messages.is_empty());
    assert!(messages.iter().all(|m| m.starts_with("a value of `R") && m.contains("too large")), "{messages:?}");
    assert!(messages[0].starts_with("a value of `R0` "), "{messages:?}");
}

#[test]
fn a_type_argument_growing_around_ten_thousand_declarations_is_refused() {
    let mut s = String::new();
    for k in 0..10_000 {
        let next = if k == 9_999 { "G0[T?]".to_string() } else { format!("G{}[T]", k + 1) };
        s.push_str(&format!("type G{k}[T](v: T, a: [{next}])\n"));
    }
    s.push_str("fn main() {\n    print(1)\n}\n");
    let messages = check_quickly(s);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].starts_with("`G9999` holds `G0[T?]`"), "{messages:?}");
}

/// `n` generic types, each holding arrays of the next with one type
/// argument grown by a tuple, `params` arguments in all: the types the
/// first names, behind arrays, have arguments of every size up to `n`.
fn growing_arguments(n: usize, params: usize) -> String {
    let names: Vec<String> = (0..params).map(|p| format!("A{p}")).collect();
    let all = names.join(", ");
    let mut s = String::new();
    for i in 0..n {
        let fields: Vec<String> = (0..params).map(|p| {
            let args: Vec<String> = names.iter().enumerate().map(|(q, a)| if q == p { format!("({a}, int)") } else { a.clone() }).collect();
            format!("f{p}: [T{}[{}]]", i + 1, args.join(", "))
        }).collect();
        s.push_str(&format!("type T{i}[{all}]({})\n", fields.join(", ")));
    }
    let last: Vec<String> = names.iter().map(|a| format!("v{a}: {a}")).collect();
    s.push_str(&format!("type T{n}[{all}]({})\n", last.join(", ")));
    s.push_str("fn main() {\n    print(1)\n}\n");
    s
}

#[test]
fn types_naming_others_with_growing_arguments_check_quickly() {
    checks_quickly(growing_arguments(1600, 2));
    checks_quickly(growing_arguments(150, 3));
}
