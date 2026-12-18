//! Functions of one module that share a name, told apart by the type of
//! their first parameter (ADR 0058, section 4a).

use super::*;
use crate::args::Args;

impl Checker<'_> {
    /// Reports the functions in `group`, which share a name, that can't:
    /// no first parameter, a type parameter first, or a first parameter
    /// whose type another of them already takes. `name` is theirs, and
    /// `spans` holds each one's module and where its name is written.
    pub(crate) fn check_overloads(&mut self, group: &[usize], name: &str, spans: &[(usize, Span)]) {
        let mut taken: Vec<String> = Vec::new();
        for (&i, &(module, span)) in group.iter().zip(spans) {
            self.current_module = module;
            let first = self.sigs[i].params.first().map(|(_, t)| t.clone());
            match first.as_ref().and_then(head) {
                Some(h) if !taken.contains(&h) => taken.push(h),
                Some(_) => {
                    let ty = first.map(|t| t.name()).unwrap_or_default();
                    self.err(span, format!("`{name}` is declared twice"),
                        format!("functions can share a name when their first parameters have different types, and two of these take {ty}"));
                }
                None => {
                    self.err(span, format!("`{name}` is declared twice"),
                        "functions can share a name when each takes a different type first, like `area(c: Circle)` and `area(s: Square)`");
                }
            }
        }
        self.current_module = 0;
    }

    /// `name(x, …)` where the name is shared: `x` is checked first, and
    /// says which function to call.
    pub(crate) fn call_overloaded(&mut self, cx: &mut FnCx, idx: usize, name: &str, given: Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if let Some(copy) = self.members(idx).into_iter().find_map(|i| self.viewer_copy(i, &given)) {
            return self.call_resolved(cx, copy, name, None, &given, span);
        }
        let Some((&first, rest)) = given.positional.split_first() else {
            // All by name: the one whose first parameter is named.
            let by_name: Vec<usize> = self.members(idx).into_iter()
                .filter(|&i| self.sigs[i].params.first().is_some_and(|(p, _)| given.named.iter().any(|a| a.label == p))).collect();
            if let [i] = by_name.as_slice() {
                return self.call_resolved(cx, *i, name, None, &given, span);
            }
            for a in &given.named {
                self.expr(cx, a.value, None);
            }
            let types = self.overload_types(idx, "or");
            if let Some(&i) = by_name.first() {
                // Several call their first parameter by the name given.
                let label = &self.sigs[i].params[0].0;
                self.err(span, format!("`{name}` needs its first argument by position: more than one `{name}` calls it `{label}`"),
                    format!("there's one for {types}"));
            } else {
                self.err(span, format!("`{name}` needs its first argument by position or by name, to choose which `{name}`"),
                    format!("there's one for {types}"));
            }
            return err;
        };
        let recv = self.expr(cx, first, None);
        let given = Args { positional: rest.to_vec(), named: given.named, expected: given.expected, targs: given.targs, first: true };
        match self.chosen(idx, name, recv, first.span) {
            Some((i, recv)) => self.call_resolved(cx, i, name, Some(recv), &given, span),
            None => {
                for a in &given.positional {
                    self.expr(cx, a, None);
                }
                for a in &given.named {
                    self.expr(cx, a.value, None);
                }
                err
            }
        }
    }

    /// The function sharing `idx`'s name that takes `recv` first, with
    /// `recv` made to fit its first parameter. None after reporting none.
    pub(crate) fn chosen(&mut self, idx: usize, name: &str, recv: HExpr, span: Span) -> Option<(usize, HExpr)> {
        if recv.ty.has_error() {
            return None;
        }
        let Some(i) = self.pick(idx, &recv.ty) else {
            self.err(span, format!("no `{name}` takes {}", recv.ty.name()), format!("there's one for {}", self.overload_types(idx, "or")));
            return None;
        };
        let (_, p) = self.sigs[i].params[0].clone();
        if self.sigs[i].generics.is_empty() {
            return Some((i, self.fit(recv, &p, span, || format!("argument 1 of `{name}`"))));
        }
        let mut binding = vec![None; self.sigs[i].generics.len()];
        if !generic::unify(&p, &recv.ty, &mut binding) {
            self.err(span, format!("argument 1 of `{name}` is {}, but it must be {}", recv.ty.name(), p.name()), "");
            return None;
        }
        Some((i, recv))
    }

    /// Gives each function after the first sharing a name its own, since
    /// they're all C functions.
    pub(crate) fn name_overloads(&self, fns: &mut [HFn]) {
        for group in self.overloads.values() {
            for (n, &i) in group.iter().enumerate().skip(1) {
                fns[i].name = format!("{}__o{n}", fns[i].name);
            }
        }
    }

    /// Whether function `i` shares its name with others.
    pub(crate) fn overload_ok(&self, i: usize) -> bool {
        self.overloads.values().any(|g| g.contains(&i))
    }

    /// The functions a name that found function `idx` stands for.
    pub(crate) fn members(&self, idx: usize) -> Vec<usize> {
        self.overloads.get(&idx).cloned().unwrap_or_else(|| vec![idx])
    }

    /// Which of the functions sharing `idx`'s name takes a first argument
    /// of type `t`: the only one, for a name not shared.
    pub(crate) fn pick(&self, idx: usize, t: &Ty) -> Option<usize> {
        let Some(group) = self.overloads.get(&idx) else { return Some(idx) };
        let h = head(t)?;
        group.iter().copied().find(|&i| self.sigs[i].params.first().and_then(|(_, p)| head(p)).as_ref() == Some(&h))
    }

    /// "Circle or Square": the first-parameter types of the functions
    /// sharing `idx`'s name, joined by `word`, for a message.
    pub(crate) fn overload_types(&self, idx: usize, word: &str) -> String {
        let names: Vec<String> = self.members(idx).iter()
            .filter_map(|&i| self.sigs[i].params.first().map(|(_, t)| t.name())).collect();
        names.join(&format!(" {word} "))
    }
}

/// What tells functions sharing a name apart: the kind of their first
/// parameter's type. A generic type counts once, whatever its arguments.
/// None for a type parameter, which would take any type.
pub(crate) fn head(t: &Ty) -> Option<String> {
    Some(match t {
        Ty::Record(r) | Ty::Sum(r) => format!("type {}", r.id),
        Ty::Handle(h) => format!("handle {}", h.id),
        Ty::Array(_) => "array".into(),
        Ty::Map(..) => "map".into(),
        Ty::Tuple(_) => "tuple".into(),
        Ty::Opt(_) => "optional".into(),
        Ty::Fn(..) => "function".into(),
        Ty::Param(_) | Ty::Unit | Ty::Error | Ty::Errs(_) | Ty::Fail(..) => return None,
        other => other.name(),
    })
}
