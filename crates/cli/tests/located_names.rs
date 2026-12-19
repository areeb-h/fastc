//! A program's own name spelled `FC_LOC`, the C backend's marker for a
//! source location, stays its own in the generated C: here a local that
//! may be moved, whose name the debug check of a read after its move
//! (ADR 0067, O3) carries as text.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

#[test]
fn a_moved_locals_name_stays_its_own() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = std::fs::read_to_string(root.join("tests/golden/moves.fc")).unwrap();
    let dir = std::env::temp_dir().join(format!("fastc-located-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("moves.fc");
    std::fs::write(&file, source.replace("out", "FC_LOC")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("explain-c").arg(&file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let c = String::from_utf8(out.stdout).unwrap();
    assert!(c.contains(r#"FC_LIVE(FC_LOC_1, FC_LOC_1_mv, "FC_\114OC")"#), "{c}");
    assert!(c.contains(r#"FC_MOVE(fc_arr_moved, FC_LOC_1, FC_LOC_1_mv, "FC_\114OC")"#), "{c}");
    assert!(!c.contains("\"__FILE__"), "{c}");
    let _ = std::fs::remove_dir_all(&dir);
}
