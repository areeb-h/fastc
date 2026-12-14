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

/// What a guide program says it prints: the lines after a bare
/// "Expected output:", or what that line gives: items in backticks, items
/// separated by commas before "one per line", or the line itself.
fn stated_output(after: &str) -> Option<String> {
    let mut lines = after.lines().skip_while(|l| l.trim().is_empty());
    let rest = lines.next()?.strip_prefix("Expected output:")?.trim();
    if rest.is_empty() {
        let body: Vec<&str> = lines.take_while(|l| !l.trim().is_empty()).collect();
        return Some(body.iter().map(|l| format!("{l}\n")).collect());
    }
    let (rest, listed) = match rest.strip_suffix(", one per line") {
        Some(items) => (items, true),
        None => (rest, false),
    };
    let items: Vec<&str> = if rest.contains('`') {
        rest.split('`').skip(1).step_by(2).collect()
    } else if listed {
        rest.split(", ").collect()
    } else {
        vec![rest]
    };
    Some(items.iter().map(|l| format!("{l}\n")).collect())
}

#[test]
fn guide_programs_check_and_print_what_they_say() {
    let guide = include_str!("../../../docs/agent-quickstart.md");
    let root = std::env::temp_dir().join(format!("fastc-guide-programs-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(root.clone());
    let compiler = env!("CARGO_BIN_EXE_fastc");
    let (mut checked, mut ran) = (0, 0);
    for (i, part) in guide.split("```fastc\n").enumerate().skip(1) {
        let (source, after) = part.split_once("```").unwrap();
        if !source.contains("fn main(") {
            continue;
        }
        let path = root.join(format!("guide{i}.fc"));
        fs::write(&path, source).unwrap();
        let check = Command::new(compiler).arg("check").arg(&path).output().unwrap();
        assert!(check.status.success(), "guide program {i} doesn't check:\n{source}\n{}", String::from_utf8_lossy(&check.stderr));
        checked += 1;
        if let Some(expected) = stated_output(after) {
            let run = Command::new(compiler).arg("run").arg(&path)
                .env("FASTC_CACHE", root.join("cache")).output().unwrap();
            assert!(run.status.success(), "guide program {i}: {run:?}");
            assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "guide program {i}:\n{source}");
            ran += 1;
        }
    }
    assert!(checked >= 16 && ran >= 12, "checked {checked}, ran {ran}");
}
