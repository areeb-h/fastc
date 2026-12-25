//! The API a program serves, as the compiler knows it (ADR 0062 section
//! 4): each route's method, path, parameters, body, responses, schemas
//! and security, built from route tables it can follow. Values, not
//! JSON: `openapi.rs` writes them as a version of OpenAPI.
use super::*;
use crate::args::Args;
use crate::builtins::{Known, KnownType};
use crate::generic::subst;
use crate::openapi::OpenApiVersion;
use crate::route::{literal, Returns, Source};
use crate::route_clash::{lets_of, Entry, Tables};
use crate::visit::{by_mut, by_ref};

/// The routes of one table, with the schemas their operations name.
#[derive(Clone, Debug, PartialEq)]
pub struct Api {
    pub routes: Vec<ApiRoute>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApiRoute {
    pub method: String,
    pub segments: Vec<String>,
    /// The schemes a request must carry, from `through(…)`: `bearer`,
    /// `cookie.session`, `header.x-api-key`.
    pub security: Vec<String>,
    /// Behind an `allow` rule, which answers 403.
    pub ruled: bool,
    pub operation: Operation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub id: String,
    pub params: Vec<Param>,
    /// The body's media type and schema.
    pub body: Option<(String, Schema)>,
    pub responses: Vec<Reply>,
    /// The records and sum types the operation names, in the order first
    /// met, each with its schema.
    pub schemas: Vec<(String, Schema)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    /// `path`, `query`, `header` or `cookie`.
    pub place: &'static str,
    pub required: bool,
    pub schema: Schema,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// A status, or `default`.
    pub code: String,
    pub description: String,
    /// The media type, and its schema when there's one to give.
    pub content: Option<(String, Option<Schema>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Schema {
    /// Any value: a type with no schema.
    Any,
    Integer(Option<(i128, i128)>),
    Number,
    /// An exact decimal (ADR 0086): the range its digits give.
    Decimal { digits: usize, scale: usize },
    Boolean,
    String,
    /// A string matching the pattern.
    Pattern(String),
    /// Bytes, written as base64 text.
    Base64,
    /// Bytes as a body of their own.
    Binary,
    Array(Box<Schema>),
    Tuple(Vec<Schema>),
    Nullable(Box<Schema>),
    Map(Box<Schema>),
    /// The schema of this name in the components.
    Ref(String),
    Object { props: Vec<Prop>, required: Vec<String>, closed: bool },
    OneOf(Vec<Schema>),
    Const(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub key: String,
    pub schema: Schema,
    /// The rule deciding who sees the field (ADR 0061).
    pub visible: Option<String>,
    /// The rule deciding who may set it.
    pub writable: Option<String>,
}

impl Reply {
    fn problem(code: &str, description: &str) -> Reply {
        Reply { code: code.into(), description: description.into(), content: Some(("application/problem+json".into(), None)) }
    }
}

impl Checker<'_> {
    /// What OpenAPI says about the route handled by `h`, written where the
    /// route is checked (ADR 0060 section 8).
    pub(crate) fn operation(&self, h: usize, hname: &str, sources: &[Source], returns: &Returns) -> Operation {
        let params = &self.sigs[h].params;
        let mut schemas = Vec::new();
        let mut out = Vec::new();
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
                Source::Header(header) => (header.clone(), "header", Schema::String),
                Source::Cookie => (pname.clone(), "cookie", Schema::String),
                Source::Bearer => ("Authorization".to_string(), "header", Schema::Pattern("^Bearer ".into())),
                Source::Body => {
                    refuses_fields = self.sets_by_rule(pty);
                    body = Some(("application/json".to_string(), self.schema(pty, &mut schemas)));
                    continue;
                }
                Source::RawBody if *pty == Ty::Str => {
                    body = Some(("text/plain".to_string(), Schema::String));
                    continue;
                }
                Source::RawBody => {
                    body = Some(("application/octet-stream".to_string(), Schema::Binary));
                    continue;
                }
                Source::State | Source::Raw => continue,
            };
            // A path parameter that doesn't fit is 404; the others are 400.
            checked |= place != "path" && (!optional || place == "query");
            out.push(Param { name, place, required: place == "path" || !optional, schema });
        }
        let mut responses = vec![match returns {
            Returns::Data => {
                let schema = self.schema(&self.sigs[h].ret, &mut schemas);
                Reply { code: "200".into(), description: "OK".into(), content: Some(("application/json".into(), Some(schema))) }
            }
            Returns::Nothing => Reply { code: "204".into(), description: "No Content".into(), content: None },
            Returns::Response | Returns::Itself => Reply { code: "default".into(), description: "The handler's response".into(), content: None },
        }];
        if let Some((kind, _)) = &body {
            checked |= kind != "application/octet-stream";
            if kind == "application/json" {
                responses.push(Reply::problem("415", "Unsupported Media Type"));
            }
        }
        if checked {
            responses.insert(responses.len().min(1), Reply::problem("400", "Bad Request"));
        }
        let auth = self.known_ty(KnownType::AuthError);
        if self.sigs[h].errs.iter().flatten().any(|e| Some(e) == auth.as_ref()) {
            responses.extend([Reply::problem("401", "Unauthorized"), Reply::problem("403", "Forbidden")]);
        } else if refuses_fields {
            responses.push(Reply::problem("403", "Forbidden"));
        }
        Operation { id: hname.replace('.', "_"), params: out, body, responses, schemas }
    }

    /// The schema of `t`, adding a record's or sum type's to `schemas`
    /// under its name and referring to it.
    fn schema(&self, t: &Ty, schemas: &mut Vec<(String, Schema)>) -> Schema {
        match t {
            Ty::Int => Schema::Integer(None),
            Ty::Fixed(f) => {
                let bits = f.bits();
                let range = if f.signed() { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
                Schema::Integer(Some(range))
            }
            Ty::Float => Schema::Number,
            Ty::Decimal(d) => Schema::Decimal { digits: d.digits as usize, scale: d.scale as usize },
            Ty::Bool => Schema::Boolean,
            Ty::Str => Schema::String,
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => Schema::Base64,
            Ty::Array(x) => Schema::Array(Box::new(self.schema(x, schemas))),
            Ty::Opt(x) => Schema::Nullable(Box::new(self.schema(x, schemas))),
            Ty::Map(_, x) => Schema::Map(Box::new(self.schema(x, schemas))),
            Ty::Tuple(ts) => Schema::Tuple(ts.iter().map(|x| self.schema(x, schemas)).collect()),
            // A `Uuid` is a string of its canonical text (ADR 0100).
            Ty::Record(r) if self.types[r.id].show.is_some() =>
                Schema::Pattern("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$".into()),
            Ty::Record(r) | Ty::Sum(r) => {
                let name: String = t.name().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let name = name.trim_end_matches('_').to_string();
                if !schemas.iter().any(|(n, _)| *n == name) {
                    schemas.push((name.clone(), Schema::Any));
                    let s = self.type_schema(r, matches!(t, Ty::Sum(_)), schemas);
                    if let Some(entry) = schemas.iter_mut().find(|(n, _)| *n == name) {
                        entry.1 = s;
                    }
                }
                Schema::Ref(name)
            }
            _ => Schema::Any,
        }
    }

    /// A record's object, or a sum type's choice of its variants: each an
    /// object with its `"type"`, or the variant's name alone.
    fn type_schema(&self, r: &TyRef, sum: bool, schemas: &mut Vec<(String, Schema)>) -> Schema {
        let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
        let shape = self.json_shapes.get(&r.id);
        let variants = self.types[r.id].variants.clone();
        let objects: Vec<Schema> = variants.iter().enumerate().map(|(tag, v)| {
            if sum && v.fields.is_empty() {
                return Schema::Const(v.name.clone());
            }
            let mut props = Vec::new();
            let mut required = Vec::new();
            if sum {
                props.push(Prop { key: "type".into(), schema: Schema::Const(v.name.clone()), visible: None, writable: None });
                required.push("type".to_string());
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
                let visible = shape.and_then(|s| s.visible[tag][i].as_ref()).map(|rule| rule.name.clone());
                let writable = shape.and_then(|s| s.writable[tag][i].as_ref()).map(|rule| rule.name.clone());
                if !matches!(fty, Ty::Opt(_)) && !self.field_defaults.contains_key(&(r.id, tag, i)) && visible.is_none() {
                    required.push(key.clone());
                }
                props.push(Prop { key, schema: self.schema(&fty, schemas), visible, writable });
            }
            Schema::Object { props, required, closed: shape.is_some_and(|s| s.deny_unknown) }
        }).collect();
        if sum { Schema::OneOf(objects) } else { objects.into_iter().next().unwrap_or(Schema::Any) }
    }
}

/// A document `openapi(…)` asks for: the table, where it's asked for,
/// and the title and version to give it.
pub(crate) struct Wanted {
    site: FnSite,
    func: usize,
    table: HExpr,
    title: String,
    version: String,
}

const UNFOLLOWED: &str = "build it from route calls, `mount`, `through`, `allow`, `flatten`, `same_origin`, `cors` and functions returning a table, given one or not: one filtered or built in a loop is known only when the program runs";

impl Checker<'_> {
    /// `openapi(routes, title:, version:)`: the routes checked here, the
    /// document written once every table is known.
    pub(crate) fn openapi_call(&mut self, cx: &mut FnCx, recv: Option<HExpr>, given: &Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let mut positional = given.positional.iter();
        let table = match recv {
            Some(r) => r,
            None => match positional.next() {
                Some(e) => self.expr(cx, e, None),
                None => {
                    self.err(span, "`openapi` takes the routes to describe", "like `openapi(app(), title: \"Tasks\")`");
                    return err;
                }
            },
        };
        if table.ty != Ty::Error && !self.is_table(&table.ty) {
            self.err(span, format!("`openapi` describes a route table, not {}", table.ty.name()), "pass the routes `serve` gets");
            return err;
        }
        let mut text = [("title", "API".to_string()), ("version", "0.1.0".to_string())];
        let named = given.named.iter().map(|n| (Some(n.label), n.value, n.span));
        for (i, (label, value, at)) in positional.map(|e| (None, *e, e.span)).chain(named).enumerate() {
            let Some(slot) = text.iter_mut().enumerate().find(|(j, (l, _))| label.map_or(*j == i, |label| label == *l)).map(|(_, s)| s) else {
                self.err(at, "`openapi` takes the routes, `title:` and `version:`", "");
                return err;
            };
            match literal(value) {
                Some(t) => slot.1 = t,
                None => {
                    let which = slot.0;
                    self.expr(cx, value, Some(&Ty::Str));
                    self.err(at, format!("`{which}` is written into the document when compiled, so it's a string written out"), format!("like `{which}: \"Tasks\"`"));
                    return err;
                }
            }
        }
        let [(_, title), (_, version)] = text;
        let site = FnSite { span, module: self.current_module };
        self.api_docs.push(Wanted { site, func: cx.index, table, title, version });
        (HExprKind::ApiDoc(self.api_docs.len() - 1), Ty::Str)
    }

    /// Writes the documents `openapi(…)` asked for into the program, and
    /// returns the API of each table passed to `serve`.
    pub(crate) fn write_api(&mut self, fns: &mut [HFn]) -> Vec<Result<Api, String>> {
        let mut known = Tables::new();
        let total = std::cell::Cell::new(0);
        let wanted = std::mem::take(&mut self.api_docs);
        let docs: Vec<Option<String>> = wanted.iter().map(|w| {
            let entries = self.table_of(fns, &lets_of(&fns[w.func].body), &w.table, &mut known, &total)?;
            Some(crate::openapi::write(&self.api_of(&entries), OpenApiVersion::ALL[0], &w.title, &w.version))
        }).collect();
        for (w, doc) in wanted.iter().zip(&docs) {
            if doc.is_none() {
                let module = std::mem::replace(&mut self.current_module, w.site.module);
                self.err(w.site.span, "`openapi` can't follow these routes when compiling", UNFOLLOWED);
                self.current_module = module;
            }
        }
        for f in fns.iter_mut() {
            by_mut::walk_block(&mut f.body, &mut |node| {
                if let by_mut::NodeMut::Expr(e) = node {
                    if let HExprKind::ApiDoc(k) = e.kind {
                        e.kind = HExprKind::Str(docs[k].clone().unwrap_or_default().into());
                    }
                }
            });
        }
        let mut served = Vec::new();
        for f in fns.iter() {
            let mut tables = Vec::new();
            by_ref::walk_block(&f.body, &mut |node| {
                if let by_ref::Node::Expr(HExpr { kind: HExprKind::Call(idx, args), .. }) = node {
                    if self.is_known(self.callee(*idx), Known::Serve) {
                        tables.extend(args.first().cloned());
                    }
                }
            });
            for t in tables {
                served.push(match self.table_of(fns, &lets_of(&f.body), &t, &mut known, &total) {
                    Some(entries) => Ok(self.api_of(&entries)),
                    None => Err(format!("the routes `{}` passes to `serve` can't be followed when compiling: {UNFOLLOWED}", f.name)),
                });
            }
        }
        served
    }

    /// The API of a table: its routes with checked handlers, `files`'
    /// left out.
    fn api_of(&self, entries: &[Entry]) -> Api {
        let routes = entries.iter().filter_map(|e| {
            let op = self.operations.get(&(e.site.module, e.site.span.start, e.site.span.end))?;
            Some(ApiRoute { method: e.method.clone(), segments: e.segments.clone(), security: e.security.clone(), ruled: e.ruled, operation: op.clone() })
        }).collect();
        Api { routes }
    }
}
