//! OpenAPI written from the compiler's model of an API (`api.rs`), one
//! writer per version (ADR 0062 section 5). Adding a version adds a
//! variant, its writer and a golden.
use crate::api::{Api, Operation, Reply, Schema};

/// The OpenAPI versions fastc writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenApiVersion {
    V3_1,
}

impl OpenApiVersion {
    /// Every version, the default first.
    pub const ALL: [OpenApiVersion; 1] = [OpenApiVersion::V3_1];

    /// `3.1` or `3.1.0`.
    pub fn parse(text: &str) -> Option<OpenApiVersion> {
        OpenApiVersion::ALL.into_iter().find(|v| text == v.name() || text == v.full())
    }

    pub fn name(self) -> &'static str {
        match self {
            OpenApiVersion::V3_1 => "3.1",
        }
    }

    /// What the document's `openapi` field says.
    pub fn full(self) -> &'static str {
        match self {
            OpenApiVersion::V3_1 => "3.1.0",
        }
    }
}

/// The document describing `api`.
pub fn write(api: &Api, version: OpenApiVersion, title: &str, api_version: &str) -> String {
    match version {
        OpenApiVersion::V3_1 => write_3_1(api, title, api_version),
    }
}

fn write_3_1(api: &Api, title: &str, api_version: &str) -> String {
    let mut paths: Vec<(String, Vec<String>)> = Vec::new();
    let mut schemas: Vec<(&str, &Schema)> = Vec::new();
    let mut schemes: Vec<&str> = Vec::new();
    for route in &api.routes {
        for s in &route.security {
            if !schemes.contains(&s.as_str()) {
                schemes.push(s);
            }
        }
        let path = format!("/{}", route.segments.join("/"));
        // OpenAPI 3.1 has no `query` operation: it's an extension there.
        let method = if route.method == "QUERY" { "x-query".to_string() } else { route.method.to_lowercase() };
        let op = format!("{}:{}", quote(&method), operation(&route.operation, &route.security, route.ruled));
        match paths.iter_mut().find(|(p, _)| *p == path) {
            Some((_, ops)) => ops.push(op),
            None => paths.push((path, vec![op])),
        }
        for (name, schema) in &route.operation.schemas {
            if !schemas.iter().any(|(n, _)| n == name) {
                schemas.push((name, schema));
            }
        }
    }
    let paths: Vec<String> = paths.iter().map(|(p, ops)| format!("{}:{{{}}}", quote(p), ops.join(","))).collect();
    let defs: Vec<String> = schemas.iter().map(|(n, s)| format!("{}:{}", quote(n), schema(s))).collect();
    let security = if schemes.is_empty() {
        String::new()
    } else {
        let docs: Vec<String> = schemes.iter().map(|s| format!("{}:{}", quote(s), scheme(s))).collect();
        format!(r#","securitySchemes":{{{}}}"#, docs.join(","))
    };
    format!(
        r#"{{"openapi":"3.1.0","info":{{"title":{},"version":{}}},"paths":{{{}}},"components":{{"schemas":{{{}}}{security}}}}}"#,
        quote(title), quote(api_version), paths.join(","), defs.join(",")
    )
}

/// An operation object. One that needs `security` lists its schemes,
/// and the 401 and 403 a request without them gets; one behind an
/// `allow` rule (`ruled`) lists the 403.
fn operation(op: &Operation, security: &[String], ruled: bool) -> String {
    let mut out = format!(r#"{{"operationId":{}"#, quote(&op.id));
    if !op.params.is_empty() {
        let params: Vec<String> = op.params.iter().map(|p| {
            format!(r#"{{"name":{},"in":"{}","required":{},"schema":{}}}"#, quote(&p.name), p.place, p.required, schema(&p.schema))
        }).collect();
        out.push_str(&format!(r#","parameters":[{}]"#, params.join(",")));
    }
    if let Some((kind, s)) = &op.body {
        out.push_str(&format!(r#","requestBody":{{"required":true,"content":{{{}:{{"schema":{}}}}}}}"#, quote(kind), schema(s)));
    }
    let has = |code: &str| op.responses.iter().any(|r| r.code == code);
    let problem = |code: &str, description: &str| Reply {
        code: code.into(), description: description.into(), content: Some(("application/problem+json".into(), None)),
    };
    let mut responses: Vec<Reply> = Vec::new();
    if !security.is_empty() && !has("401") {
        responses.push(problem("401", "Unauthorized"));
    }
    if (ruled || !security.is_empty() && !has("401")) && !has("403") {
        responses.push(problem("403", "Forbidden"));
    }
    responses.extend(op.responses.iter().cloned());
    let replies: Vec<String> = responses.iter().map(reply).collect();
    out.push_str(&format!(r#","responses":{{{}}}"#, replies.join(",")));
    if !security.is_empty() {
        let needed: Vec<String> = security.iter().map(|s| format!("{}:[]", quote(s))).collect();
        out.push_str(&format!(r#","security":[{{{}}}]"#, needed.join(",")));
    }
    out.push('}');
    out
}

fn reply(r: &Reply) -> String {
    let content = match &r.content {
        None => String::new(),
        Some((kind, None)) => format!(r#","content":{{{}:{{}}}}"#, quote(kind)),
        Some((kind, Some(s))) => format!(r#","content":{{{}:{{"schema":{}}}}}"#, quote(kind), schema(s)),
    };
    format!(r#"{}:{{"description":{}{content}}}"#, quote(&r.code), quote(&r.description))
}

/// `bearer`, `cookie.session` or `header.x-api-key` as a security scheme.
fn scheme(s: &str) -> String {
    match s.split_once('.') {
        None => r#"{"type":"http","scheme":"bearer"}"#.to_string(),
        Some((place, name)) => format!(r#"{{"type":"apiKey","in":{},"name":{}}}"#, quote(place), quote(name)),
    }
}

/// A JSON Schema, in OpenAPI 3.1's dialect (JSON Schema 2020-12).
fn schema(s: &Schema) -> String {
    format!("{{{}}}", members(s))
}

/// A schema's members, without the braces around them.
fn members(s: &Schema) -> String {
    match s {
        Schema::Any => String::new(),
        Schema::Integer(None) => r#""type":"integer""#.into(),
        Schema::Integer(Some((lo, hi))) => format!(r#""type":"integer","minimum":{lo},"maximum":{hi}"#),
        Schema::Number => r#""type":"number""#.into(),
        // No `multipleOf`: validators compute it in floats, and refuse
        // numbers such as 0.07 that are exact here.
        Schema::Decimal { digits, scale } => {
            let whole = if digits == scale { "0".to_string() } else { "9".repeat(digits - scale) };
            let most = if *scale == 0 { whole } else { format!("{whole}.{}", "9".repeat(*scale)) };
            format!(r#""type":"number","minimum":-{most},"maximum":{most}"#)
        }
        Schema::Boolean => r#""type":"boolean""#.into(),
        Schema::String => r#""type":"string""#.into(),
        Schema::Pattern(p) => format!(r#""type":"string","pattern":{}"#, quote(p)),
        Schema::Base64 => r#""type":"string","contentEncoding":"base64""#.into(),
        Schema::Binary => r#""type":"string","format":"binary""#.into(),
        Schema::Array(x) => format!(r#""type":"array","items":{}"#, schema(x)),
        Schema::Nullable(x) => format!(r#""anyOf":[{},{{"type":"null"}}]"#, schema(x)),
        Schema::Map(x) => format!(r#""type":"object","additionalProperties":{}"#, schema(x)),
        Schema::Tuple(xs) => {
            let items: Vec<String> = xs.iter().map(schema).collect();
            format!(r#""type":"array","prefixItems":[{}],"minItems":{n},"maxItems":{n}"#, items.join(","), n = xs.len())
        }
        Schema::Ref(name) => format!(r##""$ref":"#/components/schemas/{name}""##),
        Schema::Object { props, required, closed } => {
            let props: Vec<String> = props.iter().map(|p| {
                let mut parts = Vec::new();
                if let Some(rule) = &p.writable {
                    parts.push(format!(r#""x-writable":{}"#, quote(rule)));
                }
                if let Some(rule) = &p.visible {
                    parts.push(format!(r#""x-visible":{}"#, quote(rule)));
                }
                let inner = members(&p.schema);
                if !inner.is_empty() {
                    parts.push(inner);
                }
                format!("{}:{{{}}}", quote(&p.key), parts.join(","))
            }).collect();
            let required: Vec<String> = required.iter().map(|k| quote(k)).collect();
            let closed = if *closed { r#","additionalProperties":false"# } else { "" };
            format!(r#""type":"object","properties":{{{}}},"required":[{}]{closed}"#, props.join(","), required.join(","))
        }
        Schema::OneOf(xs) => {
            let items: Vec<String> = xs.iter().map(schema).collect();
            format!(r#""oneOf":[{}]"#, items.join(","))
        }
        Schema::Const(c) => format!(r#""const":{}"#, quote(c)),
    }
}

/// `s` as a JSON string.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::OpenApiVersion;

    /// `capabilities-v1.json` lists the versions there are writers for,
    /// the default first, and every file it names exists.
    #[test]
    fn capabilities_list_the_writers_and_real_files() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let caps = std::fs::read_to_string(format!("{root}/docs/capabilities-v1.json")).unwrap();
        let versions: Vec<String> = OpenApiVersion::ALL.iter().map(|v| format!("\"{}\"", v.full())).collect();
        let openapi = format!(r#""openapi": {{ "version": {}, "versions": [{}]"#, versions[0], versions.join(", "));
        assert!(caps.contains(&openapi), "{openapi}");
        let formats = &caps[caps.find("\"formats\"").unwrap()..];
        let formats = &formats[..formats.find("\n  },").unwrap()];
        let mut named = 0;
        for line in formats.lines() {
            let Some(files) = line.split("\"files\": [").nth(1) else { continue };
            for file in files.split(']').next().unwrap().split(", ") {
                let file = file.trim_matches('"');
                assert!(std::path::Path::new(&format!("{root}/{file}")).is_file(), "{file}");
                named += 1;
            }
        }
        assert!(named >= 6);
    }
}
