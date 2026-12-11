//! Logical module paths. Filesystem containment is a separate loader obligation.
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModulePath(Vec<String>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    Empty,
    TooLong,
    InvalidSegment,
}

impl ModulePath {
    /// Bounds are provisional M1 implementation limits, not language guarantees.
    pub fn parse(name: &str) -> Result<Self, PathError> {
        if name.is_empty() {
            return Err(PathError::Empty);
        }
        if name.len() > 4096 {
            return Err(PathError::TooLong);
        }
        let mut segments = Vec::new();
        for segment in name.split('.') {
            if segments.len() == 64 {
                return Err(PathError::TooLong);
            }
            let mut bytes = segment.bytes();
            if !bytes.next().is_some_and(|b| b == b'_' || b.is_ascii_alphabetic())
                || !bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric())
                || crate::lexer::keyword(segment).is_some()
                || matches!(segment, "import" | "export")
            {
                return Err(PathError::InvalidSegment);
            }
            segments.push(segment.to_owned());
        }
        Ok(Self(segments))
    }

    pub fn segments(&self) -> &[String] {
        &self.0
    }

    pub fn qualified(&self) -> String {
        self.0.join(".")
    }

    /// Relative path only. The loader must independently enforce root containment.
    pub fn relative_file(&self) -> PathBuf {
        let mut path = PathBuf::new();
        for segment in &self.0 {
            path.push(segment);
        }
        path.set_extension("fc");
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_paths_are_deterministic() {
        let p = ModulePath::parse("geometry.shapes_2").unwrap();
        assert_eq!(p.qualified(), "geometry.shapes_2");
        assert_eq!(p.relative_file(), PathBuf::from("geometry").join("shapes_2.fc"));
        assert_ne!(p, ModulePath::parse("geometry_shapes_2").unwrap());
    }

    #[test]
    fn reject_invalid_and_unbounded_paths() {
        for name in ["", ".", "..", "a..b", ".a", "a.", "/a", "a/b", "a\\b",
            "C:a", "a.2b", "a.fn", "a.import", "a.export", "a.é", "a\0b"] {
            assert!(ModulePath::parse(name).is_err(), "{name:?}");
        }
        assert_eq!(ModulePath::parse(&"a.".repeat(64)), Err(PathError::TooLong));
        assert_eq!(ModulePath::parse(&"a".repeat(4097)), Err(PathError::TooLong));
    }
}
