use std::{fs, process::Command};

#[test]
fn embedded_examples_execute() {
    let root = std::env::temp_dir().join(format!("fastc-embedded-examples-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(root.clone());
    let compiler = env!("CARGO_BIN_EXE_fastc");
    let expected = [
        ("expense-report", "food 40\ntravel 40\n"),
        ("pipelines", "24\n"),
        ("word-frequency", "code 2\nfast 2\nsafe 1\n"),
        ("ownership", "1 2\n"),
        ("loops", "35 4 3\n[5, 10, 20, 10, 20, 40]\n"),
        ("moves", "[0, 10, 20]\nitem0 0\nitem1 1\n2 1\n[\"shared\"] shared\n"),
        ("chains", "38 2 2 100\n"),
        ("reuse", "[7.5, 15.0, 30.0] [3, 4, 5]\n[1, 2, 3] [10, 20, 30]\n"),
        ("borrow", "20 900\n"),
        ("mut-parameters", "2 [7, 9] 1\n"),
        ("region", "17 [\"a\", \"b\", \"c\"]\n"),
        ("blocks", "511068\n4096\n"),
        ("match-values", "word HI, number 42\n"),
        ("wav-header", "44 44\n44100 2 176400 4000 true\nRIFF WAVE\n13 IHDR\n"),
        ("validation", "42\n-1\n"),
        ("tests", "1250\n"),
        ("request-line", "GET /health\n"),
        ("line-count", "0 lines in 0 files\n"),
        ("rounding", "3 -3\n2 -3\n3 -2\n2 -2\n"),
        ("bytes", "hi\n15\n"),
    ];
    let list = Command::new(compiler).arg("examples").output().unwrap();
    assert!(list.status.success());
    assert_eq!(String::from_utf8(list.stdout).unwrap().lines().collect::<Vec<_>>(),
        expected.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    for (name, output) in expected {
        let source = Command::new(compiler).args(["examples", name]).output().unwrap();
        assert!(source.status.success(), "{name}: {source:?}");
        let path = root.join(format!("{name}.fc"));
        fs::write(&path, source.stdout).unwrap();
        for action in ["check", "run"] {
            let result = Command::new(compiler).arg(action).arg(&path)
                .env("FASTC_CACHE", root.join("cache")).output().unwrap();
            assert!(result.status.success(), "{name}/{action}: {result:?}");
            if action == "run" { assert_eq!(result.stdout, output.as_bytes(), "{name}"); }
        }
    }
}
