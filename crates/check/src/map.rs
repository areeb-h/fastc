//! Maps (ADR 0013): key types, literals, and the methods.

use super::*;

impl Checker<'_> {
    /// Reports a map key type that can't be hashed. A record's fields are
    /// known only once every type is declared, so until then the check
    /// waits in `map_keys`.
    pub(crate) fn map_key(&mut self, key: &Ty, span: Span) {
        if self.types.len() < self.type_names.len() {
            self.map_keys.push((key.clone(), span, self.current_module));
            return;
        }
        if let Some(why) = self.key_problem(key) {
            self.err(span, format!("{} can't be a map key: {why}", key.name()), "keys are integers, decimals, `str`, `bool`, and tuples and records of those");
        }
    }

    /// The checks `map_key` put off while types were being declared.
    pub(crate) fn check_map_keys(&mut self) {
        let previous = self.current_module;
        for (key, span, module) in std::mem::take(&mut self.map_keys) {
            self.current_module = module;
            self.map_key(&key, span);
        }
        self.current_module = previous;
    }

    pub(crate) fn key_problem(&self, t: &Ty) -> Option<String> {
        match t {
            Ty::Param(p) if p.bounds & bound::HASH != 0 => None,
            Ty::Param(p) => Some(format!("type parameter `{0}` has no `Hash`; add `[{0}: Hash]`", p.name)),
            Ty::Int | Ty::Fixed(_) | Ty::Decimal(_) | Ty::Str | Ty::Bool | Ty::Error => None,
            Ty::Record(r) if self.given_up(r.id) & bound::HASH != 0 => Some(format!("{} is declared `without(Hash)`", self.type_names[r.id])),
            Ty::Float => Some("a float can be NaN, which equals nothing, itself included".into()),
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.key_problem(t)),
            Ty::Record(r) if r.id < self.types.len() => self.fields_at(r, 0).iter().find_map(|(n, t)| self.key_problem(t).map(|why| format!("field `{n}` is {}, and {why}", t.name()))),
            Ty::Sum(_) => Some("sum types aren't hashed".into()),
            Ty::Opt(_) => Some("optionals aren't hashed".into()),
            Ty::Array(_) | Ty::Map(..) => Some("its contents can change".into()),
            other => Some(format!("{} has no hash", other.name())),
        }
    }

    /// `{k: v, …}` and `{}`.
    pub(crate) fn map_literal(&mut self, cx: &mut FnCx, entries: &[(Expr, Expr)], expected: Option<&Ty>, span: Span) -> (HExprKind, Ty) {
        let want = expected.and_then(|t| t.map_parts()).map(|(k, v)| (k.clone(), v.clone()));
        let Some(((k0, v0), rest)) = entries.split_first() else {
            return match want {
                Some((k, v)) => (HExprKind::Map(vec![]), Ty::Map(Box::new(k), Box::new(v))),
                None => {
                    self.err(span, "can't tell the key and value types of `{}`", "annotate it, like `mut m: {str: int} = {}`");
                    (HExprKind::Map(vec![]), Ty::Error)
                }
            };
        };
        let first_key = self.expr(cx, k0, want.as_ref().map(|w| &w.0));
        let first_value = self.expr(cx, v0, want.as_ref().map(|w| &w.1));
        let (kt, vt) = want.clone().unwrap_or_else(|| (first_key.ty.clone(), first_value.ty.clone()));
        if want.is_none() {
            self.map_key(&kt, k0.span);
            if vt == Ty::Unit {
                self.err(v0.span, "this returns nothing, so it can't be a map value", "");
            }
        }
        let mut out = vec![(
            self.fit(first_key, &kt, k0.span, || "map key".into()),
            self.fit(first_value, &vt, v0.span, || "map value".into()),
        )];
        for (k, v) in rest {
            let hk = self.expr(cx, k, Some(&kt));
            let hk = self.fit(hk, &kt, k.span, || "all keys of a map have one type".into());
            let hv = self.expr(cx, v, Some(&vt));
            let hv = self.fit(hv, &vt, v.span, || "all values of a map have one type".into());
            if out.iter().any(|(seen, _)| same_constant(seen, &hk)) {
                self.err(k.span, "this key is already in the map", "a map holds each key once; remove one of them");
            }
            out.push((hk, hv));
        }
        (HExprKind::Map(out), Ty::Map(Box::new(kt), Box::new(vt)))
    }

    /// A map method that doesn't change the map.
    pub(crate) fn map_method(&mut self, cx: &mut FnCx, r: HExpr, name: &str, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        let (k, v) = r.ty.map_parts().map(|(k, v)| (k.clone(), v.clone()))?;
        let (op, takes_key, ty) = map_read_signature(name, &k, &v)?;
        if args.len() != usize::from(takes_key) {
            let want = if takes_key { "the key" } else { "no arguments" };
            self.err(span, format!("`.{name}()` takes {want}"), "");
            for a in args {
                self.expr(cx, a, None);
            }
            return Some((HExprKind::Int(0), Ty::Error));
        }
        let mut hargs = vec![r];
        if takes_key {
            hargs.push(self.arg_for(cx, &args[0], &k, || format!("the key of `.{name}()`")));
        }
        Some((HExprKind::Builtin(Builtin::Map(op), hargs), ty))
    }

    /// `place.remove(k)` on a map place. None when the place isn't a map.
    pub(crate) fn map_remove(&mut self, cx: &mut FnCx, recv: &Expr, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        let err = (HExprKind::Int(0), Ty::Error);
        let Some((place, ty)) = self.place(cx, recv) else {
            for a in args {
                self.expr(cx, a, None);
            }
            return Some(err);
        };
        let (k, v) = ty.map_parts().map(|(k, v)| (k.clone(), v.clone()))?;
        let (_, result, _) = map_signature("remove", &k, &v)?;
        if !self.changeable(cx, place.local, recv.span, "remove") {
            return Some(err);
        }
        if args.len() != 1 {
            self.err(span, "`.remove()` takes the key", "");
            return Some(err);
        }
        let key = self.arg_for(cx, &args[0], &k, || "the key of `.remove()`".into());
        Some((HExprKind::Remove(place, Box::new(key)), result))
    }

    /// Can a method change the variable at the root of a place? Reports why
    /// not.
    pub(crate) fn changeable(&mut self, cx: &mut FnCx, local: LocalId, span: Span, method: &str) -> bool {
        if self.captured(cx, local) {
            cx.locals[local].used = true;
            let n = cx.locals[local].name.clone();
            self.captured_err(cx, local, span, &n);
            return false;
        }
        if !cx.locals[local].mutable {
            let n = cx.locals[local].name.clone();
            let help = if cx.locals[local].kind == crate::hir::LocalKind::Param { crate::stmt::param_help(&n, &cx.locals[local].ty) } else { format!("declare it with `mut {n} = …`") };
            self.err(span, format!("`{n}` is immutable, so `.{method}()` can't change it"), help);
            return false;
        }
        cx.locals[local].used = true;
        true
    }
}

/// Two constant keys that are equal: `"a"` and `"a"`, `(1, 2)` and `(1, 2)`.
fn same_constant(a: &HExpr, b: &HExpr) -> bool {
    match (&a.kind, &b.kind) {
        (HExprKind::Int(x), HExprKind::Int(y)) => x == y,
        (HExprKind::Str(x), HExprKind::Str(y)) => x == y,
        (HExprKind::Bool(x), HExprKind::Bool(y)) => x == y,
        (HExprKind::Tuple(xs), HExprKind::Tuple(ys)) => xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| same_constant(x, y)),
        _ => false,
    }
}

/// The help for a method a map doesn't have but another language's does.
pub(crate) fn map_help(name: &str) -> Option<&'static str> {
    Some(match name {
        "has" | "has_key" | "contains_key" | "includes" | "in" => "use `.contains(k)`",
        "len" | "length" | "size" => "use `.count()`",
        "insert" | "set" | "put" | "add" => "insert with `m[k] = v`",
        "delete" | "del" | "erase" | "pop" | "discard" => "use `.remove(k)`, which gives the value if it was there",
        "items" | "entries" | "iter" => "use `.pairs()`",
        "get_or" | "get_or_default" | "getOrDefault" => "use `m.get(k) catch fallback`",
        _ => return None,
    })
}

fn map_read_signature(name: &str, k: &Ty, v: &Ty) -> Option<(MapOp, bool, Ty)> {
    Some(match name {
            "get" => (MapOp::Get, true, Ty::Opt(Box::new(v.clone()))),
            "contains" => (MapOp::Contains, true, Ty::Bool),
            "count" => (MapOp::Count, false, Ty::Int),
            "keys" => (MapOp::Keys, false, Ty::Array(Box::new(k.clone()))),
            "values" => (MapOp::Values, false, Ty::Array(Box::new(v.clone()))),
            "pairs" => (MapOp::Pairs, false, Ty::Array(Box::new(Ty::Tuple(vec![k.clone(), v.clone()])))),
            _ => return None,
    })
}

/// Parameter type (if any), result type, and receiver mutation requirement.
pub fn map_signature(name: &str, k: &Ty, v: &Ty) -> Option<(Option<Ty>, Ty, bool)> {
    if name == "remove" {
        return Some((Some(k.clone()), Ty::Opt(Box::new(v.clone())), true));
    }
    if name == "copy" {
        return Some((None, Ty::Map(Box::new(k.clone()), Box::new(v.clone())), false));
    }
    let (_, takes_key, result) = map_read_signature(name, k, v)?;
    Some((takes_key.then(|| k.clone()), result, false))
}
