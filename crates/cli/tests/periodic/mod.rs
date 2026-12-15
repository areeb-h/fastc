//! Pipelines over periodic arrays (`a.push(i % k)`), folded at compile
//! time or summed by period at run time, against plain Rust references.

use super::*;

#[test]
fn folded_periodic_pipeline_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for (case, n, k) in [(0, 0i64, 7i64), (1, 1, 7), (2, 6, 7), (3, 7, 7), (4, 8, 7), (5, 20003, 17), (6, 10000, 200)] {
        source.push_str(&format!("    n{case} = {n}\n    mut a{case}: [int] = []\n    for i in 0..n{case} {{\n        a{case}.push(i % {k})\n    }}\n    print(a{case}.filter(it >= 0 and it < 100).map(it * 2).map(it + 5).filter(it < 150).reduce(0, (acc, x) => acc + x))\n"));
        let sum: i64 = (0..n).map(|i| i % k).filter(|x| *x < 100).map(|x| x * 2 + 5).filter(|x| *x < 150).sum();
        expected.push_str(&format!("{sum}\n"));
    }
    source.push_str("    mut escaped: [int] = []\n    for i in 0..9 {\n        escaped.push(i % 3)\n    }\n    print(escaped.map(it % 2).reduce(0, (acc, x) => acc + x))\n    print(escaped[0])\n");
    expected.push_str("3\n0\n");
    source.push_str("}\n");
    let path = root().join("target").join(format!("folded-periodic-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* folded periodic pipeline */").count(), 7);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn runtime_periodic_pipeline_reference() {
    let source = "fn calculate(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 7)\n    }\n    return a.filter(it >= 0 and it < 5).map(it * 2).reduce(3, (acc, x) => acc + x)\n}\nfn zero(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 3)\n    }\n    return a.map(it * 0).reduce(7, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..30 {\n        print(calculate(n))\n    }\n    print(calculate(-3))\n    print(zero(100))\n}\n";
    let mut expected = String::new();
    for n in 0..30 {
        let sum = 3 + (0..n).map(|i| i % 7).filter(|x| *x < 5).map(|x| x * 2).sum::<i64>();
        expected.push_str(&format!("{sum}\n"));
    }
    expected.push_str("3\n7\n");
    let path = root().join("target").join(format!("runtime-periodic-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* runtime periodic pipeline */").count(), 2);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn runtime_periodic_pipeline_overflow() {
    let source = "fn calculate(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 3)\n    }\n    return a.map(it % 3).reduce(9223372036854775806, (acc, x) => acc + x)\n}\nfn main() {\n    print(calculate(2))\n    print(calculate(3))\n}\n";
    let path = root().join("target").join(format!("runtime-periodic-overflow-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* runtime periodic pipeline */"));
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success());
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn signed_runtime_periodic_reference() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 5)\n    }\n    return a.map(it % 5).map(it - 3).reduce(0, (acc, x) => acc + x)\n}\nfn balanced(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 5)\n    }\n    return a.map(it % 5).map(it - 2).reduce(7, (acc, x) => acc + x)\n}\nfn positive(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 5)\n    }\n    return a.map(it % 5).map(it - 1).reduce(0, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..30 {\n        print(calc(n))\n        print(balanced(n))\n        print(positive(n))\n    }\n    print(calc(-3))\n}\n";
    let mut expected = String::new();
    for n in 0..30 {
        for (offset, seed) in [(3, 0), (2, 7), (1, 0)] {
            let sum = seed + (0..n).map(|i| i % 5 - offset).sum::<i64>();
            expected.push_str(&format!("{sum}\n"));
        }
    }
    expected.push_str("0\n");
    let path = root().join("target").join(format!("signed-periodic-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* signed runtime periodic pipeline */").count(), 3);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn signed_runtime_periodic_cancellation_overflow() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 2)\n    }\n    return a.map(it % 2).map(1 - it * 2).reduce(9223372036854775807, (acc, x) => acc + x)\n}\nfn main() {\n    print(calc(0))\n    print(calc(2))\n}\n";
    let path = root().join("target").join(format!("signed-cancellation-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* signed runtime periodic pipeline */"));
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success());
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}
