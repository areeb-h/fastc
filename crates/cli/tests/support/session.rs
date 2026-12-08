//! Fresh native cache per golden test process.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn test_cache() -> &'static Path {
    static CACHE: OnceLock<PathBuf> = OnceLock::new();
    CACHE.get_or_init(|| {
        let base = super::root().join("target/fastc-test-sessions");
        std::fs::create_dir_all(&base).expect("create test session root");
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)
            .expect("system clock before epoch").as_nanos();
        for attempt in 0..100 {
            let path = base.join(format!("{}-{stamp}-{attempt}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create test cache {}: {e}", path.display()),
            }
        }
        panic!("unable to allocate unique test cache");
    }).as_path()
}

#[test]
fn cache_is_shared_within_session() {
    let path = test_cache();
    assert!(path.is_dir());
    std::thread::scope(|scope| {
        let worker = scope.spawn(test_cache);
        assert_eq!(path, worker.join().unwrap());
    });
}
