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
    /// Each variant's fields' rules, `visible:` (ADR 0061 section 4).
    pub visible: Vec<Vec<Option<Rule>>>,
    /// Each variant's fields' rules, `writable:` (ADR 0061 section 5).
    pub writable: Vec<Vec<Option<Rule>>>,
    /// `check: f`, called on each decoded value, refusing it with the
    /// reason it gives (ADR 0062 section 1).
    pub check: Option<usize>,
    /// What `check` gives: `str?`, or std.json's `Refusal?`, which names
    /// the field it refuses.
    pub check_gives: Option<Ty>,
}

/// A function deciding whether a viewer is sent a field, or may set it.
#[derive(Clone, Debug)]
pub(crate) struct Rule {
    pub func: usize,
    pub name: String,
    /// It takes the value too, after the viewer: `fn(Viewer, UserView)`.
    pub with_value: bool,
    pub viewer: Ty,
}

const OPTIONS: &str = "`case: camel`, `omit_none`, `deny_unknown`, `skip: [field]`, `rename: [field: \"key\"]`, `visible: [field: rule]`, `writable: [field: rule]` and `check: f`";

impl Checker<'_> {
    /// Type `id`'s shape from declaration `t` in `module`, after its fields'
    /// defaults are known. Types without a clause have none.
    pub(crate) fn json_shape(&mut self, id: usize, t: &ast::TypeDecl, module: usize, lookup: &dyn Fn(usize, &str) -> Option<usize>) {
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
        let mut visible: Vec<(String, Span, String, Span)> = Vec::new();
        let mut writable: Vec<(String, Span, String, Span)> = Vec::new();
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
                ("check", ast::JsonValue::Word(w, span)) => {
                    shape.check = self.json_check(id, t, module, w, *span, lookup);
                    shape.check_gives = shape.check.map(|f| self.sigs[f].ret.clone());
                }
                ("skip", ast::JsonValue::Names(names)) => skip.extend(names.iter().cloned()),
                ("rename", ast::JsonValue::Renames(pairs)) => rename.extend(pairs.iter().cloned()),
                ("visible", ast::JsonValue::Rules(rules)) => visible.extend(rules.iter().cloned()),
                ("writable", ast::JsonValue::Rules(rules)) => writable.extend(rules.iter().cloned()),
                ("omit_none" | "deny_unknown", _) => self.err(o.span, format!("`{}` takes no value", o.name), format!("write `{}` alone", o.name)),
                ("case", _) => self.err(o.span, "`case` takes a word", "like `case: camel`"),
                ("check", _) => self.err(o.span, "`check` takes the function checking a decoded value", "like `check: valid`"),
                ("skip", _) => self.err(o.span, "`skip` takes field names", "like `skip: [password_hash]`"),
                ("rename", _) => self.err(o.span, "`rename` takes fields and their keys", "like `rename: [title: \"name\"]`"),
                ("visible", _) => self.err(o.span, "`visible` takes fields and the functions deciding who sees them", "like `visible: [email: owner_or_admin]`"),
                ("writable", _) => self.err(o.span, "`writable` takes fields and the functions deciding who sets them", "like `writable: [role: admin]`"),
                _ => self.err(o.span, format!("`{}` isn't a JSON option", o.name), format!("the options are {OPTIONS}")),
            }
        }
        let has = |name: &str| variants.iter().flatten().any(|(n, _)| n == name);
        for (name, span) in skip.iter().map(|(n, s)| (n, *s)).chain(rename.iter().map(|(n, s, _)| (n, *s))).chain(visible.iter().chain(&writable).map(|(n, s, _, _)| (n, *s))) {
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
        let shown = self.field_rules(Kind::Visible, id, t, module, &visible, &skip, &[], lookup);
        let set = self.field_rules(Kind::Writable, id, t, module, &writable, &skip, &shown, lookup);
        let per_field = |rules: &[(String, Rule)]| -> Vec<Vec<Option<Rule>>> {
            variants.iter().map(|fields| fields.iter().map(|(n, _)| rules.iter().find(|(f, _)| f == n).map(|(_, r)| r.clone())).collect()).collect()
        };
        shape.visible = per_field(&shown);
        shape.writable = per_field(&set);
        self.json_shapes.insert(id, shape);
        self.current_module = saved;
    }
}

impl Checker<'_> {
    /// `check: name`: a function of the type's module taking one and
    /// giving the reason it's refused, or `none`: a `str`, or std.json's
    /// `Refusal`, which names the field.
    fn json_check(&mut self, id: usize, t: &ast::TypeDecl, module: usize, name: &str, span: Span, lookup: &dyn Fn(usize, &str) -> Option<usize>) -> Option<usize> {
        let shape = format!("write `fn {name}(value: {}) -> str?`, giving the reason a decoded one is refused, or `-> json.Refusal?` to name the field it refuses", t.name);
        if !t.generics.is_empty() || matches!(t.body, ast::TypeBody::Sum(_)) {
            self.err(span, "`check` is for records without type parameters", "check the fields' own types instead");
            return None;
        }
        let Some(func) = lookup(module, name).filter(|f| !self.overloads.contains_key(f) && self.sigs[*f].generics.is_empty()) else {
            self.err(span, format!("`{name}` isn't a function here"), shape);
            return None;
        };
        let sig = &self.sigs[func];
        let takes = matches!(sig.params.as_slice(), [(_, Ty::Record(r))] if r.id == id);
        let refusal = matches!(&sig.ret, Ty::Opt(r) if self.is_known_type(r, crate::builtins::KnownType::Refusal));
        if !takes || (sig.ret != Ty::Opt(Box::new(Ty::Str)) && !refusal) || sig.errs.is_some() {
            self.err(span, format!("`{name}` doesn't check a decoded {}", t.name), shape);
            return None;
        }
        Some(func)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Visible,
    Writable,
}

impl Checker<'_> {
    /// The functions `visible:` or `writable:` names, each checked to take
    /// the viewer, or for `visible:` the viewer and the value, and give a
    /// `bool`, every one of the type's rules, `earlier` too, the same viewer.
    #[allow(clippy::too_many_arguments)]
    fn field_rules(&mut self, kind: Kind, id: usize, t: &ast::TypeDecl, module: usize, listed: &[(String, Span, String, Span)], skip: &[(String, Span)],
        earlier: &[(String, Rule)], lookup: &dyn Fn(usize, &str) -> Option<usize>) -> Vec<(String, Rule)> {
        let (option, verb) = if kind == Kind::Visible { ("visible", "sent") } else { ("writable", "read") };
        let mut rules: Vec<(String, Rule)> = Vec::new();
        for (field, fspan, name, span) in listed {
            if skip.iter().any(|(n, _)| n == field) {
                self.err(*fspan, format!("`{field}` is skipped, so it's never {verb}"), format!("drop it from `{option}:` or from `skip:`"));
                continue;
            }
            if rules.iter().any(|(f, _)| f == field) {
                self.err(*fspan, format!("`{field}` has two rules"), "give it one function, which may check both");
                continue;
            }
            let shapes = if kind == Kind::Visible { format!("`fn {name}(viewer: Viewer) -> bool`, or `fn {name}(viewer: Viewer, value: {}) -> bool`", t.name) } else { format!("`fn {name}(viewer: Viewer) -> bool`") };
            let Some(func) = lookup(module, name).filter(|f| !self.overloads.contains_key(f) && self.sigs[*f].generics.is_empty()) else {
                self.err(*span, format!("`{name}` isn't a function here"), format!("write {shapes}"));
                continue;
            };
            let params = self.sigs[func].params.clone();
            let own = |ty: &Ty| matches!(ty, Ty::Record(r) | Ty::Sum(r) if r.id == id);
            let shaped = self.sigs[func].ret == Ty::Bool && self.sigs[func].errs.is_none() && match params.as_slice() {
                [_] => true,
                [_, (_, value)] => kind == Kind::Visible && own(value),
                _ => false,
            };
            if !shaped {
                let (does, takes) = if kind == Kind::Visible {
                    ("sees", format!("the viewer, or the viewer and the {},", t.name))
                } else {
                    ("sets", "the viewer".to_string())
                };
                self.err(*span, format!("`{name}` can't decide who {does} `{field}`"), format!("a rule takes {takes} and returns a `bool`"));
                continue;
            }
            let viewer = params[0].1.clone();
            if let Some((other, r)) = earlier.iter().chain(&rules).find(|(_, r)| r.viewer != viewer) {
                self.err(*span, format!("`{name}` takes {}, and `{other}`'s rule `{}` takes {}", viewer.name(), r.name, r.viewer.name()),
                    "every rule of a type takes the same viewer");
                continue;
            }
            rules.push((field.clone(), Rule { func, name: name.clone(), with_value: params.len() == 2, viewer }));
        }
        rules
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
