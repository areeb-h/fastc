//! Interfaces (ADR 0058, section 4b): constraints naming the functions a
//! type must have. A type satisfies one when functions of those names
//! take it first, found in its module or in the interface's.

use super::*;
use crate::args::Named;
use crate::generic::Target;

#[derive(Clone)]
pub(crate) struct IfaceFn {
    pub name: String,
    /// The parameters after `self`.
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub errs: Option<Vec<Ty>>,
}

#[derive(Clone)]
pub(crate) struct Iface {
    pub name: String,
    pub module: usize,
    pub fns: Vec<IfaceFn>,
    /// An operator constraint the compiler declares (ADR 0120), whose
    /// function's parameters and result are the type itself.
    pub op: Option<crate::operator::Op>,
}

impl Iface {
    /// Function `m` for type `t`: an operator's takes and gives `t`.
    pub(crate) fn fn_for(&self, m: usize, t: &Ty) -> IfaceFn {
        let mut f = self.fns[m].clone();
        if self.op.is_some() {
            f.params.iter_mut().for_each(|p| *p = t.clone());
            f.ret = t.clone();
        }
        f
    }
}

impl Checker<'_> {
    /// Resolves the functions interface `id` lists, in its module's scope.
    pub(crate) fn declare_interface(&mut self, id: usize, name: &str, fs: &[ast::InterfaceFn], module: usize) {
        let mut fns: Vec<IfaceFn> = Vec::new();
        for f in fs {
            if fns.iter().any(|g| g.name == f.name) {
                self.err(f.span, format!("`{}` is listed twice", f.name), "remove one of them");
                continue;
            }
            let params = f.params.iter().map(|p| self.resolve_type(&p.ty)).collect();
            let ret = f.ret.as_ref().map_or(Ty::Unit, |r| self.resolve_type(r));
            let errs = match &f.fails {
                Some(x) if x.errs.is_empty() => {
                    self.err(x.span, format!("`{}` must list the errors it can fail with", f.name), "an interface's errors can't be inferred: write `fails NotFound | Invalid`");
                    None
                }
                Some(x) => Some(self.error_set(x, &ret)),
                None => None,
            };
            fns.push(IfaceFn { name: f.name.clone(), params, ret, errs });
        }
        self.ifaces.insert(id, Iface { name: name.to_string(), module, fns, op: None });
    }

    /// The interface function `name` that type parameter `p`'s
    /// constraints give it: (interface, function).
    pub(crate) fn iface_method(&self, p: &TyParam, name: &str) -> Option<(usize, usize)> {
        p.ifaces.iter().find_map(|&i| self.ifaces.get(&i)?.fns.iter().position(|f| f.name == name).map(|m| (i, m)))
    }

    /// `x.area()` where `x`'s type is a type parameter with `Shape`: each
    /// copy calls the function its type satisfies `Shape` with.
    pub(crate) fn call_iface(&mut self, cx: &mut FnCx, recv: HExpr, target: (usize, usize), name: &str, args: (&[Expr], &[Named]), span: Span) -> (HExprKind, Ty) {
        let (iface, method) = target;
        let (args, named) = args;
        let f = self.ifaces[&iface].fn_for(method, &recv.ty);
        let wrong = if let Some(n) = named.first() {
            self.err(n.span, format!("`.{name}()` takes its arguments by position"), "an interface's function is called with its arguments in order");
            true
        } else if args.len() != f.params.len() {
            self.err(span, format!("`.{name}()` takes {} argument{}, but {} {} given", f.params.len(), if f.params.len() == 1 { "" } else { "s" },
                args.len(), if args.len() == 1 { "is" } else { "are" }), "");
            true
        } else {
            false
        };
        if wrong {
            for a in args {
                self.expr(cx, a, None);
            }
            for a in named {
                self.expr(cx, a.value, None);
            }
            return (HExprKind::Int(0), Ty::Error);
        }
        let ty = recv.ty.clone();
        let mut hargs = vec![recv];
        for (k, (a, p)) in args.iter().zip(&f.params).enumerate() {
            hargs.push(self.arg_for(cx, a, p, || format!("argument {} of `{name}`", k + 1)));
        }
        let base = self.sigs.len();
        let id = self.instances.id(base, Target::Method { iface, method }, vec![ty]);
        let result = match f.errs {
            Some(errs) => Ty::Fail(Box::new(f.ret), errs),
            None => f.ret,
        };
        (HExprKind::Call(id, hargs), result)
    }

    /// Whether `t` satisfies the interfaces type parameter `p` requires,
    /// recording the functions it does it with. Reports each one it
    /// doesn't, as needed by `owner`.
    pub(crate) fn satisfies_all(&mut self, t: &Ty, p: &TyParam, owner: &str, span: Span) -> bool {
        p.ifaces.iter().all(|&i| self.satisfies(t, i, owner, &p.name, span))
    }

    fn satisfies(&mut self, t: &Ty, iface: usize, owner: &str, param: &str, span: Span) -> bool {
        let Iface { name: iname, module, fns, op } = self.ifaces[&iface].clone();
        if let (Some(op), false) = (op, matches!(t, Ty::Param(_))) {
            return self.satisfies_op(t, op, owner, param, span);
        }
        if let Ty::Param(q) = t {
            if q.ifaces.contains(&iface) {
                return true;
            }
            self.err(span, format!("`{owner}` needs `{param}` to be {iname}, and `{}` isn't constrained to be", q.name),
                format!("add the constraint: `[{}: {iname}]`", q.name));
            return false;
        }
        for (m, f) in fns.iter().enumerate() {
            let mut found: Vec<usize> = self.own_functions(t, &f.name).into_iter()
                .chain(self.module_fns.get(module).and_then(|fs| fs.get(&f.name)).map(|&i| self.members(i)).unwrap_or_default())
                .filter(|&i| self.fits_iface(i, t, f)).collect();
            found.sort_unstable();
            found.dedup();
            match found.as_slice() {
                [i] => {
                    self.impls.insert((iface, m, t.clone()), *i);
                }
                [] => {
                    let shape = std::iter::once(t.name()).chain(f.params.iter().map(Ty::name)).collect::<Vec<_>>().join(", ");
                    let ret = if f.ret == Ty::Unit { String::new() } else { format!(" -> {}", f.ret.name()) };
                    let wanted = format!("fn {}({shape}){ret}", f.name);
                    let near = self.own_functions(t, &f.name).into_iter()
                        .chain(self.module_fns.get(module).and_then(|fs| fs.get(&f.name)).map(|&i| self.members(i)).unwrap_or_default())
                        .find(|&i| self.sigs[i].params.first().is_some_and(|(_, p)| p == t));
                    let private = match t {
                        Ty::Record(r) | Ty::Sum(r) => self.type_modules.get(r.id).and_then(|&m| self.module_fns.get(m)?.get(&f.name))
                            .map(|&i| self.members(i)).unwrap_or_default().into_iter().any(|i| self.fits_iface(i, t, f)),
                        _ => false,
                    };
                    let help = match (near, t) {
                        _ if private => format!("its `{}` isn't exported: write `export fn {}`, so code outside its module can use it", f.name, f.name),
                        (Some(i), _) => format!("its `{}` is `{}`, which isn't `{wanted}`", f.name, self.signature_text(i, &f.name)),
                        (None, Ty::Record(_) | Ty::Sum(_) | Ty::Handle(_)) => format!("write it in the module that declares {}, or in `{iname}`'s", t.name()),
                        (None, _) => format!("write it in the module that declares `{iname}`"),
                    };
                    self.err(span, format!("`{owner}` needs `{param}` to be {iname}, and {} isn't: there's no `{wanted}`", t.name()), help);
                    return false;
                }
                _ => {
                    self.err(span, format!("{} has two functions `{}` for `{iname}`: one in its own module and one in `{iname}`'s", t.name(), f.name),
                        "keep one of them, so the answer doesn't depend on which is imported");
                    return false;
                }
            }
        }
        true
    }

    /// `fn area(Circle) -> int`: function `i`'s signature, for a message.
    pub(crate) fn signature_text(&self, i: usize, name: &str) -> String {
        let sig = &self.sigs[i];
        let ps = sig.params.iter().map(|(_, t)| t.name()).collect::<Vec<_>>().join(", ");
        let ret = match self.call_ty(i) {
            Ty::Unit => String::new(),
            Ty::Fail(ok, errs) if *ok == Ty::Unit => format!(" fails {}", Ty::Errs(errs).name()),
            t => format!(" -> {}", t.name()),
        };
        format!("fn {name}({ps}){ret}")
    }

    /// The exported functions named `name` of the module declaring `t`.
    fn own_functions(&self, t: &Ty, name: &str) -> Vec<usize> {
        let table = match t {
            Ty::Record(r) | Ty::Sum(r) => self.type_methods.get(&r.id),
            Ty::Handle(h) => self.handle_methods.get(&h.id),
            _ => None,
        };
        table.and_then(|m| m.get(name)).map(|&i| self.members(i)).unwrap_or_default()
    }

    /// Whether function `i` is interface function `f` for type `t`: `t`
    /// first, then the same parameters and result, failing with no error
    /// `f` doesn't list.
    fn fits_iface(&self, i: usize, t: &Ty, f: &IfaceFn) -> bool {
        let sig = &self.sigs[i];
        let Some(((_, first), rest)) = sig.params.split_first() else { return false };
        let errs_fit = match (&sig.errs, &f.errs) {
            (None, _) => true,
            (Some(e), Some(listed)) => e.iter().all(|x| listed.contains(x)),
            (Some(_), None) => false,
        };
        sig.generics.is_empty() && first == t && rest.len() == f.params.len()
            && rest.iter().zip(&f.params).all(|((_, a), b)| a == b) && sig.ret == f.ret && errs_fit
    }

    /// Checks the conformance that types named in declarations needed,
    /// now that every function is known; types named later, in bodies,
    /// are checked where they are named.
    pub(crate) fn check_pending_conformance(&mut self) {
        for (t, p, owner, span, module) in self.pending_conformance.take().unwrap_or_default() {
            self.current_module = module;
            self.satisfies_all(&t, &p, &owner, span);
        }
        self.current_module = 0;
    }
}
