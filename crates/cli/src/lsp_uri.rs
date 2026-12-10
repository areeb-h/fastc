//! Local UTF-8 file URI decoding; filesystem containment is a separate check.
use std::path::PathBuf;

pub fn file_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?;
    let raw = raw.strip_prefix("localhost/").map(|s| &raw[raw.len()-s.len()-1..]).unwrap_or(raw);
    if !raw.starts_with('/') || raw.starts_with("//") { return None; }
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(b) = bytes.next() {
        let b = if b == b'%' {
            let hi = (bytes.next()? as char).to_digit(16)?;
            let lo = (bytes.next()? as char).to_digit(16)?;
            let b = (hi * 16 + lo) as u8;
            if matches!(b, b'/' | b'\\') { return None; }
            b
        } else {
            if matches!(b, b'?' | b'#' | b' ' | b'\\') { return None; }
            b
        };
        if b.is_ascii_control() { return None; }
        decoded.push(b);
    }
    let path = String::from_utf8(decoded).ok()?;
    if path.split('/').skip(1).any(|part| matches!(part, "." | ".." | "")) {
        return None;
    }
    #[cfg(windows)]
    let path = {
        let drive = path.as_bytes();
        if drive.len() < 4 || !drive[1].is_ascii_alphabetic() || drive[2] != b':' || drive[3] != b'/' {
            return None;
        }
        if path[3..].contains(':') { return None; }
        PathBuf::from(&path[1..])
    };
    #[cfg(not(windows))]
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

#[test]
fn local_paths_and_rejections() {
    let prefix = if cfg!(windows) { "/C:" } else { "" };
    let uri = format!("file://{prefix}/src/a%20%C3%A9.fc");
    assert!(file_path(&uri).unwrap().ends_with("src/a é.fc"));
    assert_eq!(file_path(&uri), file_path(&uri.replacen("file://", "file://localhost", 1)));
    for bad in ["../a", "%2e%2e/a", "a%2fb", "a%5cb", "a%00", "a%FF", "a%", "a#b", "a?b", "a//b"] {
        assert!(file_path(&format!("file://{prefix}/src/{bad}")).is_none(), "{bad}");
    }
    assert!(file_path("file://remote/src/a.fc").is_none());
    assert!(file_path("https://localhost/src/a.fc").is_none());
}
