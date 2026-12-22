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

/// `R` holding arrays of `C{m}` … `C1`, each `Ci` an array of the next,
/// `C{m}` an array of `R`: a cycle of `m` links, the last holding `big`.
/// `r_at` says where among the `Ci` `R` is declared.
fn cycle(m: usize, big: &str, r_at: usize) -> String {
    let mut s = String::from("type B0(a: int, b: int)\n");
    for k in 1..=10 {
        s.push_str(&format!("type B{k}(a: B{}, b: B{})\n", k - 1, k - 1));
    }
    s.push_str("type Trip[T](x: T, y: T, z: T)\n");
    let r = format!("type R({})\n", (1..=m).rev().map(|i| format!("c{i}: [C{i}]")).collect::<Vec<_>>().join(", "));
    for i in 1..=m {
        if i == r_at {
            s.push_str(&r);
        }
        if i < m {
            s.push_str(&format!("type C{i}(n: [C{}], k: int)\n", i + 1));
        } else {
            s.push_str(&format!("type C{m}(r: [R], big: {big})\n"));
        }
    }
    if r_at > m {
        s.push_str(&r);
    }
    s.push_str("fn main() {\n    xs: [R] = []\n    print(xs.count())\n}\n");
    s
}

#[test]
fn a_long_cycle_through_arrays_gives_one_answer_in_any_order() {
    for r_at in [1, 75, 151] {
        checks_quickly(cycle(150, "B3", r_at));
        let messages = check_quickly(cycle(150, "[Trip[B10]]", r_at));
        assert_eq!(messages.len(), 151, "{r_at}: {messages:?}");
        assert!(messages.iter().all(|m| m.ends_with(" is too large: the records, tuples and optionals in it hold more than 10000 values in place")), "{messages:?}");
    }
}

#[test]
fn a_cycle_of_four_thousand_links_checks_quickly() {
    checks_quickly(cycle(4000, "B10", 1));
}

/// A cycle of `m` generic types of `k` parameters, each holding `nf` sums
/// of eight variants of its parameters in turn.
fn wide_cycle(k: usize, m: usize, nf: usize) -> String {
    let p: Vec<String> = (0..k).map(|i| format!("A{i}")).collect();
    let ps = p.join(", ");
    let arrays = p.iter().enumerate().map(|(q, a)| format!("g{q}: [{a}]")).collect::<Vec<_>>().join(", ");
    let variants: Vec<String> = (0..8).map(|v| {
        let held: Vec<String> = (0..1 + v % 3).map(|j| format!("f{j}: {}", p[(v * 3 + j) % k])).collect();
        format!("V{v}({}, {arrays})", held.join(", "))
    }).collect();
    let mut s = format!("type S0[{ps}] = {}\n", variants.join(" | "));
    let fields = |i: usize| (0..nf).map(|j| {
        let r = (i + j) % k;
        format!("s{j}: S0[{}]", p[r..].iter().chain(&p[..r]).cloned().collect::<Vec<_>>().join(", "))
    }).collect::<Vec<_>>().join(", ");
    s.push_str(&format!("type R[{ps}]({}, {arrays})\n", (1..=m).rev().map(|i| format!("c{i}: [C{i}[{ps}]]")).collect::<Vec<_>>().join(", ")));
    for i in 1..m {
        s.push_str(&format!("type C{i}[{ps}](n: [C{}[{ps}]], {}, {arrays})\n", i + 1, fields(i)));
    }
    s.push_str(&format!("type C{m}[{ps}](r: [R[{ps}]], {}, {arrays})\n", fields(m)));
    s.push_str("fn main() {\n    print(1)\n}\n");
    s
}

#[test]
fn a_wide_cycle_of_generic_types_checks_quickly() {
    checks_quickly(wide_cycle(16, 300, 16));
}

/// A sum of 64 variants of four type parameters, every way of holding
/// six of them, then `m` records each holding `nf` arrays of it, with
/// the parameters in turn and some in tuples of different widths.
fn wide_sums(m: usize, nf: usize) -> String {
    let p = ["A", "B", "C", "D"];
    let mut variants = Vec::new();
    for a in 0..=6usize {
        for b in 0..=6 - a {
            for c in 0..=6 - a - b {
                let d = 6 - a - b - c;
                let mut held = Vec::new();
                for (q, n) in [a, b, c, d].into_iter().enumerate() {
                    held.extend((0..n).map(|j| format!("{}{j}: {}", p[q].to_lowercase(), p[q])));
                }
                variants.push(format!("V{}({})", variants.len(), held.join(", ")));
            }
        }
    }
    variants.truncate(64);
    let mut s = format!("type S[A, B, C, D] = {}\n", variants.join(" | "));
    let mut n = 0;
    for r in 0..m {
        let fields: Vec<String> = (0..nf).map(|j| {
            n += 1;
            let (q, w, v) = (n % 4, n / 4 % 3 + 1, n / 12 % 3 + 1);
            let at = |i: usize| p[(q + i) % 4];
            format!("f{j}: [S[{}, {}, ({}{}), ({}{})]]", at(0), at(1), at(2), ", int".repeat(v), at(3), ", int".repeat(w))
        }).collect();
        s.push_str(&format!("type R{r}[A, B, C, D]({})\n", fields.join(", ")));
    }
    s.push_str("fn main() {\n    print(1)\n}\n");
    s
}

#[test]
fn records_of_sums_of_many_variants_check_quickly() {
    checks_quickly(wide_sums(600, 15));
}

/// A sum of `w + 1` variants, each holding `w` of two type parameters,
/// whose measure counts more than it holds, then `n` records each holding
/// it for two records of different sizes that together fit, last first
/// if `reversed`.
fn merged_uses(n: usize, w: usize, reversed: bool) -> String {
    let variants: Vec<String> = (0..=w).map(|i| {
        let held: Vec<String> = (0..i).map(|j| format!("a{j}: A")).chain((0..w - i).map(|j| format!("b{j}: B"))).collect();
        format!("V{i}({})", held.join(", "))
    }).collect();
    let mut s = format!("type S[A, B] = {}\n", variants.join(" | "));
    let (hi, lo) = (10_000 / w, 10_000 / (2 * w) + 1);
    for p in lo - 1..=hi {
        let fields: Vec<String> = (0..p - 1).map(|j| format!("x{j}: int")).collect();
        s.push_str(&format!("type R{p}({})\n", fields.join(", ")));
    }
    let mut uses: Vec<String> = Vec::new();
    for p in lo..hi - 1 {
        for q in lo..hi - 1 {
            if w * (p + q) + 2 > 10_000 && uses.len() < n {
                uses.push(format!("type U{}(s: S[R{p}, R{q}])\n", uses.len()));
            }
        }
    }
    if reversed {
        uses.reverse();
    }
    s.extend(uses);
    s.push_str("fn main() {\n    print(1)\n}\n");
    s
}

#[test]
fn types_counted_exactly_are_each_counted_on_their_own() {
    // Each is counted afresh: none is refused for the counts before it.
    checks_quickly(merged_uses(200, 64, false));
    checks_quickly(merged_uses(200, 64, true));
}

/// `G0[A]` holding an array of `G1[A]`, and so on to `G{depth}[A]`: one
/// copy of each, made for `G0[int]`, each holding the next.
fn generic_chain(depth: usize) -> String {
    let mut s = String::new();
    for k in 0..depth {
        s.push_str(&format!("type G{k}[A](next: [G{}[A]])\n", k + 1));
    }
    s.push_str(&format!("type G{depth}[A](v: A)\nfn main() {{\n    print(1)\n}}\nfn f(g: G0[int]) -> int = g.next.count()\n"));
    s
}

#[test]
fn five_thousand_generic_types_each_holding_the_next_check_quickly() {
    checks_quickly(generic_chain(5_000));
}

/// Each `Bk[A, B]` holding `B{k+1}` with each argument in turn wrapped in
/// a tuple: level `k` has `k + 1` copies, which outgrow the copy limit.
fn branching(depth: usize) -> String {
    let mut s = String::new();
    for k in 0..depth {
        s.push_str(&format!("type B{k}[A, B](x: [B{n}[(A, int), B]], y: [B{n}[A, (B, int)]])\n", n = k + 1));
    }
    s.push_str(&format!("type B{depth}[A, B](a: A, b: B)\nfn main() {{\n    print(1)\n}}\nfn f(b: B0[int, int]) -> int = 1\n"));
    s
}

#[test]
fn generic_types_needing_too_many_copies_are_refused() {
    let messages = check_quickly(branching(1_000));
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("too many copies of generic type") && messages[0].contains("more than 10000 copies"), "{messages:?}");
    checks_quickly(branching(100));
}
