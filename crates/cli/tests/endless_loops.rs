//! A loop that never ends runs for ever, whichever C compiler builds it
//! (`-fno-finite-loops`, crates/cli/src/native_flags.rs).
use std::process::{Command, Stdio};
use std::time::Duration;

const APP: &str = "fn spin(k: int) -> int {
    mut n = k
    while n > 0 {
        n = n % 1000003 + 1
    }
    5
}

fn main() {
    print(spin(1))
}
";

#[test]
fn a_loop_that_never_ends_is_kept() {
    let dir = std::env::temp_dir().join(format!("fastc-endless-loops-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.fc"), APP).unwrap();
    let mut built = 0;
    for cc in ["gcc", "clang"] {
        if !Command::new(cc).arg("--version").output().is_ok_and(|o| o.status.success()) { continue; }
        for mode in [&[][..], &["--fast"][..]] {
            let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).env("CC", cc)
                .arg("build").args(mode).args(["app.fc", "-o", cc]).output().unwrap();
            assert!(out.status.success(), "{cc}: {}", String::from_utf8_lossy(&out.stderr));
            let mut app = Command::new(dir.join(cc)).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let ended = app.try_wait().unwrap();
            let _ = app.kill();
            let _ = app.wait();
            assert!(ended.is_none(), "{cc} {mode:?}: {ended:?}");
            built += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(built > 0, "no C compiler was found");
}
