//! Function calls, methods and UFCS.

use super::*;

impl Checker<'_> {
    pub(crate) fn call(&mut self, cx: &mut FnCx, name: &str, name_span: Span, args: &[ast::Arg], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if let Some(&(id, tag)) = self.ctors.get(name) {
            return self.construct(cx, id, tag, args, span);
        }
        if name.contains('.') {
            return self.qualified_construct(cx, name, name_span, args, span);
        }
        if let (false, Some(help)) = (self.fn_index.contains_key(name), self.ctor_elsewhere_help(name)) {
            for a in args {
                self.expr(cx, &a.value, None);
            }
            self.err(name_span, format!("`{name}` is not in scope here"), help);
            return err;
        }
        let mut by_position = true;
        for a in args.iter().filter(|a| a.spread || a.label.is_some()) {
            let at = a.label.as_ref().map(|(_, s)| *s).unwrap_or(a.value.span);
            self.err(at, format!("`{name}` takes its arguments by position"), "names and `...` are for building records");
            by_position = false;
        }
        let args: Vec<&Expr> = args.iter().map(|a| &a.value).collect();
        if !by_position {
            for a in &args {
                self.expr(cx, a, None);
            }
            return err;
        }
        if let Some(f) = self.lookup(cx, name).filter(|&id| matches!(cx.locals[id].ty, Ty::Fn(..))) {
            if self.specialized_param(cx, f) {
                return self.call_param(cx, f, &args, span);
            }
            cx.locals[f].used = true;
            let ty = cx.locals[f].ty.clone();
            return self.call_value(cx, HExpr { kind: HExprKind::Local(f), ty }, &format!("`{name}`"), &args, span);
        }
        if let Some(&idx) = self.extern_index.get(name) {
            return self.extern_call(cx, idx, &args, span);
        }
        if let Some(&idx) = self.fn_index.get(name) {
            return self.call_resolved(cx, idx, name, &args, span);
        }
        if name == "panic" {
            if args.len() != 1 {
                self.err(span, "`panic` takes one message", "`panic(\"why it can't go on\")`");
                for a in args {
                    self.expr(cx, a, None);
                }
                return err;
            }
            let v = self.expr(cx, args[0], Some(&Ty::Str));
            let v = self.fit(v, &Ty::Str, args[0].span, || "`panic` takes a message".into());
            return (HExprKind::Builtin(Builtin::Panic, vec![v]), Ty::Unit);
        }
        if name == "print" {
            let mut hargs = Vec::new();
            for a in args {
                let v = self.expr(cx, a, None);
                self.printable(&v, a.span);
                hargs.push(v);
            }
            return (HExprKind::Builtin(Builtin::Print, hargs), Ty::Unit);
        }
        for a in args {
            self.expr(cx, a, None);
        }
        let help = match name {
            "println" | "printf" | "puts" | "echo" | "log" | "console" | "printLn" => "use `print(…)`".to_string(),
            "len" | "length" | "size" | "count" => "it's a method: `xs.count()`".to_string(),
            "sum" | "abs" | "sqrt" | "push" | "pop" => format!("`{name}` is a method: `x.{name}()`"),
            "int" | "Int" | "parseInt" => "convert with `x.to_int()`".to_string(),
            "float" | "Float" | "parseFloat" => "convert with `x.to_float()`".to_string(),
            "str" | "string" | "String" | "toString" | "to_string" => "use interpolation: \"{x}\"".to_string(),
            _ => {
                let mut cands: Vec<&str> = self.fn_index.keys().map(|s| s.as_str()).collect();
                cands.extend(BUILTIN_FNS);
                near_match(name, cands).map(|m| format!("did you mean `{m}`?")).unwrap_or_default()
            }
        };
        self.err(name_span, format!("`{name}` is not a known function"), help);
        err
    }

    fn call_resolved(&mut self, cx: &mut FnCx, idx: usize, name: &str, args: &[&Expr], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
            let params: Vec<Ty> = self.sigs[idx].params.iter().map(|(_, t)| t.clone()).collect();
            if args.len() != params.len() {
                let s = if params.len() == 1 { "" } else { "s" };
                self.err(span, format!("`{name}` takes {} argument{s}, but {} {} given", params.len(), args.len(), if args.len() == 1 { "was" } else { "were" }), "");
                for a in args {
                    self.expr(cx, a, None);
                }
                return err;
            }
            let mut hargs = Vec::new();
            for (i, (a, p)) in args.iter().zip(&params).enumerate() {
                hargs.push(self.arg_for(cx, a, p, || format!("argument {} of `{name}`", i + 1)));
            }
            (HExprKind::Call(idx, hargs), self.call_ty(idx))
    }

    /// `recv.name(args…)`; `method` is the name and its span.
    pub(crate) fn method(&mut self, cx: &mut FnCx, recv: &Expr, method: (&str, Span), args: &[Expr], span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let (name, name_span) = method;
        let err = (HExprKind::Int(0), Ty::Error);
        if let ExprKind::Name(alias) = &recv.kind {
            if self.lookup(cx, alias).is_none() {
                if let Some(scope) = self.modules.get(alias) {
                    if let Some(&idx) = scope.fns.get(name) {
                        let args: Vec<_> = args.iter().collect();
                        return self.call_resolved(cx, idx, &format!("{alias}.{name}"), &args, span);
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
        if matches!(name, "push" | "pop" | "append") && Self::is_place(recv) {
            if let Some(result) = self.push_pop(cx, recv, name, args, span) {
                return result;
            }
        }
        if name == "remove" && Self::is_place(recv) {
            if let Some(result) = self.map_remove(cx, recv, args, span) {
                return result;
            }
        }
        // `[0].repeat(n)` has its receiver's type, so `buf: [byte] = …`
        // makes the 0 a byte.
        let hint = expected.filter(|t| name == "repeat" && matches!(t, Ty::Array(_)));
        let r = self.expr(cx, recv, hint);
        if r.ty.has_error() {
            for a in args {
                self.expr(cx, a, None);
            }
            return err;
        }
        let rty = r.ty.clone();
        if rty.is_integer() && matches!(name, "to" | "wrap") {
            return self.int_convert(r, name, args, span);
        }
        if let (Ty::Array(_), "push" | "pop" | "append") | (Ty::Str, "push") | (Ty::Map(..), "remove") = (&rty, name) {
            let what = match rty {
                Ty::Str => "string",
                Ty::Map(..) => "map",
                _ => "array",
            };
            self.err(recv.span, format!("`.{name}()` changes its {what}, so it needs a variable"), format!("bind it first: `mut x = …` then `x.{name}(…)`"));
            return err;
        }
        if let Some(result) = self.map_method(cx, r.clone(), name, args, span) {
            return result;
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
        // A field holding a function: `r.handler(req)` calls it.
        if let Ty::Record(_) = &rty {
            if let Some((i, ty @ Ty::Fn(..))) = self.field_lookup(&rty, name) {
                let args: Vec<&Expr> = args.iter().collect();
                return self.call_value(cx, HExpr { kind: HExprKind::Field(Box::new(r), i), ty }, &format!("`.{name}`"), &args, span);
            }
        }
        // UFCS: `x.f(a)` calls a free function `f(x, a)` whose first parameter is x's type.
        if let Some(&idx) = self.fn_index.get(name) {
            let params: Vec<Ty> = self.sigs[idx].params.iter().map(|(_, t)| t.clone()).collect();
            if params.first() == Some(&rty) {
                if args.len() + 1 != params.len() {
                    self.err(span, format!("`{name}` takes {} argument(s) after the receiver, but {} were given", params.len() - 1, args.len()), "");
                    return err;
                }
                let mut hargs = vec![r];
                for (i, (a, p)) in args.iter().zip(&params[1..]).enumerate() {
                    hargs.push(self.arg_for(cx, a, p, || format!("argument {} of `{name}`", i + 2)));
                }
                return (HExprKind::Call(idx, hargs), self.call_ty(idx));
            }
        }
        for a in args {
            self.expr(cx, a, None);
        }
        let methods = methods_of(&rty);
        let help = match name {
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
    /// `place.push(v)` / `place.pop()` on an array place. None when the place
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

pub fn methods_of(t: &Ty) -> Vec<&'static str> {
    match t {
        Ty::Array(e) if **e == Ty::Int || **e == Ty::Float => vec!["all", "any", "append", "count", "enumerate", "filter", "find", "map", "pop", "push", "reduce", "repeat", "sort_by", "sum", "take"],
        Ty::Array(e) if **e == Ty::Fixed(Fixed::Byte) => vec!["all", "any", "append", "count", "enumerate", "filter", "find", "map", "pop", "push", "reduce", "repeat", "sort_by", "take", "to_str"],
        Ty::Array(e) if **e == Ty::Str => vec!["all", "any", "append", "count", "enumerate", "filter", "find", "join", "map", "pop", "push", "reduce", "repeat", "sort_by", "take"],
        Ty::Array(_) => vec!["all", "any", "append", "count", "enumerate", "filter", "find", "map", "pop", "push", "reduce", "repeat", "sort_by", "take"],
        Ty::Map(..) => vec!["contains", "count", "get", "keys", "pairs", "remove", "values"],
        Ty::Str => text::text_methods(t).to_vec(),
        Ty::Int => vec!["abs", "to", "to_float", "wrap"],
        Ty::Fixed(_) => vec!["to", "to_float", "wrap"],
        Ty::Float => vec!["abs", "ceil", "floor", "round", "sqrt", "to_int", "trunc"],
        _ => vec![],
    }
}

fn simple_method(rty: &Ty, name: &str) -> Option<(Builtin, Ty)> {
        let builtin = |b: Builtin, ty: Ty| Some((b, ty));
        match (rty, name) {
            (Ty::Array(_), "count") => builtin(Builtin::ArrCount, Ty::Int),
            (Ty::Array(t), "enumerate") => builtin(Builtin::Enumerate, Ty::Array(Box::new(Ty::Tuple(vec![Ty::Int, (**t).clone()])))),
            (Ty::Array(t), "sum") if **t == Ty::Int => builtin(Builtin::SumInt, Ty::Int),
            (Ty::Array(t), "sum") if **t == Ty::Float => builtin(Builtin::SumFloat, Ty::Float),
            (t, "to_float") if t.is_integer() => builtin(Builtin::IntToFloat, Ty::Float),
            (Ty::Float, "to_int") => builtin(Builtin::FloatToInt, Ty::Int),
            (Ty::Int, "abs") => builtin(Builtin::IntAbs, Ty::Int),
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
        (Ty::Str, "push") => Some((Some(Ty::Str), Ty::Unit)),
        _ => None,
    }
}
