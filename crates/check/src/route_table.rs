//! Bounded static route table validation, independent of transport.
//! Method properties describe protocol semantics, not proven handler effects.
use crate::route_pattern::{PatternError, RoutePattern, Segment};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get, Head, Post, Put, Patch, Delete, Options, Query,
}

impl Method {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "PATCH" => Self::Patch,
            "DELETE" => Self::Delete,
            "OPTIONS" => Self::Options,
            "QUERY" => Self::Query,
            _ => return None,
        })
    }

    pub fn safe(self) -> bool {
        matches!(self, Self::Get | Self::Head | Self::Options | Self::Query)
    }

    pub fn idempotent(self) -> bool {
        self.safe() || matches!(self, Self::Put | Self::Delete)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RouteError {
    Budget,
    Pattern { index: usize, error: PatternError },
    Conflict { first: usize, second: usize },
    MissingBinding { index: usize, name: String },
    ExtraBinding { index: usize, name: String },
    DuplicateBinding { index: usize, name: String },
}

/// Inputs are already resolved by the caller. Handler IDs are opaque graph-local
/// indices; this helper does not verify their existence, types or effects.
pub struct RouteSpec<'a> {
    pub method: Method,
    pub path: &'a str,
    pub handler: usize,
    pub path_bindings: &'a [&'a str],
}

#[derive(Debug)]
pub struct Route {
    pub method: Method,
    pub pattern: RoutePattern,
    pub handler: usize,
}

/// At most 1024 routes, 1 MiB of pattern and binding text, and 64 bindings
/// per route. Pairwise overlap checks have a fixed worst-case work bound.
/// Return the first error in source order. No partial table on failure.
pub fn validate(specs: &[RouteSpec<'_>]) -> Result<Vec<Route>, RouteError> {
    if specs.len() > 1024 {
        return Err(RouteError::Budget);
    }
    let mut remaining = 1024 * 1024usize;
    let mut routes: Vec<Route> = Vec::with_capacity(specs.len());
    for (index, spec) in specs.iter().enumerate() {
        if spec.path_bindings.len() > 64 {
            return Err(RouteError::Budget);
        }
        for text in std::iter::once(spec.path).chain(spec.path_bindings.iter().copied()) {
            remaining = remaining.checked_sub(text.len()).ok_or(RouteError::Budget)?;
        }
        let pattern = RoutePattern::parse(spec.path)
            .map_err(|error| RouteError::Pattern { index, error })?;
        let expected: std::collections::BTreeSet<&str> = pattern.segments().iter()
            .filter_map(|s| match s {
                Segment::Parameter(n) => Some(n.as_str()),
                Segment::Literal(_) => None,
            }).collect();
        let mut actual = std::collections::BTreeSet::new();
        for &name in spec.path_bindings {
            if !actual.insert(name) {
                return Err(RouteError::DuplicateBinding { index, name: name.into() });
            }
            if !expected.contains(name) {
                return Err(RouteError::ExtraBinding { index, name: name.into() });
            }
        }
        if let Some(&name) = expected.difference(&actual).next() {
            return Err(RouteError::MissingBinding { index, name: name.into() });
        }
        for (first, route) in routes.iter().enumerate() {
            if route.method == spec.method && route.pattern.overlaps(&pattern) {
                return Err(RouteError::Conflict { first, second: index });
            }
        }
        routes.push(Route { method: spec.method, pattern, handler: spec.handler });
    }
    Ok(routes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec<'a>(method: Method, path: &'a str, bindings: &'a [&'a str]) -> RouteSpec<'a> {
        RouteSpec { method, path, handler: 0, path_bindings: bindings }
    }

    #[test]
    fn method_semantics() {
        for (name, safe, idem) in [
            ("GET", true, true), ("HEAD", true, true), ("QUERY", true, true),
            ("OPTIONS", true, true), ("PUT", false, true), ("DELETE", false, true),
            ("POST", false, false), ("PATCH", false, false),
        ] {
            let m = Method::parse(name).unwrap();
            assert_eq!((m.safe(), m.idempotent()), (safe, idem));
        }
        for name in ["get", "Query", "CONNECT", "TRACE", "GET ", ""] {
            assert_eq!(Method::parse(name), None);
        }
    }

    #[test]
    fn same_path_different_methods() {
        assert_eq!(validate(&[
            spec(Method::Get, "/users", &[]),
            spec(Method::Query, "/users", &[]),
            spec(Method::Post, "/users", &[]),
        ]).unwrap().len(), 3);
    }

    #[test]
    fn rejects_conflicts_and_wrong_bindings() {
        assert_eq!(validate(&[
            spec(Method::Get, "/users/:id", &["id"]),
            spec(Method::Get, "/users/new", &[]),
        ]).unwrap_err(), RouteError::Conflict { first: 0, second: 1 });
        assert_eq!(validate(&[spec(Method::Get, "/:id", &[])]).unwrap_err(),
            RouteError::MissingBinding { index: 0, name: "id".into() });
        assert_eq!(validate(&[spec(Method::Get, "/", &["id"])]).unwrap_err(),
            RouteError::ExtraBinding { index: 0, name: "id".into() });
        assert_eq!(validate(&[spec(Method::Get, "/:id", &["id", "id"])]).unwrap_err(),
            RouteError::DuplicateBinding { index: 0, name: "id".into() });
    }

    #[test]
    fn budgets() {
        let specs: Vec<_> = (0..1025).map(|_| spec(Method::Get, "/", &[])).collect();
        assert_eq!(validate(&specs).unwrap_err(), RouteError::Budget);
        let bindings = ["id"; 65];
        assert_eq!(validate(&[spec(Method::Get, "/:id", &bindings)]).unwrap_err(),
            RouteError::Budget);
    }
}
