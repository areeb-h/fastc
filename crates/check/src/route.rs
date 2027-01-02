//! Routes checked where they're made (ADR 0057). `get("/tasks/{id}", show)`
//! is checked against `show`'s parameters and becomes a `Route` whose
//! adapter reads each parameter from the request and calls `show`. The
//! rest of routing is ordinary `std.http` code.

use super::*;
use crate::builtins::{Known, KnownType};
use crate::args::Args;

/// Where a handler's parameter comes from.
pub(crate) enum Source {
    State,
    Path(usize),
    Query,
    Header(String),
    Cookie,
    /// `token: Bearer`, from `Authorization: Bearer …`.
    Bearer,
    Raw,
    /// The JSON body, decoded as the parameter's type (section 2b).
    Body,
    /// The body as it came: `body: str` or `body: [byte]`.
    RawBody,
}

/// What a route's adapter is made from: the handler, its method, where
/// each parameter comes from and what it returns. A guard's adapter also
/// takes the route it passes to, `next`. `scheme` is what a 401 for an
/// `AuthError` asks for.
pub(crate) struct Handler<'a> {
    pub(crate) idx: usize,
    pub(crate) method: &'a str,
    pub(crate) sources: Vec<Source>,
    pub(crate) returns: Returns,
    pub(crate) next: Option<Ty>,
    pub(crate) scheme: String,
}

/// What a handler gives back: a `Response`, nothing (204), or a data
/// value (200 JSON); or, for a guard, the state its routes take.
#[derive(PartialEq)]
pub(crate) enum Returns {
    Response,
    Nothing,
    Data,
    Itself,
}

impl Checker<'_> {
    /// The method `get`, `post`, … stand for, when function `idx` is
    /// `std.http`'s.
    pub(crate) fn route_method(&self, idx: usize) -> Option<&'static str> {
        self.known_as(idx).and_then(crate::builtins::method)
    }

    /// `get(pattern, handler)`: the handler checked against the pattern,
    /// and the route made by `std.http`'s `route_value` or `route_unit`.
    pub(crate) fn route_call(&mut self, cx: &mut FnCx, idx: usize, method: &str, name: &str, given: &Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if self.is_known(idx, Known::Files) {
            return self.files_call(cx, given, span);
        }
        let [pat, handler] = given.positional.as_slice() else {
            self.err(span, format!("`{name}` takes a pattern and a handler"), format!("like `{name}(\"/tasks/{{id}}\", show)`"));
            return err;
        };
        if !given.named.is_empty() {
            self.err(span, format!("`{name}` takes its pattern and handler by position"), "");
            return err;
        }
        let Some((pattern, params)) = self.route_pattern(pat) else { return err };
        let Some((h, hname)) = self.route_handler(handler) else { return err };
        let Some(sources) = self.route_sources(h, &hname, method, &pattern, &params, handler.span) else { return err };
        let returns = match &self.sigs[h].ret.clone() {
            Ty::Unit => Returns::Nothing,
            t if self.is_known_type(t, KnownType::Response) => Returns::Response,
            t if self.missing_bounds(t, bound::ENCODE).is_none() => Returns::Data,
            t if self.gives_up(t, bound::ENCODE).is_some() => {
                self.err(handler.span, format!("`{hname}` returns {}, which isn't sent as JSON here", t.name()), self.missing_help(t, bound::ENCODE));
                return err;
            }
            t => {
                self.err(handler.span, format!("`{hname}` returns {}, and a handler returns a `Response`, a data value or nothing", t.name()),
                    "data is sent as JSON: numbers, `bool`, `str`, and arrays, optionals, records and sum types of those");
                return err;
            }
        };
        if returns == Returns::Data {
            let state = self.sigs[h].params[0].1.clone();
            if let Some(r) = self.ruled_fields(&self.sigs[h].ret.clone()).into_iter().find(|r| r.viewer != state) {
                self.err(handler.span, format!("`{hname}` returns {}, whose `{}.{}` is shown by `{}` to a {}, and its state is {}", self.sigs[h].ret.name(), r.owner, r.field, r.rule,
                    r.viewer.name(), state.name()), format!("a handler's data is sent with its state as the viewer: take a {} first, made by a guard", r.viewer.name()));
                return err;
            }
        }
        // A body that may be refused, which is a response: bytes are
        // passed on as they came.
        let body = sources.iter().zip(&self.sigs[h].params).any(|(s, (_, ty))| match s {
            Source::Body => true,
            Source::RawBody => *ty == Ty::Str,
            _ => false,
        });
        let auth = self.known_ty(KnownType::AuthError);
        let refuses = self.sigs[h].errs.iter().flatten().any(|e| Some(e) == auth.as_ref());
        let unit = returns == Returns::Nothing && !body && !refuses;
        let (scheme, _) = self.scheme_of(h, &sources);
        let plan = Handler { idx: h, method, sources, returns, next: None, scheme };
        let Some(errs) = self.route_errors(h, &hname, given.expected.as_ref(), handler.span) else { return err };
        let specs = self.route_specs(h, &plan.sources);
        let adapter = self.route_adapter(cx, &plan, errs, span);
        let lit = |s: &str| Expr { kind: ExprKind::Str(vec![StrPart::Lit(s.to_string())]), span };
        let op = self.operation(h, &hname, &plan.sources, &plan.returns);
        self.operations.insert((self.current_module, span.start, span.end), op);
        let (m, p, sp) = (lit(method), lit(&pattern), lit(&specs));
        let (make, known) = if unit { ("route_unit", Known::RouteUnit) } else { ("route_value", Known::RouteValue) };
        let Some(idx) = self.known(known) else { return err };
        let args = Args { positional: vec![&m, &p, &sp], named: Vec::new(), expected: given.expected.clone(), targs: None, first: false };
        self.call_resolved(cx, idx, make, Some(adapter), &args, span)
    }

    /// `files("/static", "public")`: `GET /static/…` answered from the
    /// folder, a route in a table whose type is expected.
    fn files_call(&mut self, cx: &mut FnCx, given: &Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let lits: Vec<Option<String>> = given.positional.iter().map(|e| literal(e)).collect();
        let [Some(prefix), Some(dir)] = lits.as_slice() else {
            self.err(span, "`files` takes a path and a folder, both written out", "like `files(\"/static\", \"public\")`");
            return err;
        };
        if !prefix.starts_with('/') || prefix.contains(['{', '}', '*', '?']) {
            self.err(span, format!("`{prefix}` isn't a path for `files`"), "it starts with `/` and has no parameters, like `/static`");
            return err;
        }
        let Some(Ty::Record(r)) = given.expected.as_ref().filter(|t| self.is_known_type(t, KnownType::Route)) else {
            self.err(span, "the table holding `files` needs a type", "like `-> [Route[Db, SqlError]]`");
            return err;
        };
        let (state, errs) = (r.args[0].clone(), generic::members(&r.args[1]));
        let request = self.request_ty(span);
        let words = Ty::Array(Box::new(Ty::Str));
        cx.scopes.push(Vec::new());
        let ids: Vec<LocalId> = [("route_state", state.clone()), ("route_request", request.clone()), ("route_params", words.clone())].into_iter()
            .map(|(n, t)| {
                let id = self.declare(cx, n, span, t, LocalKind::Param, false);
                cx.locals[id].used = true;
                id
            }).collect();
        let first = HExpr { kind: HExprKind::Int(0), ty: Ty::Int };
        let rest = self.known_call(Known::RoutePath, vec![HExpr { kind: HExprKind::Local(ids[2]), ty: words.clone() }, first], Ty::Str);
        let response = self.known(Known::FileUnder).map(|i| self.sigs[i].ret.clone()).unwrap_or(Ty::Error);
        let body = self.known_call(Known::FileUnder, vec![HExpr { kind: HExprKind::Str(dir.clone().into()), ty: Ty::Str }, rest], response.clone());
        self.pop_scope(cx);
        let ty = Ty::Fn(vec![state, request, words], Box::new(Ty::Fail(Box::new(response), errs)));
        let adapter = HExpr { kind: HExprKind::MakeFn(Box::new(HLambda { params: ids, body, at: At::NONE }), FnSite { span, module: self.current_module }), ty };
        let lit = |s: String| Expr { kind: ExprKind::Str(vec![StrPart::Lit(s)]), span };
        let (m, p, sp) = (lit("GET".into()), lit(format!("{}/*", prefix.trim_end_matches('/'))), lit(String::new()));
        let Some(idx) = self.known(Known::RouteValue) else { return err };
        let args = Args { positional: vec![&m, &p, &sp], named: Vec::new(), expected: given.expected.clone(), targs: None, first: false };
        self.call_resolved(cx, idx, "route_value", Some(adapter), &args, span)
    }

    pub(crate) fn request_ty(&mut self, span: Span) -> Ty {
        self.known_type(KnownType::Request).map(|id| self.bare_user_ty(id, span)).unwrap_or(Ty::Error)
    }

    /// What browsers refuse, checked when written out: a `__Host-` cookie
    /// with a domain, another path or without `secure`; `partitioned`
    /// without `secure`; CORS allowing `"*"` with credentials. `method`
    /// says the call is `x.f(…)`, so its first parameter is the receiver
    /// and the positional arguments start at the second.
    pub(crate) fn check_http_literals(&mut self, idx: usize, given: &Args, method: bool, span: Span) {
        let named = |label: &str| given.named.iter().find(|a| a.label == label).map(|a| a.value);
        // The argument for a parameter, by its label or its place.
        let places: Vec<String> = self.sigs[idx].params.iter().map(|(n, _)| n.clone()).collect();
        let param = |label: &str| named(label).or_else(|| places.iter().position(|n| n == label)
            .and_then(|at| at.checked_sub(usize::from(method))).and_then(|i| given.positional.get(i).copied()));
        let is = |e: Option<&Expr>, v: bool| matches!(e.map(|e| &e.kind), Some(ExprKind::Bool(b)) if *b == v);
        if self.is_known(idx, Known::Cookie) {
            let name = param("name").and_then(literal).unwrap_or_default();
            if name.starts_with("__Host-") {
                let path = param("path").and_then(literal);
                if param("domain").is_some() || path.is_some_and(|p| p != "/") || is(param("secure"), false) {
                    self.err(span, format!("`{name}` is a `__Host-` cookie, so it has no `domain`, its path is `/` and it's `secure`"),
                        "browsers ignore one set otherwise: remove those arguments");
                }
            }
            if is(param("partitioned"), true) && is(param("secure"), false) {
                self.err(span, "a partitioned cookie must be `secure`", "browsers ignore it otherwise: remove `secure: false`");
            }
        }
        if self.is_known(idx, Known::Cors) {
            let origins = param("origins");
            let Some(ExprKind::Array(items)) = origins.map(|e| &e.kind) else {
                self.err(span, "`cors` origins are written out", "like `origins: [\"https://app.example\"]`");
                return;
            };
            for item in items {
                match literal(item) {
                    Some(o) if o == "*" || is_origin(&o) => {}
                    Some(o) => self.err(item.span, format!("`{o}` isn't an origin"),
                        "an origin is a scheme and host, maybe a port, without a path: `https://app.example`"),
                    None => self.err(item.span, "`cors` origins are written out", "like `\"https://app.example\"`"),
                }
            }
            let any = items.iter().any(|i| literal(i).as_deref() == Some("*"));
            if any && is(param("credentials"), true) {
                self.err(span, "browsers refuse `\"*\"` with credentials", "list the origins: `origins: [\"https://app.example\"]`");
            }
        }
    }

    /// A pattern written as a string, `"/tasks/{id}"`: its holes are the
    /// parameters' names. The pattern, and the names in order.
    fn route_pattern(&mut self, e: &Expr) -> Option<(String, Vec<String>)> {
        let wrong = |c: &mut Self| {
            c.err(e.span, "a route's pattern is a path written out", "like `\"/tasks/{id}\"`: literal segments, and `{name}` for a parameter");
            None
        };
        let ExprKind::Str(parts) = &e.kind else { return wrong(self) };
        let mut text = String::new();
        let mut names: Vec<String> = Vec::new();
        for part in parts {
            match part {
                StrPart::Lit(t) if !t.contains(['{', '}', '?', '#']) => text.push_str(t),
                StrPart::Hole(inner, None) => match &inner.kind {
                    ExprKind::Name(n) if !names.contains(n) => {
                        text.push_str(&format!("{{{n}}}"));
                        names.push(n.clone());
                    }
                    ExprKind::Name(n) => {
                        self.err(e.span, format!("`{{{n}}}` is in the pattern twice"), "give each parameter its own name");
                        return None;
                    }
                    _ => return wrong(self),
                },
                _ => return wrong(self),
            }
        }
        let whole = text.split('/').all(|seg| !seg.contains('{') || (seg.starts_with('{') && seg.ends_with('}') && seg.matches('{').count() == 1));
        if !text.starts_with('/') || !whole {
            self.err(e.span, format!("`{text}` isn't a route's pattern"), "it starts with `/`, and a parameter is a whole segment: `/tasks/{id}/done`");
            return None;
        }
        Some((text, names))
    }

    /// The function a handler names: `show` or `tasks.show`.
    fn route_handler(&mut self, e: &Expr) -> Option<(usize, String)> {
        let found = match &e.kind {
            ExprKind::Name(n) => self.fn_index.get(n).map(|&i| (i, n.clone())),
            ExprKind::Field { base, name, .. } => match &base.kind {
                ExprKind::Name(alias) => self.modules.get(alias).and_then(|m| m.fns.get(name)).map(|&i| (i, format!("{alias}.{name}"))),
                _ => None,
            },
            _ => None,
        };
        let Some((i, name)) = found else {
            self.err(e.span, "a route's handler is a function, by name", "like `get(\"/tasks\", list)` or `get(\"/tasks\", tasks.list)`");
            return None;
        };
        if self.overloads.contains_key(&i) || !self.sigs[i].generics.is_empty() {
            self.err(e.span, format!("`{name}` can't be a handler: it's generic or shares its name"), "write a function for the route");
            return None;
        }
        Some((i, name))
    }

    /// Where each of handler `h`'s parameters comes from (ADR 0057, section
    /// 2a), or None after reporting why one can't.
    pub(crate) fn route_sources(&mut self, h: usize, hname: &str, method: &str, pattern: &str, names: &[String], span: Span) -> Option<Vec<Source>> {
        let params = self.sigs[h].params.clone();
        if params.is_empty() {
            self.err(span, format!("`{hname}` takes nothing, and a handler takes the state first"), format!("like `fn {}(db: Db, …)`", hname.rsplit('.').next().unwrap_or(hname)));
            return None;
        }
        let mut sources = vec![Source::State];
        let mut headers: Vec<String> = Vec::new();
        let mut ok = true;
        let last = params.len() - 1;
        for (k, (pname, pty)) in params.iter().enumerate().skip(1) {
            let inner = match pty { Ty::Opt(t) => &**t, t => t };
            let source = if let Some(i) = names.iter().position(|n| n == pname) {
                if !matches!(pty, Ty::Str | Ty::Int) {
                    self.err(span, format!("`{pname}` comes from the path, so it's a str or an int, not {}", pty.name()), "");
                    ok = false;
                }
                Source::Path(i)
            } else if self.is_known_type(inner, KnownType::Bearer) {
                Source::Bearer
            } else if self.is_known_type(inner, KnownType::Header) {
                let header = pname.replace('_', "-");
                if headers.contains(&header) {
                    self.err(span, format!("two of `{hname}`'s parameters read the header `{header}`"), "read it once");
                    ok = false;
                }
                headers.push(header.clone());
                Source::Header(header)
            } else if self.is_known_type(inner, KnownType::Cookie) {
                Source::Cookie
            } else if self.is_known_type(pty, KnownType::Request) {
                Source::Raw
            } else if pname == "body" && (*pty == Ty::Str || *pty == Ty::Array(Box::new(Ty::Fixed(Fixed::Byte)))) {
                self.body_allowed(method, hname, pname, k == last, span, &mut ok);
                Source::RawBody
            } else if matches!(inner, Ty::Str | Ty::Int | Ty::Float | Ty::Decimal(_) | Ty::Bool) || matches!(pty, Ty::Array(t) if matches!(**t, Ty::Str | Ty::Int)) {
                Source::Query
            } else if self.missing_bounds(pty, bound::DECODE).is_none() {
                self.body_allowed(method, hname, pname, k == last, span, &mut ok);
                ok &= self.check_body_rules(hname, pname, pty, &params[0].1, span);
                Source::Body
            } else if self.gives_up(pty, bound::DECODE).is_some() {
                self.err(span, format!("`{hname}`'s body `{pname}` is {}, which isn't read from JSON here", pty.name()), self.missing_help(pty, bound::DECODE));
                ok = false;
                Source::Body
            } else {
                self.err(span, format!("`{hname}`'s parameter `{pname}` is {}, which a request doesn't carry", pty.name()),
                    "a parameter comes from the path, the query (str, int, float, decimal, bool, optional or array), a `Header`, a `Cookie`, a `Bearer` token, the `Request`, or the body (a data type, last)");
                ok = false;
                Source::Query
            };
            sources.push(source);
        }
        for n in names {
            if !params[1..].iter().any(|(p, _)| p == n) {
                let list = params[1..].iter().map(|(p, _)| format!("`{p}`")).collect::<Vec<_>>().join(", ");
                let help = if list.is_empty() { format!("add a parameter `{n}`") } else { format!("name one of its parameters `{n}`: they're {list}") };
                self.err(span, format!("`{pattern}` has a parameter `{n}`, but `{hname}` has no parameter `{n}`"), help);
                ok = false;
            }
        }
        ok.then_some(sources)
    }

    /// A body is read by `post`, `put`, `patch` and `query`, into the last
    /// parameter.
    fn body_allowed(&mut self, method: &str, hname: &str, pname: &str, last: bool, span: Span, ok: &mut bool) {
        if method == "GUARD" {
            self.err(span, format!("`{hname}`'s parameter `{pname}` would be the request's body, and a guard doesn't read it"),
                "a guard reads a `Cookie`, a `Header`, a `Bearer` token, the query or the `Request`; the handler reads the body");
            *ok = false;
        } else if !["POST", "PUT", "PATCH", "QUERY"].contains(&method) {
            self.err(span, format!("`{hname}`'s parameter `{pname}` is the request's body, and {method} requests have none"),
                "read a body in `post`, `put`, `patch` or `query` routes");
            *ok = false;
        } else if !last {
            self.err(span, format!("`{pname}` is `{hname}`'s body, so it comes last"), "move it to the end of the parameters");
            *ok = false;
        }
    }

    /// The errors a route's adapter fails with: its table's, when the
    /// route's type is expected, which must include the handler's.
    fn route_errors(&mut self, h: usize, hname: &str, expected: Option<&Ty>, span: Span) -> Option<Vec<Ty>> {
        // An `AuthError` is answered where it's raised, so tables don't list it.
        let auth = self.known_ty(KnownType::AuthError);
        let all = self.sigs[h].errs.clone().unwrap_or_default();
        let own: Vec<Ty> = all.iter().filter(|e| Some(*e) != auth.as_ref()).cloned().collect();
        let state = self.sigs[h].params[0].1.clone();
        let Some(Ty::Record(r)) = expected.filter(|t| self.is_known_type(t, KnownType::Route)) else {
            if own.is_empty() {
                let why = if all.is_empty() { "can't fail" } else { "fails only with `AuthError`, answered with 401 or 403" };
                self.err(span, format!("`{hname}` {why}, so its route's errors aren't known"), "give the table a type, like `-> [Route[Db, SqlError]]`");
                return None;
            }
            return Some(own);
        };
        if r.args.len() != 2 || r.args[0] != state {
            let want = r.args.first().map(Ty::name).unwrap_or_default();
            self.err(span, format!("`{hname}` takes {} first, and this table's state is {want}", state.name()),
                format!("serve its routes `.through` a guard that makes {} from {want}", state.name()));
            return None;
        }
        let set = generic::members(&r.args[1]);
        let extra: Vec<Ty> = own.iter().filter(|e| !set.contains(e)).cloned().collect();
        if !extra.is_empty() {
            // Behind `through`, the table written is the one it makes.
            let written = self.through_tables.last().filter(|(given, _)| expected == Some(given)).map_or(state, |(_, s)| s.clone());
            self.err(span, format!("`{hname}` can fail with {}, which this table's routes don't", Ty::Errs(extra).name()),
                format!("add it to the table's type: `Route[{}, {}]`", written.name(), generic::error_set(own.into_iter().chain(set.clone()).collect()).name()));
            return None;
        }
        Some(set)
    }

    /// What `std.http`'s `route_check` checks before the handler runs.
    pub(crate) fn route_specs(&self, h: usize, sources: &[Source]) -> String {
        let params = &self.sigs[h].params;
        let mut specs = Vec::new();
        for (j, source) in sources.iter().enumerate() {
            let (pname, pty) = &params[j];
            let required = if matches!(pty, Ty::Opt(_) | Ty::Array(_)) || self.param_defaults.contains_key(&(h, j)) { "0" } else { "1" };
            let kind = match pty { Ty::Opt(t) | Ty::Array(t) => t.name(), t => t.name() };
            match source {
                Source::Path(i) if *pty == Ty::Int => specs.push(format!("p:{i}:int")),
                Source::Query => specs.push(format!("q:{pname}:{kind}:{required}")),
                Source::Header(name) => specs.push(format!("h:{name}:{required}")),
                Source::Cookie => specs.push(format!("c:{pname}:{required}")),
                Source::Bearer => specs.push(format!("b:{pname}:{required}")),
                _ => {}
            }
        }
        specs.join(";")
    }

    /// `(state, request, params) => handler(…)?`: reads each parameter
    /// from where `sources` says, and fails with `errs`.
    pub(crate) fn route_adapter(&mut self, cx: &mut FnCx, plan: &Handler, errs: Vec<Ty>, span: Span) -> HExpr {
        let Handler { idx: h, method, sources, returns, next, scheme } = plan;
        let h = *h;
        let params = self.sigs[h].params.clone();
        let request = self.request_ty(span);
        let words = Ty::Array(Box::new(Ty::Str));
        cx.scopes.push(Vec::new());
        let own = |c: &mut Self, cx: &mut FnCx, name: &str, ty: Ty| {
            let id = c.declare(cx, name, span, ty, LocalKind::Param, false);
            cx.locals[id].used = true;
            id
        };
        let s = own(self, cx, "route_state", params[0].1.clone());
        let r = own(self, cx, "route_request", request.clone());
        let ps = own(self, cx, "route_params", words.clone());
        // A guard's adapter takes the route's `run` and `allow` rules.
        let then = next.as_ref().map(|t| {
            let state = match t { Ty::Fn(ps, _) => ps[0].clone(), _ => Ty::Error };
            let rules = Ty::Array(Box::new(Ty::Fn(vec![state], Box::new(Ty::Bool))));
            ((own(self, cx, "route_next", t.clone()), t.clone()), (own(self, cx, "route_rules", rules.clone()), rules))
        });
        let local = |id: LocalId, ty: &Ty| HExpr { kind: HExprKind::Local(id), ty: ty.clone() };
        let mut args = Vec::new();
        // The body, read before the handler runs: what it's read with, and
        // the local the decoded value is bound to.
        let mut body: Option<(HExpr, LocalId)> = None;
        for (j, source) in sources.iter().enumerate() {
            let (pname, pty) = &params[j];
            let text = |t: &str| HExpr { kind: HExprKind::Str(t.to_string().into()), ty: Ty::Str };
            let arg = match source {
                Source::State => local(s, &params[0].1),
                Source::Raw => local(r, &request),
                Source::RawBody if *pty != Ty::Str => self.known_call(Known::RouteBytes, vec![local(r, &request)], pty.clone()),
                Source::Body | Source::RawBody => {
                    let read_ty = self.body_ty(pty);
                    let read = if matches!(source, Source::RawBody) {
                        self.known_call(Known::RouteText, vec![local(r, &request)], read_ty)
                    } else {
                        let idx = self.known(Known::RouteBody).unwrap_or(0);
                        let state = params[0].1.clone();
                        let target = self.instances.id(self.sigs.len(), generic::Target::Fn(idx), vec![pty.clone(), state.clone()]);
                        HExpr { kind: HExprKind::Call(target, vec![local(r, &request), text(method), local(s, &state)]), ty: read_ty }
                    };
                    let v = own(self, cx, "route_body", pty.clone());
                    body = Some((read, v));
                    local(v, pty)
                }
                Source::Path(i) => {
                    let helper = if *pty == Ty::Int { Known::RoutePathInt } else { Known::RoutePath };
                    self.known_call(helper, vec![local(ps, &words), HExpr { kind: HExprKind::Int(*i as i64), ty: Ty::Int }], pty.clone())
                }
                Source::Query | Source::Header(_) | Source::Cookie | Source::Bearer => {
                    let key = match source {
                        Source::Header(name) => name.clone(),
                        Source::Bearer => "authorization".into(),
                        _ => pname.clone(),
                    };
                    let read = vec![local(r, &request), text(&key)];
                    let inner = match pty { Ty::Opt(t) => (**t).clone(), t => t.clone() };
                    let helper = match (source, &inner) {
                        (Source::Header(_), _) => Known::RouteHeader,
                        (Source::Cookie, _) => Known::RouteCookie,
                        (Source::Bearer, _) => Known::RouteBearer,
                        (_, Ty::Array(t)) if **t == Ty::Int => Known::RouteQueryInts,
                        (_, Ty::Array(_)) => Known::RouteQueries,
                        (_, Ty::Int) => Known::RouteQueryInt,
                        (_, Ty::Float) => Known::RouteQueryFloat,
                        (_, Ty::Bool) => Known::RouteQueryBool,
                        _ => Known::RouteQuery,
                    };
                    if matches!(inner, Ty::Array(_)) {
                        self.known_call(helper, read, pty.clone())
                    } else {
                        let found = match &inner {
                            // Its text, which `route_check` has checked, read as the type.
                            Ty::Decimal(_) => {
                                let sent = self.known_call(helper, read, Ty::Opt(Box::new(Ty::Str)));
                                let sent = HExpr { kind: HExprKind::Catch { value: Box::new(sent), bind: None, handler: Box::new(HHandler::Value(text(""))) }, ty: Ty::Str };
                                HExpr { kind: HExprKind::Builtin(Builtin::Decimal(DecOp::Read), vec![sent]), ty: Ty::Opt(Box::new(inner.clone())) }
                            }
                            _ => self.known_call(helper, read, Ty::Opt(Box::new(inner.clone()))),
                        };
                        let fallback = match (pty, self.param_defaults.get(&(h, j))) {
                            (Ty::Opt(_), _) => None,
                            (_, Some(&d)) => Some(HExpr { kind: HExprKind::Call(d, Vec::new()), ty: pty.clone() }),
                            // `route_check` has made sure it's there.
                            (_, None) => Some(self.blank(&inner)),
                        };
                        match fallback {
                            None => found,
                            Some(f) => HExpr { kind: HExprKind::Catch { value: Box::new(found), bind: None, handler: Box::new(HHandler::Value(f)) }, ty: pty.clone() },
                        }
                    }
                }
            };
            args.push(arg);
        }
        let auth = self.known_ty(KnownType::AuthError);
        let refuses = self.sigs[h].errs.iter().flatten().any(|e| Some(e) == auth.as_ref());
        let call = self.denial(cx, HExpr { kind: HExprKind::Call(h, args), ty: self.call_ty(h) }, scheme, span);
        let response = self.known_ty(KnownType::Response).unwrap_or(Ty::Error);
        let answer = match returns {
            Returns::Response => call,
            Returns::Itself => {
                let ((n, nty), (rules, rty)) = then.clone().expect("a guard's adapter takes the route it passes to");
                let (state, errs) = match &nty {
                    Ty::Fn(ps, ret) => (ps[0].clone(), match &**ret { Ty::Fail(_, es) => generic::error_set(es.clone()), _ => Ty::Error }),
                    _ => (Ty::Error, Ty::Error),
                };
                let idx = self.known(Known::RoutePass).unwrap_or(0);
                let target = self.instances.id(self.sigs.len(), generic::Target::Fn(idx), vec![state, errs]);
                let args = vec![local(n, &nty), local(rules, &rty), call, local(r, &request), local(ps, &words)];
                let ty = match &nty { Ty::Fn(_, ret) => (**ret).clone(), _ => Ty::Error };
                crate::lambda::passed_on(HExpr { kind: HExprKind::Call(target, args), ty })
            }
            // A view with field rules is sent with the state as its viewer.
            Returns::Data if !self.ruled_fields(&call.ty).is_empty() => {
                let idx = self.known(Known::RouteJsonFor).unwrap_or(0);
                let state = params[0].1.clone();
                let target = self.instances.id(self.sigs.len(), generic::Target::Fn(idx), vec![call.ty.clone(), state.clone()]);
                HExpr { kind: HExprKind::Call(target, vec![call, local(s, &state)]), ty: response.clone() }
            }
            Returns::Data => {
                let idx = self.known(Known::RouteJson).unwrap_or(0);
                let target = self.instances.id(self.sigs.len(), generic::Target::Fn(idx), vec![call.ty.clone()]);
                HExpr { kind: HExprKind::Call(target, vec![call]), ty: response.clone() }
            }
            // With a body, or an `AuthError` to answer, refusing is a
            // response, so nothing is 204 here.
            Returns::Nothing if body.is_some() || refuses => {
                let done = own(self, cx, "route_done", Ty::Unit);
                let finish = self.known_call(Known::RouteDone, vec![], response.clone());
                HExpr { kind: HExprKind::Inline { binds: vec![(done, call)], body: Box::new(finish), at: At::NONE }, ty: response.clone() }
            }
            Returns::Nothing => call,
        };
        let body = match body {
            None => answer,
            Some((read, v)) => {
                let read_ty = read.ty.clone();
                let held = own(self, cx, "route_read", read_ty.clone());
                let refused = own(self, cx, "route_refused", response.clone());
                let arms = vec![
                    HArm { pat: HPat::Variant { tag: 0, fields: vec![(0, HPat::Bind(v))] }, guard: None, body: HArmBody::Expr(answer) },
                    HArm { pat: HPat::Variant { tag: 1, fields: vec![(0, HPat::Bind(refused))] }, guard: None, body: HArmBody::Expr(local(refused, &response)) },
                ];
                let pick = HExpr { kind: HExprKind::Match { scrut: Box::new(local(held, &read_ty)), arms }, ty: response.clone() };
                HExpr { kind: HExprKind::Inline { binds: vec![(held, read)], body: Box::new(pick), at: At::NONE }, ty: response.clone() }
            }
        };
        self.pop_scope(cx);
        let ret = if errs.is_empty() { body.ty.clone() } else { Ty::Fail(Box::new(body.ty.clone()), errs) };
        let mut takes = vec![params[0].1.clone(), request, words];
        let mut ids = vec![s, r, ps];
        if let Some(((n, nty), (rules, rty))) = then {
            takes.extend([nty, rty]);
            ids.extend([n, rules]);
        }
        let ty = Ty::Fn(takes, Box::new(ret));
        let l = HLambda { params: ids, body, at: At::NONE };
        HExpr { kind: HExprKind::MakeFn(Box::new(l), FnSite { span, module: self.current_module }), ty }
    }

    /// `std.http`'s `Body[T]`, what a body is read into.
    fn body_ty(&self, t: &Ty) -> Ty {
        self.known_type(KnownType::Body).map(|id| self.user_ty_with(id, vec![t.clone()])).unwrap_or(Ty::Error)
    }

    /// A value of `t` standing in for one `route_check` made sure of.
    fn blank(&self, t: &Ty) -> HExpr {
        let kind = match t {
            Ty::Int => HExprKind::Int(0),
            Ty::Float => HExprKind::Float(0.0),
            Ty::Decimal(_) => HExprKind::Decimal(0),
            Ty::Bool => HExprKind::Bool(false),
            Ty::Str => HExprKind::Str(String::new().into()),
            t if self.is_known_type(t, KnownType::Cookie) => return self.known_call(Known::RouteNoCookie, Vec::new(), t.clone()),
            t if self.is_known_type(t, KnownType::Bearer) => return self.known_call(Known::RouteNoBearer, Vec::new(), t.clone()),
            t => return self.known_call(Known::RouteNoHeader, Vec::new(), t.clone()),
        };
        HExpr { kind, ty: t.clone() }
    }
}

/// A string written out without holes.
pub(crate) fn literal(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Str(parts) => parts.iter().map(|p| match p {
            StrPart::Lit(t) => Some(t.as_str()),
            StrPart::Hole(..) => None,
        }).collect::<Option<String>>(),
        _ => None,
    }
}

/// `https://app.example` or `http://localhost:5173`: what a browser sends
/// as `Origin`.
fn is_origin(o: &str) -> bool {
    let Some(host) = o.strip_prefix("https://").or_else(|| o.strip_prefix("http://")) else { return false };
    let (name, port) = host.split_once(':').unwrap_or((host, "1"));
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit())
}
