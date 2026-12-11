//! std modules through the checker and C emitter (ADR 0043), with a
//! stand-in table, so the rules are tested apart from the shipped modules.

use fastc_syntax::module_graph::GraphLimits;
use fastc_syntax::module_loader::{load_with_std, LoadLimits};
use std::path::Path;

const LIMITS: LoadLimits = LoadLimits {
    graph: GraphLimits { nodes: 16, edges: 32, depth: 16 },
    source_bytes: 1 << 16,
};

const STD: &[(&str, &str)] = &[(
    "greet",
    "export type Box(text: str)\n\nexport fn hello() -> Box = Box(text: secret())\n\nfn secret() -> str = \"from std\"\n",
)];

#[test]
fn std_and_project_modules_with_the_same_names_stay_apart() {
    let root = std::env::temp_dir().join(format!("fastc-std-modules-{}", std::process::id()));
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::write(root.join("app/greet.fc"), "export type Box(count: int)\n\nexport fn hello() -> Box = Box(count: 1)\n").unwrap();
    std::fs::write(root.join("main.fc"),
        "import std.greet.{Box, hello}\nimport app.greet\n\nfn main() {\n    b: Box = hello()\n    print(b, greet.hello())\n}\n").unwrap();
    let graph = load_with_std(&root, Path::new("main.fc"), LIMITS, STD).unwrap();
    let program = fastc_check::check_modules(&graph).unwrap_or_else(|errors|
        panic!("{:?}", errors.iter().map(|e| &e.diagnostic.message).collect::<Vec<_>>()));
    let boxes: Vec<_> = program.types.iter().filter(|t| t.name == "Box").collect();
    assert_eq!(boxes.len(), 2);
    assert_ne!(boxes[0].c, boxes[1].c, "two `Box` types need two C names");
    let c = fastc_emit_c::emit(&program, "main.fc");
    for t in &boxes {
        assert!(c.contains(&format!("struct {}_t", t.c)), "{} is emitted", t.c);
    }
    let _ = std::fs::remove_dir_all(&root);
}
