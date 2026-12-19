//! Guards checked where they're used (ADR 0061, section 2).
//! `routes.through(signed_in)` checks `signed_in`'s parameters as a
//! handler's are checked and writes its adapter, which passes what the
//! guard makes to the route. An `AuthError` from a guard or a handler is
//! answered where it's raised: 401 asking for the scheme the guard reads,
//! or 403.

use super::*;
use crate::builtins::{Known, KnownType};
use crate::args::Args;
use crate::route::{Handler, Returns, Source};

impl Checker<'_> {
    /// `routes.through(guard)` with the guard named: the call to
    /// `std.http`'s `route_through`, or None to check it as an ordinary
    /// call, as for a function value.
    pub(crate) fn through_call(&mut self, cx: &mut FnCx, recv: Option<&HExpr>, given: &Args, span: Span) -> Option<(HExprKind, Ty)> {
        let (table, guard) = match (recv, given.positional.as_slice()) {
            (Some(_), [g]) => (None, *g),
            (None, [t, g]) => (Some(*t), *g),
            _ => return None,
        };
        if !given.named.is_empty() {
            return None;
        }
        let (h, hname) = self.guard_fn(cx, guard)?;
        let err = (HExprKind::Int(0), Ty::Error);
        let routes = match (recv, table) {
            (Some(r), _) => r.clone(),
            (None, Some(t)) => {
                let hint = self.through_table(cx, guard, given.expected.as_ref());
                self.through_expr(cx, t, hint, given.expected.as_ref())
            }
            (None, None) => return None,
        };
        let (inner, outer_errs) = match &routes.ty {
            Ty::Array(elem) if self.is_known_type(elem, KnownType::Route) => match &**elem {
                Ty::Record(r) if r.args.len() == 2 => (r.args[0].clone(), r.args[1].clone()),
                _ => return Some(err),
            },
            t if t.has_error() => return Some(err),
            t => {
                self.err(span, format!("`through` takes a table of routes, not {}", t.name()), "like `routes().through(signed_in)`");
                return Some(err);
            }
        };
        let (params, ret, own) = (self.sigs[h].params.clone(), self.sigs[h].ret.clone(), self.sigs[h].errs.clone().unwrap_or_default());
        if params.is_empty() {
            self.err(guard.span, format!("`{hname}` takes nothing, and a guard takes the state first"), format!("like `fn {hname}(db: Db, session: Cookie)`"));
            return Some(err);
        }
        if ret != inner {
            self.err(guard.span, format!("`{hname}` makes {}, and these routes take {}", ret.name(), inner.name()),
                "a guard returns the state its routes take");
            return Some(err);
        }
        if own.is_empty() {
            self.err(guard.span, format!("`{hname}` can't fail, so it refuses nothing"),
                "a guard fails with `Unauthorized` or `Forbidden(reason)`, std.http's `AuthError`, when it refuses");
            return Some(err);
        }
        let sources = match self.route_sources(h, &hname, "GUARD", "", &[], guard.span) {
            Some(s) => s,
            None => return Some(err),
        };
        let auth = self.known_ty(KnownType::AuthError);
        let inner_errs = generic::members(&outer_errs);
        let errs = generic::members(&generic::error_set(inner_errs.iter().chain(own.iter().filter(|e| Some(*e) != auth.as_ref())).cloned().collect()));
        let request = self.request_ty(span);
        let response = self.known_ty(KnownType::Response).unwrap_or(Ty::Error);
        let words = Ty::Array(Box::new(Ty::Str));
        let next = Ty::Fn(vec![inner.clone(), request, words], Box::new(Ty::Fail(Box::new(response), inner_errs)));
        let specs = self.route_specs(h, &sources);
        let (scheme, security) = self.scheme_of(h, &sources);
        let plan = Handler { idx: h, method: "GUARD", sources, returns: Returns::Itself, next: Some(next), scheme: scheme.clone() };
        let adapter = self.route_adapter(cx, &plan, errs.clone(), span);
        let state = params[0].1.clone();
        let errs_ty = generic::error_set(errs);
        let idx = self.known(Known::RouteThrough)?;
        let target = self.instances.id(self.sigs.len(), generic::Target::Fn(idx), vec![state.clone(), inner, outer_errs, errs_ty.clone()]);
        let route = self.known_ty_with(KnownType::Route, vec![state, errs_ty])?;
        let text = |t: String| HExpr { kind: HExprKind::Str(t.into()), ty: Ty::Str };
        let args = vec![routes, adapter, text(specs), text(scheme), text(security)];
        Some((HExprKind::Call(target, args), Ty::Array(Box::new(route))))
    }

    /// The type a table passed to `through(guard)` takes when the call is
    /// expected to make `[Route[S, E]]` and `guard` is a function named
    /// there: `[Route[T, E]]`, with `T` what the guard makes. The guard's
    /// own errors other than `AuthError` must be among `E` anyway, so its
    /// routes may fail with any of `E`; a handler that can't fail then has
    /// its errors known, and one failing otherwise is refused.
    pub(crate) fn through_table(&self, cx: &FnCx, guard: &Expr, expected: Option<&Ty>) -> Option<Ty> {
        let errs = match expected? {
            Ty::Array(elem) if self.is_known_type(elem, KnownType::Route) => match &**elem {
                Ty::Record(r) if r.args.len() == 2 => r.args[1].clone(),
                _ => return None,
            },
            _ => return None,
        };
        let (h, _) = self.guard_fn(cx, guard)?;
        let made = self.sigs[h].ret.clone();
        if made.has_error() || errs.has_error() {
            return None;
        }
        self.known_ty_with(KnownType::Route, vec![made, errs]).map(|r| Ty::Array(Box::new(r)))
    }

    /// `table` checked as `through`'s with the type `hint`, for a call
    /// expected to make `outer`: a route there refused for its errors names
    /// the table that's written, `outer`, in its help.
    pub(crate) fn through_expr(&mut self, cx: &mut FnCx, table: &Expr, hint: Option<Ty>, outer: Option<&Ty>) -> HExpr {
        let given = match (&hint, outer) {
            (Some(Ty::Array(inner)), Some(Ty::Array(o))) => match &**o {
                Ty::Record(r) if r.args.len() == 2 => Some(((**inner).clone(), r.args[0].clone())),
                _ => None,
            },
            _ => None,
        };
        let pushed = given.map(|g| self.through_tables.push(g)).is_some();
        let checked = self.expr(cx, table, hint.as_ref());
        if pushed {
            self.through_tables.pop();
        }
        checked
    }

    /// Whether every function `.name()` could call on a table of the
    /// expected type is std.http's `through`.
    pub(crate) fn names_through(&self, name: &str, expected: Option<&Ty>) -> bool {
        let Some(t) = expected else { return false };
        let mut found: Vec<usize> = self.fn_index.get(name).map(|&i| self.members(i)).unwrap_or_default();
        found.extend(self.owning_modules(t).iter().filter_map(|m| m.get(name).copied()).flat_map(|i| self.members(i)));
        !found.is_empty() && found.iter().all(|&i| self.is_known(i, Known::Through))
    }

    /// `through` called with a function value, which isn't checked as a
    /// guard: refused when it fails with `AuthError`, which only a guard
    /// passed by name has answered with 401 or 403.
    pub(crate) fn check_value_guard(&mut self, idx: usize, binding: &[Option<Ty>], span: Span) {
        if !self.is_known(idx, Known::Through) {
            return;
        }
        let auth = self.known_ty(KnownType::AuthError);
        if binding.get(3).cloned().flatten().is_some_and(|f| generic::members(&f).iter().any(|e| Some(e) == auth.as_ref())) {
            self.err(span, "a guard failing with `AuthError` is passed by name", "write it as a function and pass its name, `.through(signed_in)`, so its 401 and 403 are answered");
        }
    }

    /// The function `e` names, when it's one written by name and not
    /// generic or overloaded.
    fn guard_fn(&self, cx: &FnCx, e: &Expr) -> Option<(usize, String)> {
        let (i, name) = match &e.kind {
            ExprKind::Name(n) if self.lookup(cx, n).is_none() => self.fn_index.get(n).map(|&i| (i, n.clone()))?,
            ExprKind::Field { base, name, .. } => match &base.kind {
                ExprKind::Name(alias) => self.modules.get(alias).and_then(|m| m.fns.get(name)).map(|&i| (i, format!("{alias}.{name}")))?,
                _ => return None,
            },
            _ => return None,
        };
        (!self.overloads.contains_key(&i) && self.sigs[i].generics.is_empty()).then_some((i, name))
    }

    /// What a 401 from a function reading `sources` asks for, and the
    /// OpenAPI schemes it reads: `bearer`, `cookie.session`, `header.x-key`.
    pub(crate) fn scheme_of(&self, h: usize, sources: &[Source]) -> (String, String) {
        let params = &self.sigs[h].params;
        let mut asked: Vec<(u8, String)> = Vec::new();
        let mut security = Vec::new();
        for (j, source) in sources.iter().enumerate() {
            match source {
                Source::Bearer => {
                    asked.push((0, "Bearer".into()));
                    security.push("bearer".to_string());
                }
                Source::Cookie => {
                    asked.push((1, format!("Cookie name=\"{}\"", params[j].0)));
                    security.push(format!("cookie.{}", params[j].0));
                }
                Source::Header(name) => {
                    asked.push((2, format!("Header name=\"{name}\"")));
                    security.push(format!("header.{name}"));
                }
                _ => {}
            }
        }
        asked.sort();
        let scheme = asked.into_iter().next().map(|(_, s)| s).unwrap_or_else(|| "Bearer".into());
        (scheme, security.join(","))
    }

    /// `call` with an `AuthError` it fails with answered by returning
    /// `std.http`'s `denied` response from the adapter, and its other
    /// errors passed on.
    pub(crate) fn denial(&mut self, cx: &mut FnCx, call: HExpr, scheme: &str, span: Span) -> HExpr {
        let (ok, errs) = match &call.ty {
            Ty::Fail(ok, errs) => ((**ok).clone(), errs.clone()),
            _ => return call,
        };
        let auth = self.known_ty(KnownType::AuthError);
        if !errs.iter().any(|e| Some(e) == auth.as_ref()) {
            return crate::lambda::passed_on(call);
        }
        let response = self.known_ty(KnownType::Response).unwrap_or(Ty::Error);
        let line = self.line(span);
        let own = |c: &mut Self, cx: &mut FnCx, name: &str, ty: Ty| {
            let id = c.declare(cx, name, span, ty, LocalKind::Param, false);
            cx.locals[id].used = true;
            id
        };
        let caught = own(self, cx, "route_error", error_of(&errs));
        let deny = |c: &Self, id: LocalId, ty: &Ty| {
            let scheme = HExpr { kind: HExprKind::Str(scheme.to_string().into()), ty: Ty::Str };
            let answer = c.known_call(Known::Denied, vec![HExpr { kind: HExprKind::Local(id), ty: ty.clone() }, scheme], response.clone());
            HStmt { kind: HStmtKind::Return(Some(answer)), line }
        };
        let stmt = if errs.len() == 1 {
            deny(self, caught, &errs[0])
        } else {
            let mut arms = Vec::new();
            for (k, member) in errs.iter().enumerate() {
                let x = own(self, cx, "route_caught", member.clone());
                let body = if Some(member) == auth.as_ref() {
                    deny(self, x, member)
                } else {
                    HStmt { kind: HStmtKind::Raise(HExpr { kind: HExprKind::Local(x), ty: member.clone() }), line }
                };
                let block = HBlock { stmts: vec![body], end_line: line };
                arms.push(HArm { pat: HPat::Member(k, Box::new(HPat::Bind(x))), guard: None, body: HArmBody::Block(block) });
            }
            let scrut = HExpr { kind: HExprKind::Local(caught), ty: error_of(&errs) };
            HStmt { kind: HStmtKind::Expr(HExpr { kind: HExprKind::Match { scrut: Box::new(scrut), arms }, ty: Ty::Unit }), line }
        };
        HExpr { kind: HExprKind::Catch { value: Box::new(call), bind: Some(caught), handler: Box::new(HHandler::Jump(Box::new(stmt))) }, ty: ok }
    }
}
