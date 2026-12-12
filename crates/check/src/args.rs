//! Arguments by position and by name, and defaults (ADR 0055).

use super::*;

/// `label: value` in a call.
pub(crate) struct Named<'e> {
    pub label: &'e str,
    pub span: Span,
    pub value: &'e Expr,
}

/// A call's arguments: by position, then by name.
pub(crate) struct Args<'e> {
    pub positional: Vec<&'e Expr>,
    pub named: Vec<Named<'e>>,
}

impl Checker<'_> {
    /// Calls function `idx`. `recv`, already checked, is the first
    /// argument of a method call (`x.f(a)`). Arguments are evaluated in the
    /// order written; a parameter left out takes its default.
    pub(crate) fn call_resolved(&mut self, cx: &mut FnCx, idx: usize, name: &str, recv: Option<HExpr>,
        given: &Args, span: Span) -> (HExprKind, Ty) {
        let (args, named) = (given.positional.as_slice(), given.named.as_slice());
        let params = self.sigs[idx].params.clone();
        let skip = usize::from(recv.is_some());
        let mut slots: Vec<Option<usize>> = vec![None; params.len()];
        let mut ok = true;
        if skip + args.len() > params.len() {
            self.err(span, count_message(name, params.len() - skip, args.len(), skip == 1), "");
            ok = false;
        } else {
            for k in 0..args.len() {
                slots[skip + k] = Some(k);
            }
        }
        for (n, a) in named.iter().enumerate() {
            match params.iter().position(|(p, _)| p == a.label) {
                Some(j) if j < skip => {
                    self.err(a.span, format!("`{}` is the value before the dot", a.label), "");
                    ok = false;
                }
                Some(j) if slots[j].is_some() => {
                    self.err(a.span, format!("`{}` is given twice", a.label), "give each argument once");
                    ok = false;
                }
                Some(j) => slots[j] = Some(args.len() + n),
                None => {
                    let names = params[skip..].iter().map(|(p, _)| p.as_str());
                    let help = near_match(a.label, names.clone()).map(|m| format!("did you mean `{m}`?"))
                        .unwrap_or_else(|| format!("its parameters are {}", names.map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ")));
                    self.err(a.span, format!("`{name}` has no parameter `{}`", a.label), help);
                    ok = false;
                }
            }
        }
        let missing: Vec<usize> = (skip..params.len())
            .filter(|&j| slots[j].is_none() && !self.param_defaults.contains_key(&(idx, j))).collect();
        if ok && !missing.is_empty() {
            let has_defaults = (0..params.len()).any(|j| self.param_defaults.contains_key(&(idx, j)));
            if named.is_empty() && !has_defaults {
                self.err(span, count_message(name, params.len() - skip, args.len(), skip == 1), "");
            } else {
                let list = missing.iter().map(|&j| format!("`{}`", params[j].0)).collect::<Vec<_>>().join(", ");
                let add = missing.iter().map(|&j| format!("{}: …", params[j].0)).collect::<Vec<_>>().join(", ");
                self.err(span, format!("`{name}` needs {list}"), format!("add `{add}`"));
            }
            ok = false;
        }
        if !ok {
            for a in args {
                self.expr(cx, a, None);
            }
            for a in named {
                self.expr(cx, a.value, None);
            }
            return (HExprKind::Int(0), Ty::Error);
        }
        let sources: Vec<&Expr> = args.iter().copied().chain(named.iter().map(|a| a.value)).collect();
        let slot_of: Vec<usize> = (0..sources.len())
            .map(|k| slots.iter().position(|s| *s == Some(k)).expect("every argument has a slot")).collect();
        let mut checked = Vec::new();
        for (k, a) in sources.iter().enumerate() {
            let j = slot_of[k];
            let (pname, pty) = &params[j];
            let what = if k < args.len() { format!("argument {} of `{name}`", j + 1) } else { format!("argument `{pname}` of `{name}`") };
            checked.push(Some(self.arg_for(cx, a, pty, || what.clone())));
        }
        // Reordered named arguments are bound first, in the order written.
        // Function arguments have no effects and stay in place.
        let mut binds = Vec::new();
        if slot_of.windows(2).any(|w| w[0] > w[1]) {
            for (k, v) in checked.iter_mut().enumerate() {
                let ty = params[slot_of[k]].1.clone();
                if matches!(ty, Ty::Fn(..)) {
                    continue;
                }
                let value = v.take().expect("checked once");
                let local = self.declare(cx, "_argument", sources[k].span, ty.clone(), LocalKind::Var, false);
                cx.locals[local].used = true;
                // Bound for this call only: no source name refers to it.
                cx.scopes.last_mut().expect("a scope").retain(|&id| id != local);
                binds.push((local, value));
                *v = Some(HExpr { kind: HExprKind::Local(local), ty });
            }
        }
        let mut hargs: Vec<HExpr> = recv.into_iter().collect();
        for (j, slot) in slots.iter().enumerate().skip(skip) {
            hargs.push(match slot {
                Some(k) => checked[*k].take().expect("each argument used once"),
                None => {
                    let d = self.param_defaults[&(idx, j)];
                    HExpr { kind: HExprKind::Call(d, Vec::new()), ty: params[j].1.clone() }
                }
            });
        }
        let ty = self.call_ty(idx);
        if binds.is_empty() {
            return (HExprKind::Call(idx, hargs), ty);
        }
        let call = HExpr { kind: HExprKind::Call(idx, hargs), ty: ty.clone() };
        (HExprKind::Inline { binds, body: Box::new(call) }, ty)
    }

    /// The default for field `fi` of a constructor, as a call.
    pub(crate) fn field_default(&self, id: usize, tag: usize, fi: usize, ty: &Ty) -> Option<HExpr> {
        let &d = self.field_defaults.get(&(id, tag, fi))?;
        Some(HExpr { kind: HExprKind::Call(d, Vec::new()), ty: ty.clone() })
    }

    /// Links each parameter and field with a default to its hidden function,
    /// found by `lookup` in the declaring module.
    pub(crate) fn link_defaults<'a>(&mut self, fns: impl Iterator<Item = (usize, &'a ast::FnDecl, usize)>,
        types: impl Iterator<Item = (usize, &'a ast::TypeDecl, usize)>, lookup: impl Fn(usize, &str) -> Option<usize>) {
        use fastc_syntax::defaults::default_function;
        for (idx, f, module) in fns {
            for (j, _) in f.params.iter().enumerate().filter(|(_, p)| p.default.is_some()) {
                if let Some(d) = lookup(module, &default_function(&f.name, j)) {
                    self.param_defaults.insert((idx, j), d);
                }
            }
        }
        for (id, t, module) in types {
            let variants: Vec<(&str, &[ast::Param])> = match &t.body {
                ast::TypeBody::Record(fields) => vec![(t.name.as_str(), fields.as_slice())],
                ast::TypeBody::Sum(vs) => vs.iter().map(|v| (v.name.as_str(), v.fields.as_slice())).collect(),
            };
            for (tag, (owner, fields)) in variants.into_iter().enumerate() {
                for (fi, _) in fields.iter().enumerate().filter(|(_, p)| p.default.is_some()) {
                    if let Some(d) = lookup(module, &default_function(owner, fi)) {
                        self.field_defaults.insert((id, tag, fi), d);
                    }
                }
            }
        }
    }
}

fn count_message(name: &str, want: usize, given: usize, method: bool) -> String {
    let s = if want == 1 { "" } else { "s" };
    let were = if given == 1 { "was" } else { "were" };
    if method {
        format!("`{name}` takes {want} argument{s} after the receiver, but {given} {were} given")
    } else {
        format!("`{name}` takes {want} argument{s}, but {given} {were} given")
    }
}
