use std::{fs, process::Command, time::{SystemTime, UNIX_EPOCH}};
#[test]
fn explicit_failure_and_shorthand_cross_module_native_boundaries() {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("fastc-sc1-modules-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    let _cleanup = Cleanup(root.clone());
    fs::write(root.join("data.fc"), "type ParseError(text: str)\nexport fn parse(text: str) -> int fails ParseError {\nreturn text.to_int() catch fail ParseError(text:)\n}\n").unwrap();
    fs::write(root.join("main.fc"), "import data\nfn describe(text: str) -> str {\nnumber = data.parse(text) catch error => return error.text\nreturn \"{number}\"\n}\nfn main() {\nprint(describe(\"42\"))\nprint(describe(\"owned error\"))\n}\n").unwrap();
    let binary = root.join("program");
    for debug in [false, true] {
        let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
        build.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary)
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1");
        if debug { build.arg("--debug"); }
        let output = build.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let output = Command::new(&binary).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"42\nowned error\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}
