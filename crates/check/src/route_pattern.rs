//! Restricted HTTP route-pattern analysis. No request parsing or I/O.
//! See docs/language/http-application.md. Not yet wired into the checker.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Literal(String),
    Parameter(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutePattern(Vec<Segment>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternError {
    Budget,
    NotAbsolute,
    EmptySegment,
    InvalidLiteral,
    InvalidParameter,
    DuplicateParameter,
}

impl RoutePattern {
    pub fn parse(path: &str) -> Result<Self, PatternError> {
        if path.len() > 4096 {
            return Err(PatternError::Budget);
        }
        let rest = path.strip_prefix('/').ok_or(PatternError::NotAbsolute)?;
        if rest.is_empty() {
            return Ok(Self(Vec::new()));
        }
        let mut segments = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        for part in rest.split('/') {
            if segments.len() == 64 {
                return Err(PatternError::Budget);
            }
            if part.is_empty() {
                return Err(PatternError::EmptySegment);
            }
            let segment = if let Some(name) = part.strip_prefix(':') {
                let mut bytes = name.bytes();
                if !bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                    || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return Err(PatternError::InvalidParameter);
                }
                if !names.insert(name) {
                    return Err(PatternError::DuplicateParameter);
                }
                Segment::Parameter(name.into())
            } else {
                if matches!(part, "." | "..")
                    || !part.bytes().all(|b| b.is_ascii_alphanumeric()
                        || matches!(b, b'_' | b'-' | b'.' | b'~'))
                {
                    return Err(PatternError::InvalidLiteral);
                }
                Segment::Literal(part.into())
            };
            segments.push(segment);
        }
        Ok(Self(segments))
    }

    pub fn segments(&self) -> &[Segment] {
        &self.0
    }

    /// Whether two patterns accept a common path in the restricted grammar.
    /// The caller must compare HTTP methods separately.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|(a, b)| match (a, b) {
                (Segment::Literal(a), Segment::Literal(b)) => a == b,
                _ => true,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_root_and_parameters() {
        assert!(RoutePattern::parse("/").unwrap().segments().is_empty());
        assert_eq!(RoutePattern::parse("/users/:id").unwrap().segments(),
            &[Segment::Literal("users".into()), Segment::Parameter("id".into())]);
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_paths() {
        for path in ["", "users", "//", "/users/", "/a//b", "/.", "/..",
            "/%2f", "/a?b", "/a#b", "/a\\b", "/:1", "/:", "/:a/:a",
            "/{id}", "/a*", "/é", "/a\0b"] {
            assert!(RoutePattern::parse(path).is_err(), "{path:?}");
        }
        assert_eq!(RoutePattern::parse(&format!("/{}", "a".repeat(4096))),
            Err(PatternError::Budget));
        assert_eq!(RoutePattern::parse(&"/a".repeat(65)), Err(PatternError::Budget));
        assert!(RoutePattern::parse(&"/a".repeat(64)).is_ok());
    }

    #[test]
    fn overlap_is_symmetric_and_segment_aware() {
        for (a, b, expected) in [
            ("/", "/", true), ("/", "/:id", false),
            ("/users/:id", "/users/new", true),
            ("/users/:id", "/users/:name", true),
            ("/users/:id", "/posts/:id", false),
            ("/:a/x", "/y/:b", true),
            ("/a", "/a/b", false), ("/a", "/b", false),
        ] {
            let a = RoutePattern::parse(a).unwrap();
            let b = RoutePattern::parse(b).unwrap();
            assert_eq!(a.overlaps(&b), expected);
            assert_eq!(b.overlaps(&a), expected);
        }
    }
}
