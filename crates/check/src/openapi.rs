//! What OpenAPI says about a route (ADR 0060, section 8), written where
//! the route is checked: its operation object, and the schemas of the
//! types it takes and sends, with their `json(…)` options. std.http's
//! `openapi` puts them under the paths the table serves them at.
use super::*;
use crate::builtins::KnownType;
use crate::generic::subst;
use crate::route::{Returns, Source};

/// A route's operation object, and the schemas it refers to: one per
/// line, the name and the schema separated by a tab.
pub(crate) struct Operation {
    pub doc: String,
    pub schemas: String,
}

impl Checker<'_> {
    pub(crate) fn operation(&self, h: usize, hname: &str, sources: &[Source], returns: &Returns) -> Operation {
        let params = &self.sigs[h].params;
        let mut schemas: Vec<(String, String)> = Vec::new();
        let mut parameters = Vec::new();
        let mut body = None;
        let mut checked = false;
        let mut refuses_fields = false;
        for (j, source) in sources.iter().enumerate() {
            let (pname, pty) = &params[j];
            let optional = matches!(pty, Ty::Opt(_) | Ty::Array(_)) || self.param_defaults.contains_key(&(h, j));
            let inner = match pty { Ty::Opt(t) => &**t, t => t };
            let (name, place, schema) = match source {
                Source::Path(_) => (pname.clone(), "path", self.schema(pty, &mut schemas)),
                Source::Query => (pname.clone(), "query", self.schema(inner, &mut schemas)),
                Source::Header(header) => (header.clone(), "header", r#"{"type":"string"}"#.to_string()),
                Source::Cookie => (pname.clone(), "cookie", r#"{"type":"string"}"#.to_string()),
                Source::Bearer => ("Authorization".to_string(), "header", r#"{"type":"string","pattern":"^Bearer "}"#.to_string()),
                Source::Body => {
                    refuses_fields = self.sets_by_rule(pty);
                    body = Some(("application/json", self.schema(pty, &mut schemas)));
                    continue;
                }
                Source::RawBody if *pty == Ty::Str => {
                    body = Some(("text/plain", r#"{"type":"string"}"#.to_string()));
                    continue;
                }
                Source::RawBody => {
                    body = Some(("application/octet-stream", r#"{"type":"string","format":"binary"}"#.to_string()));
                    continue;
                }
                Source::State | Source::Raw => continue,
            };
            // A path parameter that doesn't fit is 404; the others are 400.
            checked |= place != "path" && (!optional || place == "query");
            let required = place == "path" || !optional;
            parameters.push(format!(r#"{{"name":{},"in":"{place}","required":{required},"schema":{schema}}}"#, quote(&name)));
        }
        let mut doc = format!(r#"{{"operationId":{}"#, quote(&hname.replace('.', "_")));
        if !parameters.is_empty() {
            doc.push_str(&format!(r#","parameters":[{}]"#, parameters.join(",")));
        }
        let mut responses = vec![match returns {
            Returns::Data => format!(r#""200":{{"description":"OK","content":{{"application/json":{{"schema":{}}}}}}}"#, self.schema(&self.sigs[h].ret, &mut schemas)),
            Returns::Nothing => r#""204":{"description":"No Content"}"#.to_string(),
            Returns::Response | Returns::Itself => r#""default":{"description":"The handler's response"}"#.to_string(),
        }];
        let problem = |code: &str, why: &str| format!(r#""{code}":{{"description":"{why}","content":{{"application/problem+json":{{}}}}}}"#);
        if let Some((kind, schema)) = body {
            doc.push_str(&format!(r#","requestBody":{{"required":true,"content":{{"{kind}":{{"schema":{schema}}}}}}}"#));
            checked |= kind != "application/octet-stream";
            if kind == "application/json" {
                responses.push(problem("415", "Unsupported Media Type"));
            }
        }
        if checked {
            responses.insert(responses.len().min(1), problem("400", "Bad Request"));
        }
        let auth = self.known_ty(KnownType::AuthError);
        if self.sigs[h].errs.iter().flatten().any(|e| Some(e) == auth.as_ref()) {
            responses.extend([problem("401", "Unauthorized"), problem("403", "Forbidden")]);
        } else if refuses_fields {
            responses.push(problem("403", "Forbidden"));
        }
        doc.push_str(&format!(r#","responses":{{{}}}}}"#, responses.join(",")));
        let schemas = schemas.into_iter().map(|(n, s)| format!("{n}\t{s}")).collect::<Vec<_>>().join("\n");
        Operation { doc, schemas }
    }

    /// The JSON Schema of `t`, adding a record's or sum type's to
    /// `schemas` under its name and referring to it.
    fn schema(&self, t: &Ty, schemas: &mut Vec<(String, String)>) -> String {
        match t {
            Ty::Int => r#"{"type":"integer"}"#.into(),
            Ty::Fixed(f) => {
                let bits = f.bits();
                let (lo, hi) = if f.signed() { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
                format!(r#"{{"type":"integer","minimum":{lo},"maximum":{hi}}}"#)
            }
            Ty::Float => r#"{"type":"number"}"#.into(),
            Ty::Bool => r#"{"type":"boolean"}"#.into(),
            Ty::Str => r#"{"type":"string"}"#.into(),
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => r#"{"type":"string","contentEncoding":"base64"}"#.into(),
            Ty::Array(x) => format!(r#"{{"type":"array","items":{}}}"#, self.schema(x, schemas)),
            Ty::Opt(x) => format!(r#"{{"anyOf":[{},{{"type":"null"}}]}}"#, self.schema(x, schemas)),
            Ty::Map(_, x) => format!(r#"{{"type":"object","additionalProperties":{}}}"#, self.schema(x, schemas)),
            Ty::Tuple(ts) => {
                let items: Vec<String> = ts.iter().map(|x| self.schema(x, schemas)).collect();
                format!(r#"{{"type":"array","prefixItems":[{}],"minItems":{n},"maxItems":{n}}}"#, items.join(","), n = ts.len())
            }
            Ty::Record(r) | Ty::Sum(r) => {
                let name: String = t.name().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let name = name.trim_end_matches('_').to_string();
                if !schemas.iter().any(|(n, _)| *n == name) {
                    schemas.push((name.clone(), String::new()));
                    let s = self.type_schema(r, matches!(t, Ty::Sum(_)), schemas);
                    if let Some(entry) = schemas.iter_mut().find(|(n, _)| *n == name) {
                        entry.1 = s;
                    }
                }
                format!(r##"{{"$ref":"#/components/schemas/{name}"}}"##)
            }
            _ => "{}".into(),
        }
    }

    /// A record's object, or a sum type's choice of its variants: each an
    /// object with its `"type"`, or the variant's name alone.
    fn type_schema(&self, r: &TyRef, sum: bool, schemas: &mut Vec<(String, String)>) -> String {
        let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
        let shape = self.json_shapes.get(&r.id);
        let variants = self.types[r.id].variants.clone();
        let objects: Vec<String> = variants.iter().enumerate().map(|(tag, v)| {
            if sum && v.fields.is_empty() {
                return format!(r#"{{"const":{}}}"#, quote(&v.name));
            }
            let mut props = Vec::new();
            let mut required = Vec::new();
            if sum {
                props.push(format!(r#""type":{{"const":{}}}"#, quote(&v.name)));
                required.push(quote("type"));
            }
            for (i, (fname, fty)) in v.fields.iter().enumerate() {
                let key = match shape {
                    Some(s) => match &s.keys[tag][i] {
                        Some(k) => k.clone(),
                        None => continue,
                    },
                    None => fname.clone(),
                };
                let fty = subst(fty, &binding);
                // A field with a rule is sent to some viewers only (ADR 0061).
                let rule = shape.and_then(|s| s.visible[tag][i].as_ref());
                if !matches!(fty, Ty::Opt(_)) && !self.field_defaults.contains_key(&(r.id, tag, i)) && rule.is_none() {
                    required.push(quote(&key));
                }
                let mut schema = self.schema(&fty, schemas);
                if let Some(rule) = rule {
                    schema = format!(r#"{{"x-visible":{},{}"#, quote(&rule.name), &schema[1..]);
                }
                // A field only some viewers may set: others get 403.
                if let Some(rule) = shape.and_then(|s| s.writable[tag][i].as_ref()) {
                    schema = format!(r#"{{"x-writable":{},{}"#, quote(&rule.name), &schema[1..]);
                }
                props.push(format!("{}:{}", quote(&key), schema));
            }
            let closed = if shape.is_some_and(|s| s.deny_unknown) { r#","additionalProperties":false"# } else { "" };
            format!(r#"{{"type":"object","properties":{{{}}},"required":[{}]{closed}}}"#, props.join(","), required.join(","))
        }).collect();
        if sum { format!(r#"{{"oneOf":[{}]}}"#, objects.join(",")) } else { objects.into_iter().next().unwrap_or_default() }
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
