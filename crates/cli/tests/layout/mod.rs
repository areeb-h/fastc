use super::{root, fastc_with_layout, fastc_with_direct_tune};

#[test]
fn narrow_local_pipeline_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    // Exercise every narrow descriptor, including unsigned values above
    // the corresponding signed limit, with multiple independent reads.
    for (k, values) in [
        vec![0, 255, 17],
        vec![-128, 127, 17],
        vec![0, 65535, 256],
        vec![-32768, 32767, 149],
        vec![0, 4294967295, 65536],
        vec![-2147483648, 2147483647, 100],
        vec![],
    ].into_iter().enumerate() {
        let values: Vec<i64> = if values.is_empty() { values } else { values.iter().copied().cycle().take(35).collect() };
        source.push_str(&format!("    mut a{k}: [int] = []\n"));
        for v in &values {
            source.push_str(&format!("    a{k}.push({v})\n"));
        }
        if let Some(v) = values.first() {
            source.push_str(&format!("    print(a{k}[0])\n"));
            expected.push_str(&format!("{v}\n"));
        }
        for seed in [0, 7] {
            source.push_str(&format!("    print(a{k}.filter(it >= 0 and it < 1000).map(it * 3 + 1).reduce({seed}, (acc, x) => acc + x))\n"));
            let sum = seed + values.iter().copied().filter(|x| (0..1000).contains(x)).map(|x| x*3+1).sum::<i64>();
            expected.push_str(&format!("{sum}\n"));
        }
    }
    source.push_str("    mut b: [int] = []\n    for i in 0..101 {\n        b.push(i % 200 - 50)\n    }\n    print(b.filter(it >= 0 and it < 100).map(it * 2 + 5).reduce(0, (acc, x) => acc + x))\n}\n");
    expected.push_str(&format!("{}\n", (0..101i64).map(|i| i%200-50).filter(|x| (0..100).contains(x)).map(|x| x*2+5).sum::<i64>()));
    let path = root().join("target").join(format!("layout-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let run = |args: &[&str], symbolic, layout| fastc_with_layout(args, true, Some(symbolic), "0", "1", "1", ("1","1","1","1"), layout);
    let c = run(&["explain-c", rel], "1", "1");
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let generated = String::from_utf8_lossy(&c.stdout);
    for desc in ["&fc_t_byte", "&fc_t_i8", "&fc_t_u16", "&fc_t_i16", "&fc_t_u32", "&fc_t_i32"] {
        assert!(generated.contains(&format!("fc_arr_new({desc},")), "missing {desc}");
    }
    assert!(generated.contains("/* direct narrow storage vector pipeline */"));
    for symbolic in ["0","1"] {
        for layout in ["0","1"] {
            for args in [vec!["run","--debug",rel], vec!["run",rel]] {
                let out = run(&args, symbolic, layout);
                assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
                assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
                assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
            }
        }
    }
    for args in [vec!["run","--debug",rel], vec!["run",rel]] {
        let scalar = fastc_with_layout(&args, true, Some("1"), "0", "0", "0", ("0","0","0","0"), "1");
        assert!(scalar.status.success(), "{}", String::from_utf8_lossy(&scalar.stderr));
        assert!(scalar.stderr.is_empty());
        assert_eq!(String::from_utf8_lossy(&scalar.stdout), expected);
    }
    assert!(generated.contains("fc_direct_avx2_"));
    for (max, tune) in [("0","0"), ("1","1")] {
        for args in [vec!["run","--debug",rel], vec!["run",rel]] {
            let out = fastc_with_direct_tune(&args, true, Some("1"), "0", "1", "1", (max,"1","1","0"), ("1",tune));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    // The shipped compiler (no `research-controls`) ignores these
    // variables, so only a research build refuses a bad value.
    if cfg!(feature = "research-controls") {
        let invalid_tune = fastc_with_direct_tune(&["run",rel], true, Some("1"), "0", "1", "1", ("1","1","1","0"), ("1","invalid"));
        assert_eq!(invalid_tune.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&invalid_tune.stderr).contains("FASTC_SIMD_DIRECT_TUNE"));
        let invalid = run(&["run",rel], "1", "invalid");
        assert_eq!(invalid.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_PIPELINE_LAYOUT"));
    }
    std::fs::remove_file(path).unwrap();
}
