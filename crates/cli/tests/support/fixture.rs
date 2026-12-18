//! A folder of files for a test of `fastc test`, removed when dropped.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub struct Fixture(pub PathBuf);

impl Fixture {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fastc-testing-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Exit code, stdout with the closing time as `(…)`, and stderr.
    pub fn fastc(&self, dir: &str, args: &[&str]) -> (i32, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_fastc")).args(args).current_dir(self.0.join(dir))
            .env("FASTC_CACHE", self.0.join(".cache")).env_remove("FASTC_STRICT").output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).lines().map(|l| match l.rfind(" (") {
            Some(i) if l.ends_with(" s)") => format!("{} (…)", &l[..i]),
            _ => l.to_string(),
        }).collect::<Vec<_>>().join("\n");
        (out.status.code().unwrap_or(-1), stdout, String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
