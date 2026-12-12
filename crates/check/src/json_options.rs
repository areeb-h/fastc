//! A type's `json(…)` clause (ADR 0060): each field's key, or none when
//! skipped, and the type's options, checked where the type is declared.
use super::*;

/// What a type's clause decides, read by the generated conversions.
#[derive(Clone, Debug, Default)]
pub(crate) struct JsonShape {
    /// Each variant's fields' keys; `None` is a skipped field.
    pub keys: Vec<Vec<Option<String>>>,
    /// Optional fields that are `none` are left out, not `null`.
    pub omit_none: bool,
    /// Decoding refuses keys the type doesn't have.
    pub deny_unknown: bool,
}

const OPTIONS: &str = "`case: camel`, `omit_none`, `deny_unknown`, `skip: [field]` and `rename: [field: \"key\"]`";

impl Checker<'_> {
    /// Type `id`'s shape from declaration `t` in `module`, after its fields'
    /// defaults are known. Types without a clause have none.
    pub(crate) fn json_shape(&mut self, id: usize, t: &ast::TypeDecl, module: usize) {
        if t.json.is_empty() {
            return;
        }
        let saved = std::mem::replace(&mut self.current_module, module);
        let variants: Vec<Vec<(String, Span)>> = match &t.body {
            ast::TypeBody::Record(fields) => vec![fields.iter().map(|p| (p.name.clone(), p.span)).collect()],
            ast::TypeBody::Sum(vs) => vs.iter().map(|v| v.fields.iter().map(|p| (p.name.clone(), p.span)).collect()).collect(),
            ast::TypeBody::Interface(_) => Vec::new(),
        };
        let mut shape = JsonShape::default();
        let mut case = "snake".to_string();
        let mut skip: Vec<(String, Span)> = Vec::new();
        let mut rename: Vec<(String, Span, String)> = Vec::new();
        for o in &t.json {
            match (o.name.as_str(), &o.value) {
                ("omit_none", ast::JsonValue::None) => shape.omit_none = true,
                ("deny_unknown", ast::JsonValue::None) => shape.deny_unknown = true,
                ("case", ast::JsonValue::Word(w, span)) => {
                    if ["snake", "camel", "pascal", "kebab"].contains(&w.as_str()) {
                        case = w.clone();
                    } else {
                        self.err(*span, format!("`{w}` isn't a case"), "the cases are `snake`, `camel`, `pascal` and `kebab`");
                    }
                }
                ("skip", ast::JsonValue::Names(names)) => skip.extend(names.iter().cloned()),
                ("rename", ast::JsonValue::Renames(pairs)) => rename.extend(pairs.iter().cloned()),
                ("omit_none" | "deny_unknown", _) => self.err(o.span, format!("`{}` takes no value", o.name), format!("write `{}` alone", o.name)),
                ("case", _) => self.err(o.span, "`case` takes a word", "like `case: camel`"),
                ("skip", _) => self.err(o.span, "`skip` takes field names", "like `skip: [password_hash]`"),
                ("rename", _) => self.err(o.span, "`rename` takes fields and their keys", "like `rename: [title: \"name\"]`"),
                _ => self.err(o.span, format!("`{}` isn't a JSON option", o.name), format!("the options are {OPTIONS}")),
            }
        }
        let has = |name: &str| variants.iter().flatten().any(|(n, _)| n == name);
        for (name, span) in skip.iter().map(|(n, s)| (n, *s)).chain(rename.iter().map(|(n, s, _)| (n, *s))) {
            if !has(name) {
                self.err(span, format!("{} has no field `{name}`", t.name), format!("{} has {}", t.name, self.field_list(id, 0)));
            }
        }
        for (tag, fields) in variants.iter().enumerate() {
            let mut keys = Vec::new();
            for (fi, (name, span)) in fields.iter().enumerate() {
                if let Some((_, sspan)) = skip.iter().find(|(n, _)| n == name) {
                    if !self.field_defaults.contains_key(&(id, tag, fi)) {
                        self.err(*sspan, format!("`{name}` is skipped, so decoding needs its default"), format!("give it one: `{name}: … = …`"));
                    }
                    keys.push(None);
                    continue;
                }
                let key = rename.iter().find(|(n, _, _)| n == name).map(|(_, _, k)| k.clone()).unwrap_or_else(|| cased(name, &case));
                let sum_tag = matches!(t.body, ast::TypeBody::Sum(_)) && key == "type";
                if sum_tag || keys.iter().flatten().any(|k: &String| *k == key) {
                    let why = if sum_tag { "a variant's `\"type\"`".to_string() } else { "another field's key".to_string() };
                    self.err(*span, format!("`{name}`'s JSON key `{key}` is {why}"), "rename it: `rename: [field: \"key\"]`");
                }
                keys.push(Some(key));
            }
            shape.keys.push(keys);
        }
        self.json_shapes.insert(id, shape);
        self.current_module = saved;
    }
}

/// `created_at` in another case: `createdAt`, `CreatedAt` or `created-at`.
fn cased(name: &str, case: &str) -> String {
    let words: Vec<&str> = name.split('_').filter(|w| !w.is_empty()).collect();
    let capital = |w: &str| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    match case {
        "camel" => words.iter().enumerate().map(|(i, w)| if i == 0 { w.to_string() } else { capital(w) }).collect(),
        "pascal" => words.iter().map(|w| capital(w)).collect(),
        "kebab" => words.join("-"),
        _ => name.to_string(),
    }
}
