//! Function calls, methods and UFCS.

use super::*;
use crate::args::{Args, Named};

/// The called name of a call expression, as written: `name[targs]`.
pub(crate) struct Callee<'a> {
    pub name: &'a str,
    pub name_span: Span,
    pub targs: &'a [TypeExpr],
}

impl Checker<'_> {
    pub(crate) fn call(&mut self, cx: &mut FnCx, callee: Callee, args: &[ast::Arg], span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let Callee { name, name_span, targs } = callee;
        let err = (HExprKind::Int(0), Ty::Error);
        // `xs[i](1)` reads like a call with a type argument, but `xs` is a
        // value that isn't a function: it indexes, and the element is
        // called (ADR 0133). So does a constant's.
        if let (Some(id), false) = (self.lookup(cx, name), targs.is_empty()) {
            if !matches!(cx.locals[id].ty, Ty::Fn(..) | Ty::Error) {
                cx.locals[id].used = true;
                let base = HExpr { kind: HExprKind::Local(id), ty: cx.locals[id].ty.clone() };
                return self.call_indexed(cx, base, name_span.start as usize, targs, args, span);
            }
        }
        if let (None, false, Some(&g)) = (self.lookup(cx, name), targs.is_empty(), self.const_index.get(name)) {
            let base = self.const_expr(g);
            return self.call_indexed(cx, base, name_span.start as usize, targs, args, span);
        }
        let targs = self.explicit_targs(targs);
        // Only a function declared with `fn` takes type arguments.
        let declared = self.lookup(cx, name).is_none() && !self.extern_index.contains_key(name)
            && self.fn_index.contains_key(name) && !BUILTIN_FNS.contains(&name);
        if let (Some((_, at)), false) = (&targs, declared) {
            let help = if self.ctors.contains_key(name) || name.contains('.') {
                "a constructor takes its type arguments from its fields, or from where the value goes: `p: Page[int] = Page(items: [])`"
            } else {
                "only a function declared with `fn` and type parameters takes them"
            };
            self.err(*at, format!("`{name}` takes no type arguments here"), help);
            // A local function value called with them is still read.
            if let Some(id) = self.lookup(cx, name) {
                cx.locals[id].used = true;
            }
            for a in args {
                self.expr(cx, &a.value, None);
            }
            return err;
        }
        if let Some(&(id, tag)) = self.ctors.get(name) {
            return self.construct(cx, id, tag, args, span, expected);
        }
        if name.contains('.') {
            return self.qualified_construct(cx, name, name_span, args, span, expected);
        }
        if let (false, Some(help)) = (self.fn_index.contains_key(name), self.ctor_elsewhere_help(name)) {
            for a in args {
                self.expr(cx, &a.value, None);
            }
            self.err(name_span, format!("`{name}` is not in scope here"), help);
            return err;
        }
        let unknown = self.lookup(cx, name).is_none()
            && !self.extern_index.contains_key(name)
            && !self.fn_index.contains_key(name)
            && !BUILTIN_FNS.contains(&name);
        if let Some((message, help)) = self.renamed_variant(name, None).filter(|_| unknown) {
            for a in args {
                self.expr(cx, &a.value, None);
            }
            self.err(name_span, message, help);
            return err;
        }
        // Functions declared with `fn` take arguments by name too (ADR 0055).
        // An unknown name's labels are read here; the error says it's unknown.
        let named_ok = unknown || (self.lookup(cx, name).is_none() && !self.extern_index.contains_key(name) && self.fn_index.contains_key(name));
        let mut by_position = true;
        let mut named = Vec::new();
        let mut positional = Vec::new();
        for a in args {
            match &a.label {
                Some((label, at)) if named_ok && !a.spread => named.push(Named { label, span: *at, value: &a.value }),
                None if !a.spread && named.is_empty() => positional.push(&a.value),
                None if !a.spread => {
                    self.err(a.value.span, "an argument by position can't follow a named one", "put the arguments by position first");
                    by_position = false;
                }
                _ => {
                    let at = a.label.as_ref().map(|(_, s)| *s).unwrap_or(a.value.span);
                    let why = if a.spread {
                        "`...` is for building records"
                    } else if self.lookup(cx, name).is_some() {
                        "a function value takes its arguments by position"
                    } else if self.extern_index.contains_key(name) {
                        "a C function takes its arguments by position"
                    } else {
                        "built-in functions take their arguments by position"
                    };
                    self.err(at, format!("`{name}` takes its arguments by position"), why);
                    by_position = false;
                }
            }
        }
        let given = Args { positional, named, expected: expected.cloned(), targs: targs.clone(), first: false };
        let (args, named) = (&given.positional, &given.named);
        if !by_position {
            for a in args {
                self.expr(cx, a, None);
            }
            for a in named {
                self.expr(cx, a.value, None);
            }
            return err;
        }
        if let Some(f) = self.lookup(cx, name).filter(|&id| matches!(cx.locals[id].ty, Ty::Fn(..))) {
            if self.specialized_param(cx, f) {
                return self.call_param(cx, f, args, span);
            }
            cx.locals[f].used = true;
            let ty = cx.locals[f].ty.clone();
            return self.call_value(cx, HExpr { kind: HExprKind::Local(f), ty }, &format!("`{name}`"), args, span);
        }
        // A local whose value was refused: what was wrong is reported.
        if let Some(f) = self.lookup(cx, name).filter(|&id| cx.locals[id].ty == Ty::Error) {
            cx.locals[f].used = true;
            for a in args {
                self.expr(cx, a, None);
            }
            return err;
        }
        // A function named like a builtin is refused where it's declared;
        // calls still mean the builtin, so nothing more follows from it.
        let builtin = BUILTIN_FNS.contains(&name);
        if let Some(&idx) = self.extern_index.get(name).filter(|_| !builtin) {
            return self.extern_call(cx, idx, args, span);
        }
        if let Some(&idx) = self.fn_index.get(name).filter(|_| !builtin) {
            if let Some(method) = self.route_method(idx) {
                return self.route_call(cx, idx, method, name, &given, span);
            }
            if self.overloads.contains_key(&idx) {
                return self.call_overloaded(cx, idx, name, given, span);
            }
            return self.call_resolved(cx, idx, name, None, &given, span);
        }
        if name == "panic" {
            if args.len() != 1 {
                self.err(span, "`panic` takes one message", "`panic(\"why it can't go on\")`");
                for a in args {
                    self.expr(cx, a, None);
                }
                return err;
            }
            let is_assert = self.files[self.current_module].text
                .get(name_span.start as usize..name_span.end as usize)
                .is_some_and(|s| s == "assert");
            if is_assert {
                // One that shows no value is checked as any message.
                if let ExprKind::Str(parts) = &args[0].kind {
                    if parts.iter().any(|p| matches!(p, StrPart::Hole(..))) {
                        let v = self.check_assert_panic_message(cx, parts);
                        return (HExprKind::Builtin(Builtin::Panic, vec![v]), Ty::Unit);
                    }
                }
            }
            let v = self.expr(cx, args[0], Some(&Ty::Str));
            let v = self.fit(v, &Ty::Str, args[0].span, || "`panic` takes a message".into());
            if !v.ty.has_error() {
                self.check_panic_holes(cx, args[0], &v);
            }
            return (HExprKind::Builtin(Builtin::Panic, vec![v]), Ty::Unit);
        }
        if name == "print" || name == "eprint" {
            let mut hargs = Vec::new();
            for a in args {
                let v = self.expr(cx, a, None);
                self.printable(&v, a.span);
                hargs.push(v);
            }
            let out = if name == "print" { crate::hir::Out::Stdout } else { crate::hir::Out::Stderr };
            return (HExprKind::Builtin(Builtin::Print(out), hargs), Ty::Unit);
        }
        for a in args {
            self.expr(cx, a, None);
        }
        for a in named {
            self.expr(cx, a.value, None);
        }
        let help = match name {
            "println" | "printf" | "puts" | "echo" | "log" | "console" | "printLn" => "use `print(…)`".to_string(),
            "eprintln" | "eprintf" | "stderr" | "print_err" | "printErr" | "warn" => "use `eprint(…)`, which writes the line to stderr".to_string(),
            "len" | "length" | "size" | "count" => "it's a method: `xs.count()`".to_string(),
            "sum" | "abs" | "sqrt" | "push" | "pop" => format!("`{name}` is a method: `x.{name}()`"),
            "min" | "max" | "wrapping_add" | "wrapping_sub" | "wrapping_mul" => format!("`{name}` is a method: `a.{name}(b)`"),
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "atan2" | "sinh" | "cosh" | "tanh" | "exp" | "exp2" | "ln" | "log2" | "log10" | "pow" | "cbrt"
            | "hypot" | "fma" | "copysign" | "is_nan" | "is_finite" | "is_inf" => format!("`{name}` is in std.math: `import std.math.{{{name}}}`"),
            "int" | "Int" | "parseInt" => "convert with `x.to_int()`".to_string(),
            "float" | "Float" | "parseFloat" => "convert with `x.to_float()`".to_string(),
            "str" | "string" | "String" | "toString" | "to_string" => "use interpolation: \"{x}\"".to_string(),
            _ if self.sql.predicates.contains_key(&(self.current_module, name.to_string())) =>
                format!("`{name}` is a predicate, which isn't a value: splice it into a `sql` block with `@{{{name}(…)}}`"),
            _ => {
                let mut cands: Vec<&str> = self.fn_index.keys().map(|s| s.as_str()).collect();
                cands.extend(BUILTIN_FNS);
                Self::std_import_help(name, false).or_else(|| Self::std_import_help(name, true))
                    .or_else(|| near_match(name, cands).map(|m| format!("did you mean `{m}`?"))).unwrap_or_default()
            }
        };
        self.err(name_span, format!("`{name}` is not a known function"), help);
        err
    }

    /// The exported functions of every module that declares a type named in
    /// `ty`: `[Route]` and `Route?` reach `Route`'s module.
    pub(crate) fn owning_modules(&self, ty: &Ty) -> Vec<&HashMap<String, usize>> {
        let mut out = Vec::new();
        let mut stack = vec![ty];
        while let Some(t) = stack.pop() {
            match t {
                Ty::Record(r) | Ty::Sum(r) => out.extend(self.type_methods.get(&r.id)),
                Ty::Handle(h) => out.extend(self.handle_methods.get(&h.id)),
                Ty::Array(e) | Ty::Opt(e) => stack.push(e),
                Ty::Map(k, v) => stack.extend([&**k, &**v]),
                Ty::Tuple(ts) => stack.extend(ts),
                _ => {}
            }
        }
        out
    }

    /// Whether every function `.name()` could call on a receiver of type
    /// `t` (the call's expected type) returns its first parameter's type
    /// and takes `t` there: `[get("/a", list)].same_origin()` in a
    /// `-> [Route[Db, Missing]]` function is a table of that type, which
    /// says what `list`'s route can fail with.
    fn returns_receiver(&self, name: &str, t: &Ty) -> bool {
        let mut found: Vec<usize> = self.fn_index.get(name).map(|&i| self.members(i)).unwrap_or_default();
        found.extend(self.owning_modules(t).iter().filter_map(|m| m.get(name).copied()).flat_map(|i| self.members(i)));
        let takes = |i: &usize| self.sigs[*i].params.first()
            .is_some_and(|(_, p)| generic::unify(p, t, &mut vec![None; self.sigs[*i].generics.len()]));
        found.retain(takes);
        !found.is_empty() && found.iter().all(|&i| self.sigs[i].params[0].1 == self.sigs[i].ret)
    }

    /// `recv.name(args…)`; `method` is the name and its span.
    /// `args` holds the arguments by position and by name.
    pub(crate) fn method(&mut self, cx: &mut FnCx, recv: &Expr, method: (&str, Span, &[TypeExpr]), args: (&[Expr], &[(String, Span, Expr)]),
        span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let (name, name_span, written) = method;
        let (args, named) = args;
        let err = (HExprKind::Int(0), Ty::Error);
        // Resolved where a function takes them, so that `r.items[i](1)`,
        // which indexes, doesn't read `i` as a type.
        let given_targs = !written.is_empty();
        let named: Vec<Named> = named.iter().map(|(label, span, value)| Named { label, span: *span, value }).collect();
        if let ExprKind::Name(alias) = &recv.kind {
            if self.lookup(cx, alias).is_none() {
                if let Some(scope) = self.modules.get(alias) {
                    if let Some(&idx) = scope.fns.get(name) {
                        let targs = self.explicit_targs(written);
                        // std.property's `generate`, for a property's parameter (ADR 0101).
                        if let (true, Some((tys, _))) = (self.is_known(idx, crate::builtins::Known::Generate), &targs) {
                            if !tys.iter().zip(written).all(|(t, w)| self.generated(t, w.span())) {
                                return err;
                            }
                        }
                        let given = Args { positional: args.iter().collect(), named, expected: expected.cloned(), targs, first: false };
                        if let Some(method) = self.route_method(idx) {
                            return self.route_call(cx, idx, method, &format!("{alias}.{name}"), &given, span);
                        }
                        if self.overloads.contains_key(&idx) {
                            return self.call_overloaded(cx, idx, &format!("{alias}.{name}"), given, span);
                        }
                        return self.call_resolved(cx, idx, &format!("{alias}.{name}"), None, &given, span);
                    }
                    if let (true, Some(&g)) = (given_targs, scope.consts.get(name)) {
                        let base = self.const_expr(g);
                        return self.call_indexed(cx, base, span.start as usize, written, &by_position(args, &named), span);
                    }
                    let help = self.not_exported_help(alias, name);
                    self.err(name_span, format!("module `{alias}` has no exported function `{name}`"), help);
                    for a in args {
                        self.expr(cx, a, None);
                    }
                    return err;
                }
            }
        }
        if byte_order::WRITES.contains(&name) && !given_targs {
            if let Some(result) = self.byte_write(cx, recv, name, args, span) {
                return result;
            }
        }
        if matches!(name, "push" | "pop" | "append" | "truncate") && Self::is_place(recv) && !given_targs {
            if let Some(result) = self.push_pop(cx, recv, name, args, span) {
                return result;
            }
        }
        if name == "sort" && named.is_empty() && Self::is_place(recv) && !given_targs {
            if let Some(result) = self.array_sort(cx, recv, args, span) {
                return result;
            }
        }
        if name == "remove" && Self::is_place(recv) && !given_targs {
            if let Some(result) = self.map_remove(cx, recv, args, span) {
                return result;
            }
        }
        // `[0].repeat(n)` has its receiver's type, so `buf: [byte] = …`
        // makes the 0 a byte; so does a call of a function returning its
        // first parameter's type, as `same_origin([…])` gives its argument
        // the type it's expected to have.
        let hint = expected.filter(|t| (name == "repeat" && matches!(t, Ty::Array(_))) || self.returns_receiver(name, t)).cloned();
        // `[get("/a", list)].through(signed_in)`: routes taking what the
        // guard makes, failing as the table it's expected to make does.
        let hint = hint.or_else(|| match (args, named.is_empty()) {
            ([guard], true) if self.names_through(name, expected) => self.through_table(cx, guard, expected),
            _ => None,
        });
        let r = if name == "through" { self.through_expr(cx, recv, hint, expected) } else { self.expr(cx, recv, hint.as_ref()) };
        if r.ty.has_error() {
            for a in args {
                self.expr(cx, a, None);
            }
            return err;
        }
        let rty = r.ty.clone();
        if written.len() == 1 && crate::table::KEY_OPERATIONS.contains(&name) {
            if let Some(result) = self.key_operation(cx, &r, (name, written), (args, &named), span, expected) {
                return result;
            }
        }
        if let Some(target) = match &rty { Ty::Param(p) => self.iface_method(p, name), _ => None }.filter(|_| !given_targs) {
            return self.call_iface(cx, r, target, name, (args, &named), span);
        }
        // A generic function's first parameter takes the receiver when it unifies.
        let takes = |c: &Self, i: usize| c.sigs[i].params.first().is_some_and(|(_, t)|
            generic::unify(t, &rty, &mut vec![None; c.sigs[i].generics.len()]) && !matches!(t, Ty::Opt(_)) == !matches!(rty, Ty::Opt(_)));
        // A name several functions share stands for each of them (ADR 0058).
        let visible = self.fn_index.get(name).map(|&i| self.members(i)).unwrap_or_default().into_iter().find(|&i| takes(self, i));
        let found: Vec<usize> = self.owning_modules(&rty).iter().filter_map(|m| m.get(name).copied()).collect();
        let mut owned: Vec<usize> = found.into_iter().flat_map(|i| self.members(i)).filter(|&i| takes(self, i)).collect();
        owned.sort_unstable();
        owned.dedup();
        if owned.len() > 1 {
            self.err(name_span, format!("`.{name}()` is defined for {} by more than one module", rty.name()),
                format!("call the one you mean through its module: `module.{name}(x, …)`"));
            return err;
        }
        let ufcs = match (owned.first().copied(), visible) {
            (Some(a), Some(b)) if a != b => {
                self.err(name_span, format!("`.{name}()` could be {}'s own `{name}` or the `{name}` visible here", rty.name()),
                    format!("call the one you mean as a function: `{name}(x, …)`, or through its module"));
                return err;
            }
            (Some(a), _) => Some(a),
            (None, b) => b,
        };
        // Only a function declared with `fn`, reached by UFCS, takes type
        // arguments; builtin methods don't.
        match (given_targs, ufcs) {
            (true, Some(idx)) => {
                let targs = self.explicit_targs(written);
                let given = Args { positional: args.iter().collect(), named, expected: expected.cloned(), targs, first: false };
                return self.call_resolved(cx, idx, name, Some(r), &given, span);
            }
            (true, None) => {
                let (first, last) = (&written[0], &written[written.len() - 1]);
                // `r.items[i](1)`: a field that isn't a function, indexed.
                if let Some((i, t)) = self.field_lookup(&rty, name).filter(|(_, t)| !matches!(t, Ty::Fn(..))) {
                    let t = if self.hidden_fields(&rty, name_span) { Ty::Error } else { t };
                    let base = HExpr { kind: HExprKind::Field(Box::new(r), i), ty: t };
                    return self.call_indexed(cx, base, span.start as usize, written, &by_position(args, &named), span);
                } else {
                    let at = Span { start: first.span().start.saturating_sub(1), end: last.span().end + 1 };
                    self.err(at, format!("`.{name}()` takes no type arguments"), "only a function declared with `fn` and type parameters takes them");
                }
                for a in args {
                    self.expr(cx, a, None);
                }
                return err;
            }
            _ => {}
        }
        if ufcs.is_none() {
            let parts: Vec<_> = args.iter().map(|value| decimal::Part { label: None, value })
                .chain(named.iter().map(|n| decimal::Part { label: Some((n.label, n.span)), value: n.value })).collect();
            if let Some(result) = self.decimal_method(cx, r.clone(), name, &parts, span) {
                return result;
            }
        }
        if let Some(n) = named.first().filter(|_| ufcs.is_none()) {
            self.err(n.span, format!("`.{name}()` takes its arguments by position"), "names are for functions declared with `fn`");
            for a in args {
                self.expr(cx, a, None);
            }
            for a in &named {
                self.expr(cx, a.value, None);
            }
            return err;
        }
        if rty.is_integer() && matches!(name, "to" | "wrap") {
            return self.int_convert(r, name, args, span);
        }
        if name == "copy" && ufcs.is_none() {
            return self.copy_method(cx, r, args, span);
        }
        if let (Ty::Array(_), "push" | "pop" | "append" | "truncate") | (Ty::Str, "push") | (Ty::Map(..), "remove") = (&rty, name) {
            let what = match rty {
                Ty::Str => "string",
                Ty::Map(..) => "map",
                _ => "array",
            };
            self.err(recv.span, format!("`.{name}()` changes its {what}, so it needs a variable"), format!("bind it first: `mut x = …` then `x.{name}(…)`"));
            return err;
        }
        if let (Ty::Array(_), "sort", None) = (&rty, name, ufcs) {
            self.err(recv.span, "`.sort()` changes its array, so it needs a variable", "bind it first: `mut x = …` then `x.sort()`; `xs.sort_by(x => x)` gives a sorted copy");
            return err;
        }
        if let Some(result) = self.map_method(cx, r.clone(), name, args, span) {
            return result;
        }
        if let Some(result) = self.byte_read(cx, r.clone(), name, args, span) {
            return result;
        }
        // `xs.first()`, `xs.last()` and `xs.flatten()` (ADR 0108), unless a
        // function of that name takes the receiver: route tables keep
        // std.http's `flatten`, and a program's own come first.
        if let (Ty::Array(elem), "first" | "last" | "flatten", None) = (&rty, name, ufcs) {
            if !args.is_empty() {
                self.err(span, format!("`.{name}()` takes no arguments"), match name {
                    "flatten" => "like `[[1], [2, 3]].flatten()`, which gives `[1, 2, 3]`",
                    _ => "it gives the element, or none when the array is empty",
                });
                return err;
            }
            let elem = (**elem).clone();
            if name == "flatten" {
                let Ty::Array(inner) = &elem else {
                    self.err(name_span, format!("`.flatten()` joins an array of arrays; this is {}", rty.name()), "it takes `[[T]]` and gives `[T]`");
                    return err;
                };
                let ty = Ty::Array(inner.clone());
                return (HExprKind::Builtin(Builtin::Flatten, vec![r]), ty);
            }
            if let Ty::Opt(_) = elem {
                self.err(name_span, format!("`.{name}()` on {} would give {}?, where none could mean an empty array or a none element", rty.name(), elem.name()),
                    format!("check the count and index: `if xs.count() > 0 {{ x = xs[{}] }}`", if name == "first" { "0" } else { "-1" }));
                return err;
            }
            // The array once, then its element if it has one: `xs[0]` or
            // `xs[-1]`, which can't fail after the count is checked.
            let arr = self.hidden(cx, "_xs", rty.clone());
            let local = HExpr { kind: HExprKind::Local(arr), ty: rty.clone() };
            let count = HExpr { kind: HExprKind::Builtin(Builtin::ArrCount, vec![local.clone()]), ty: Ty::Int };
            let any = HExpr { kind: HExprKind::Cmp(Cmp::Gt, Box::new(count), Box::new(HExpr { kind: HExprKind::Int(0), ty: Ty::Int })), ty: Ty::Bool };
            let (at, from_end) = if name == "first" { (0, false) } else { (-1, true) };
            let element = HExpr { kind: HExprKind::Index { arr: Box::new(local), index: Box::new(HExpr { kind: HExprKind::Int(at), ty: Ty::Int }), from_end }, ty: elem.clone() };
            let opt = Ty::Opt(Box::new(elem));
            let pick = HExpr {
                kind: HExprKind::IfElse(Box::new(any), Box::new(HExpr { kind: HExprKind::Some(Box::new(element)), ty: opt.clone() }), Box::new(HExpr { kind: HExprKind::None, ty: opt.clone() })),
                ty: opt.clone(),
            };
            return (HExprKind::Inline { binds: vec![(arr, r)], body: Box::new(pick), at: At::NONE }, opt);
        }
        if let (Ty::Array(_), "take") = (&rty, name) {
            if args.len() != 1 {
                self.err(span, "`.take()` takes how many elements to keep", "");
                return err;
            }
            let n = self.arg_for(cx, &args[0], &Ty::Int, || "argument 1 of `.take()`".into());
            return (HExprKind::Builtin(Builtin::Take, vec![r, n]), rty);
        }
        if let (Ty::Array(_), "repeat") = (&rty, name) {
            if args.len() != 1 {
                self.err(span, "`.repeat()` takes how many times to repeat the array", "like `[0].repeat(n)` for n zeros");
                return err;
            }
            let n = self.arg_for(cx, &args[0], &Ty::Int, || "argument 1 of `.repeat()`".into());
            return (HExprKind::Builtin(Builtin::ArrayRepeat, vec![r, n]), rty);
        }
        if let (Ty::Array(elem), "contains") = (&rty, name) {
            if args.len() != 1 {
                self.err(span, "`.contains()` takes the value to look for", "like `xs.contains(x)` or `x in xs`");
                return err;
            }
            let elem = (**elem).clone();
            let x = self.arg_for(cx, &args[0], &elem, || "argument 1 of `.contains()`".into());
            if let Some((msg, help)) = self.eq_refusal(&elem, "==") {
                self.err(span, msg, help);
                return err;
            }
            return (HExprKind::Builtin(Builtin::ArrContains, vec![r, x]), Ty::Bool);
        }
        if (rty.is_integer() || matches!(rty, Ty::Float | Ty::Decimal(_))) && matches!(name, "min" | "max") {
            if args.len() != 1 {
                self.err(span, format!("`.{name}()` takes the other value"), format!("like `a.{name}(b)`"));
                return err;
            }
            let other = self.arg_for(cx, &args[0], &rty, || format!("argument 1 of `.{name}()`"));
            let b = if name == "min" { Builtin::Min } else { Builtin::Max };
            return (HExprKind::Builtin(b, vec![r, other]), rty);
        }
        if rty.is_integer() && matches!(name, "wrapping_add" | "wrapping_sub" | "wrapping_mul") {
            if args.len() != 1 {
                self.err(span, format!("`.{name}()` takes the other value"), format!("like `a.{name}(b)`"));
                return err;
            }
            let other = self.arg_for(cx, &args[0], &rty, || format!("argument 1 of `.{name}()`"));
            let b = Builtin::Wrapping(match name {
                "wrapping_add" => Wrap::Add,
                "wrapping_sub" => Wrap::Sub,
                _ => Wrap::Mul,
            });
            return (HExprKind::Builtin(b, vec![r, other]), rty);
        }
        if self.text_method(&rty, name).is_some() {
            return self.text_call(cx, r, name, args, span).expect("a text method");
        }
        if let (Ty::Array(elem), true) = (&rty, lambda::EACH_METHODS.contains(&name)) {
            let elem = (**elem).clone();
            return self.each(cx, r, &elem, name, args, span);
        }
        let simple = simple_method(&rty, name);
        if let Some((b, ty)) = simple {
            if !args.is_empty() {
                self.err(span, format!("`.{name}()` takes no arguments"), "");
                return err;
            }
            return (HExprKind::Builtin(b, vec![r]), ty);
        }
        // A field or part holding a function: `r.handler(req)` calls it,
        // where the field may be read.
        if let Ty::Record(_) | Ty::Tuple(_) = &rty {
            if let Some((i, ty @ Ty::Fn(..))) = self.field_lookup(&rty, name) {
                if self.hidden_fields(&rty, name_span) {
                    for a in args {
                        self.expr(cx, a, None);
                    }
                    return err;
                }
                let args: Vec<&Expr> = args.iter().collect();
                return self.call_value(cx, HExpr { kind: HExprKind::Field(Box::new(r), i), ty }, &format!("`.{name}`"), &args, span);
            }
        }
        if let (Ty::Tuple(_), None, Some((_, t))) = (&rty, ufcs, self.field_lookup(&rty, name)) {
            self.err(name_span, format!("this is {}, not a function", t.name()), "only a function can be called");
            for a in args {
                self.expr(cx, a, None);
            }
            return err;
        }
        // UFCS: `x.f(a)` calls a free function `f(x, a)` whose first parameter is x's type.
        if let Some(idx) = ufcs {
            let given = Args { positional: args.iter().collect(), named, expected: expected.cloned(), targs: None, first: false };
            return self.call_resolved(cx, idx, name, Some(r), &given, span);
        }
        for a in args {
            self.expr(cx, a, None);
        }
        if let Ty::Param(p) = &rty {
            let hint = self.ifaces.iter().filter(|(_, i)| i.fns.iter().any(|f| f.name == name)).min_by_key(|(id, _)| **id).map(|(_, i)| i.name.clone());
            let help = match hint {
                Some(i) => format!("a type parameter has only what its constraints give: `[{}: {i}]` gives `.{name}()`", p.name),
                None => "a type parameter has only what its constraints give".to_string(),
            };
            self.err(name_span, format!("{} has no method `{name}`", p.name), help);
            return err;
        }
        let mut methods: Vec<&str> = methods_of(&rty).to_vec();
        // Functions that work as methods: the type's module's, and those visible
        // here; not generic ones that take any type first.
        let any_first = |c: &Self, i: usize| matches!(c.sigs[i].params.first(), Some((_, Ty::Param(_))));
        let own: Vec<_> = self.owning_modules(&rty).into_iter().flat_map(|m| m.iter()).collect();
        let mut extra: Vec<&str> = own.into_iter().chain(self.fn_index.iter())
            .filter(|(n, &i)| !fastc_syntax::defaults::is_default_function(n) && !fastc_syntax::testing::is_test_function(n) && takes(self, i) && !any_first(self, i))
            .map(|(n, _)| n.as_str()).collect();
        extra.sort_unstable();
        extra.dedup();
        methods.extend(extra);
        // `[a, b].mount(…)`: the method is one array's, so they're joined first.
        let on_flat = match &rty {
            Ty::Array(inner) if matches!(**inner, Ty::Array(_)) => {
                let takes_inner = |c: &Self, i: usize| c.sigs[i].params.first().is_some_and(|(_, t)|
                    generic::unify(t, inner, &mut vec![None; c.sigs[i].generics.len()]));
                let named: Vec<usize> = self.fn_index.get(name).copied().into_iter()
                    .chain(self.owning_modules(inner).iter().filter_map(|m| m.get(name).copied()))
                    .flat_map(|i| self.members(i)).collect();
                methods_of(inner).contains(&name) || named.into_iter().any(|i| takes_inner(self, i))
            }
            _ => false,
        };
        let help = match name {
            _ if on_flat => format!("`.{name}` takes one array: join these first, `.flatten().{name}(…)`"),
            _ if matches!(rty, Ty::Map(..)) && map::map_help(name).is_some() => map::map_help(name).unwrap().to_string(),
            "len" | "length" | "size" => "use `.count()`".to_string(),
            "concat" | "extend" | "push_all" if matches!(rty, Ty::Array(_)) => "use `.append(xs)`".to_string(),
            "append" | "push_back" | "add" | "concat" => "use `.push(x)`".to_string(),
            "substring" | "substr" | "slice" if rty == Ty::Str => "use a slice: `s[a..b]`".to_string(),
            "strip" | "trimmed" if rty == Ty::Str => "use `.trim()`".to_string(),
            "index_of" | "indexOf" | "index" | "position" if rty == Ty::Str => "use `.find(x)`, which gives an `int?`".to_string(),
            "last_index_of" | "lastIndexOf" | "rfind" if rty == Ty::Str => "use `.find_last(x)`".to_string(),
            "replace_first" | "replaceFirst" | "replace_all" | "replaceAll" if rty == Ty::Str => "`.replace(old, new)` replaces every occurrence".to_string(),
            "to_lower" | "toLowerCase" | "lowercase" if rty == Ty::Str => "use `.lower()`".to_string(),
            "to_upper" | "toUpperCase" | "uppercase" if rty == Ty::Str => "use `.upper()`".to_string(),
            "to_ascii_lowercase" | "ascii_lowercase" if rty == Ty::Str => "use `.ascii_lower()`".to_string(),
            "to_ascii_uppercase" | "ascii_uppercase" if rty == Ty::Str => "use `.ascii_upper()`".to_string(),
            "startsWith" | "starts" if rty == Ty::Str => "use `.starts_with(x)`".to_string(),
            "endsWith" | "ends" if rty == Ty::Str => "use `.ends_with(x)`".to_string(),
            "split_whitespace" | "splitWhitespace" if rty == Ty::Str => "use `.words()`".to_string(),
            "join" if rty == Ty::Str => "join is on the parts: `parts.join(sep)`".to_string(),
            "char_at" | "charAt" | "byte" if rty == Ty::Str => "for a byte, use `.byte_at(i)`".to_string(),
            "byte_len" | "byteLength" | "byte_size" if rty == Ty::Str => "use `.byte_count()`".to_string(),
            "to_string" | "toString" | "to_str" | "str" => "use interpolation: \"{x}\"".to_string(),
            "to_i" | "int" => "use `.to_int()`".to_string(),
            "to_f" | "float" => "use `.to_float()`".to_string(),
            "sqrt" if rty == Ty::Int => "convert first: `x.to_float().sqrt()`".to_string(),
            "push" | "pop" => "these work on `mut` arrays; `push` also on `mut` strings".to_string(),
            _ => near_match(name, methods.iter().copied()).map(|m| format!("did you mean `.{m}()`?")).unwrap_or_else(|| {
                if methods.is_empty() {
                    String::new()
                } else {
                    format!("{} has: {}", rty.name(), methods.iter().map(|m| format!(".{m}()")).collect::<Vec<_>>().join(", "))
                }
            }),
        };
        self.err(name_span, format!("{} has no method `{name}`", rty.name()), help);
        err
    }
}

impl Checker<'_> {
    /// `place.push(v)`, `place.pop()`, `place.append(xs)` and
    /// `place.truncate(n)` on an array place. None when the place
    /// isn't an array, so the call falls through to methods and UFCS.
    fn push_pop(&mut self, cx: &mut FnCx, recv: &Expr, name: &str, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        let err = (HExprKind::Int(0), Ty::Error);
        let Some((place, ty)) = self.place(cx, recv) else {
            for a in args {
                self.expr(cx, a, None);
            }
            return Some(err);
        };
        let (parameter, result) = mutation_signature(&ty, name)?;
        let is_str = ty == Ty::Str;
        if !self.changeable(cx, place.local, recv.span, name) {
            return Some(err);
        }
        if name == "append" {
            if args.len() != 1 {
                self.err(span, "`.append()` takes one array", "like `xs.append(more)`; `.push(x)` adds one element");
                return Some(err);
            }
            let v = self.expr(cx, &args[0], Some(&ty));
            let v = self.fit(v, &ty, args[0].span, || "`.append()` takes an array of the same type".into());
            return Some((HExprKind::Append(place, Box::new(v)), Ty::Unit));
        }
        if name == "truncate" {
            if args.len() != 1 {
                self.err(span, "`.truncate()` takes the count to keep", "like `xs.truncate(n)`, which keeps the first `n` elements");
                return Some(err);
            }
            let n = self.expr(cx, &args[0], Some(&Ty::Int));
            let n = self.fit(n, &Ty::Int, args[0].span, || "`.truncate()` takes the count to keep".into());
            return Some((HExprKind::Truncate(place, Box::new(n)), Ty::Unit));
        }
        if name == "push" {
            if args.len() != 1 {
                self.err(span, "`.push()` takes one value", "");
                return Some(err);
            }
            let elem = parameter.expect("push parameter");
            let v = self.expr(cx, &args[0], Some(&elem));
            let what = if is_str { "a string's `.push()` takes a str" } else { "the array's element type" };
            let v = self.fit(v, &elem, args[0].span, || what.into());
            return Some((HExprKind::Push(place, Box::new(v)), Ty::Unit));
        }
        if !args.is_empty() {
            self.err(span, "`.pop()` takes no arguments", "");
            return Some(err);
        }
        Some((HExprKind::Pop(place), result))
    }
}

impl Checker<'_> {
    /// `x.to(T)` and `x.wrap(T)`: the argument names an integer type.
    fn int_convert(&mut self, r: HExpr, name: &str, args: &[Expr], span: Span) -> (HExprKind, Ty) {
        let target = match args {
            [Expr { kind: ExprKind::Name(t), span: tspan }] => match self.resolve_type(&TypeExpr::Name(t.clone(), *tspan)) {
                t if t.is_integer() => Some(t),
                Ty::Error => return (HExprKind::Int(0), Ty::Error),
                other => {
                    self.err(*tspan, format!("`.{name}()` converts to an integer type, not {}", other.name()), "for a float, use `.to_float()`");
                    return (HExprKind::Int(0), Ty::Error);
                }
            },
            _ => None,
        };
        let Some(target) = target else {
            self.err(span, format!("`.{name}()` takes the integer type to convert to"), format!("like `x.{name}(i32)`"));
            return (HExprKind::Int(0), Ty::Error);
        };
        let b = if name == "to" { Builtin::IntTo } else { Builtin::IntWrap };
        (HExprKind::Builtin(b, vec![r]), target)
    }
}

/// The methods a receiver has. `copy` (ADR 0067 O5) is checked on its
/// own, before the receiver's methods, so it is listed for discovery.
pub fn methods_of(t: &Ty) -> Vec<&'static str> {
    let mut methods = receiver_methods(t);
    if matches!(t, Ty::Array(_) | Ty::Map(..) | Ty::Str) {
        methods.push("copy");
    }
    // ADR 0108: the ends of an array whose elements aren't optional, and
    // an array of arrays joined.
    if let Ty::Array(e) = t {
        // ADR 0110: sorted in place when `<` orders its elements.
        if e.ordered() {
            methods.push("sort");
        }
        if !matches!(**e, Ty::Opt(_)) {
            methods.extend(["first", "last"]);
        }
        if matches!(**e, Ty::Array(_)) {
            methods.push("flatten");
        }
    }
    methods.sort_unstable();
    methods
}

fn receiver_methods(t: &Ty) -> Vec<&'static str> {
    match t {
        Ty::Array(e) if **e == Ty::Int || **e == Ty::Float => vec!["all", "any", "append", "contains", "count", "enumerate", "filter", "find", "map", "pop", "push", "reduce", "repeat", "sort_by", "sum", "take", "truncate"],
        Ty::Array(e) if **e == Ty::Fixed(Fixed::Byte) => vec!["all", "any", "append", "contains", "count", "enumerate", "filter", "find", "map", "pop", "push", "push_be", "push_le", "read_be", "read_le", "reduce", "repeat", "sort_by", "take", "to_str", "truncate", "write_be", "write_le"],
        Ty::Array(e) if **e == Ty::Str => vec!["all", "any", "append", "contains", "count", "enumerate", "filter", "find", "join", "map", "pop", "push", "reduce", "repeat", "sort_by", "take", "truncate"],
        Ty::Array(_) => vec!["all", "any", "append", "contains", "count", "enumerate", "filter", "find", "map", "pop", "push", "reduce", "repeat", "sort_by", "take", "truncate"],
        Ty::Map(..) => vec!["contains", "count", "get", "keys", "pairs", "remove", "values"],
        Ty::Block(e) if **e == Ty::Fixed(Fixed::Byte) => vec!["count", "enumerate", "read_be", "read_le", "write_be", "write_le"],
        Ty::Block(_) => vec!["count", "enumerate"],
        Ty::Str => text::text_methods(t).to_vec(),
        Ty::Int => vec!["abs", "max", "min", "to", "to_float", "wrap", "wrapping_add", "wrapping_mul", "wrapping_neg", "wrapping_sub"],
        Ty::Fixed(_) => vec!["max", "min", "to", "to_float", "wrap", "wrapping_add", "wrapping_mul", "wrapping_neg", "wrapping_sub"],
        Ty::Decimal(_) => vec!["abs", "checked_div", "checked_fit", "div", "fit", "max", "min", "round", "to_float", "units"],
        Ty::Float => vec!["abs", "ceil", "floor", "max", "min", "round", "sqrt", "to_int", "trunc"],
        _ => vec![],
    }
}

fn simple_method(rty: &Ty, name: &str) -> Option<(Builtin, Ty)> {
        let builtin = |b: Builtin, ty: Ty| Some((b, ty));
        match (rty, name) {
            (Ty::Array(_), "count") => builtin(Builtin::ArrCount, Ty::Int),
            (Ty::Block(_), "count") => builtin(Builtin::BlockCount, Ty::Int),
            (Ty::Array(t), "enumerate") => builtin(Builtin::Enumerate, Ty::Array(Box::new(Ty::Tuple(vec![Ty::Int, (**t).clone()])))),
            (Ty::Array(t), "sum") if **t == Ty::Int => builtin(Builtin::SumInt, Ty::Int),
            (Ty::Array(t), "sum") if **t == Ty::Float => builtin(Builtin::SumFloat, Ty::Float),
            (t, "to_float") if t.is_integer() => builtin(Builtin::IntToFloat, Ty::Float),
            (Ty::Float, "to_int") => builtin(Builtin::FloatToInt, Ty::Int),
            (Ty::Int, "abs") => builtin(Builtin::IntAbs, Ty::Int),
            (t, "wrapping_neg") if t.is_integer() => builtin(Builtin::Wrapping(Wrap::Neg), t.clone()),
            (Ty::Float, "abs") => builtin(Builtin::FloatAbs, Ty::Float),
            (Ty::Float, "sqrt") => builtin(Builtin::Sqrt, Ty::Float),
            (Ty::Float, "trunc") => builtin(Builtin::Trunc, Ty::Float),
            (Ty::Float, "ceil") => builtin(Builtin::Ceil, Ty::Float),
            (Ty::Float, "floor") => builtin(Builtin::Floor, Ty::Float),
            (Ty::Float, "round") => builtin(Builtin::Round, Ty::Float),
            _ => None,
        }
}

/// Return type of a built-in method accepting no explicit arguments.
pub fn simple_method_result(rty: &Ty, name: &str) -> Option<Ty> {
    simple_method(rty, name).map(|(_, ty)| ty)
}

/// Signature of existing place-based push/pop operations.
pub fn mutation_signature(ty: &Ty, name: &str) -> Option<(Option<Ty>, Ty)> {
    match (ty, name) {
        (Ty::Array(elem), "push") => Some((Some((**elem).clone()), Ty::Unit)),
        (Ty::Array(_), "append") => Some((Some(ty.clone()), Ty::Unit)),
        (Ty::Array(elem), "pop") => Some((None, (**elem).clone())),
        (Ty::Array(_), "truncate") => Some((Some(Ty::Int), Ty::Unit)),
        (Ty::Str, "push") => Some((Some(Ty::Str), Ty::Unit)),
        _ => None,
    }
}

impl Checker<'_> {
    /// Explicit type arguments as types, and the span they cover; none
    /// when the call has none.
    pub(crate) fn explicit_targs(&mut self, targs: &[TypeExpr]) -> Option<(Vec<Ty>, Span)> {
        let (first, last) = (targs.first()?, targs.last()?);
        let at = Span { start: first.span().start.saturating_sub(1), end: last.span().end + 1 };
        Some((targs.iter().map(|t| self.resolve_type(t)).collect(), at))
    }
}

/// A method call's arguments as a call's.
fn by_position(args: &[Expr], named: &[Named]) -> Vec<ast::Arg> {
    let plain = args.iter().map(|a| ast::Arg { label: None, spread: false, value: a.clone() });
    plain.chain(named.iter().map(|n| ast::Arg { label: Some((n.label.to_string(), n.span)), spread: false, value: n.value.clone() })).collect()
}
