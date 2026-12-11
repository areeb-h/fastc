//! C functions from `extern` blocks (ADR 0042): their boundary types, and
//! calls to them.

use super::*;

impl Checker<'_> {
    /// Register the C functions `prog` declares, in the current scope.
    /// `file` is the module they're in.
    pub(crate) fn collect_externs(&mut self, prog: &ast::Program, file: usize) {
        for block in &prog.externs {
            for (lib, _) in &block.links {
                if let Err(at) = self.links.binary_search(lib) {
                    self.links.insert(at, lib.clone());
                }
            }
            for f in &block.fns {
                if BUILTIN_FNS.contains(&f.name.as_str()) {
                    self.err(f.name_span, format!("`{}` is a builtin, so it can't be redefined", f.name), "");
                    continue;
                }
                if self.fn_index.contains_key(&f.name) || self.extern_index.contains_key(&f.name) {
                    self.err(f.name_span, format!("`{}` is declared twice", f.name), "rename one of them");
                    continue;
                }
                let params: Vec<_> = f.params.iter().filter_map(|p| self.c_type(&p.ty, false)).collect();
                let ret = f.ret.as_ref().map(|t| self.c_type(t, true));
                if params.len() != f.params.len() || ret.as_ref().is_some_and(|r| r.is_none()) {
                    continue;
                }
                self.extern_index.insert(f.name.clone(), self.externs.len());
                self.externs.push(HExtern {
                    name: f.name.clone(), header: block.header.clone(), params, ret: ret.flatten(),
                    path: self.files.get(file).map(|f| f.path.clone()).unwrap_or_default(),
                    line: self.line(f.name_span),
                });
            }
        }
    }

    /// The C type a boundary type names, or an error saying what to write.
    fn c_type(&mut self, t: &TypeExpr, result: bool) -> Option<CType> {
        let scalar = |c, ty| Some(CType { c, ty, cstr: false });
        let found = match t {
            TypeExpr::Name(name, _) => match name.as_str() {
                "i8" => scalar("int8_t", Ty::Fixed(Fixed::I8)),
                "i16" => scalar("int16_t", Ty::Fixed(Fixed::I16)),
                "i32" => scalar("int32_t", Ty::Fixed(Fixed::I32)),
                "i64" => scalar("int64_t", Ty::Int),
                "byte" => scalar("uint8_t", Ty::Fixed(Fixed::Byte)),
                "u16" => scalar("uint16_t", Ty::Fixed(Fixed::U16)),
                "u32" => scalar("uint32_t", Ty::Fixed(Fixed::U32)),
                "u64" => scalar("uint64_t", Ty::Fixed(Fixed::U64)),
                "c_int" => scalar("int", Ty::Fixed(Fixed::I32)),
                "c_uint" => scalar("unsigned int", Ty::Fixed(Fixed::U32)),
                "c_long" => scalar("long", Ty::Int),
                "c_ulong" => scalar("unsigned long", Ty::Fixed(Fixed::U64)),
                "size_t" => scalar("size_t", Ty::Fixed(Fixed::U64)),
                "ssize_t" => scalar("ssize_t", Ty::Int),
                "c_double" => scalar("double", Ty::Float),
                "bool" => scalar("bool", Ty::Bool),
                "cstr" => Some(CType {
                    c: "const char *",
                    ty: if result { Ty::Array(Box::new(Ty::Fixed(Fixed::Byte))) } else { Ty::Str },
                    cstr: true,
                }),
                _ => None,
            },
            _ => None,
        };
        if found.is_some() {
            return found;
        }
        let (message, help) = match t {
            TypeExpr::Name(n, _) if n == "int" => ("C's int is 32 bits, but fastc's int is 64".to_string(),
                "write c_int for C's int, or i64 for int64_t"),
            TypeExpr::Name(n, _) if n == "float" => ("fastc's float is C's double".to_string(), "write c_double"),
            TypeExpr::Name(n, _) if n == "str" => ("a string crosses into C as cstr".to_string(),
                "write cstr: C gets a NUL-terminated string for the call"),
            _ => (format!("{} can't cross into C", type_text(t)),
                "extern functions take and return C scalars (c_int, size_t, c_double, …) and cstr"),
        };
        self.err(t.span(), message, help);
        None
    }

    /// `name(args…)` for a C function: arguments by position, each
    /// converted to its boundary type.
    pub(crate) fn extern_call(&mut self, cx: &mut FnCx, idx: usize, args: &[&Expr], span: Span) -> (HExprKind, Ty) {
        let f = self.externs[idx].clone();
        if args.len() != f.params.len() {
            let s = if f.params.len() == 1 { "" } else { "s" };
            self.err(span, format!("`{}` takes {} argument{s}, but {} {} given", f.name, f.params.len(), args.len(),
                if args.len() == 1 { "was" } else { "were" }), "");
            for a in args {
                self.expr(cx, a, None);
            }
            return (HExprKind::Int(0), Ty::Error);
        }
        let hargs = args.iter().zip(&f.params).enumerate()
            .map(|(i, (a, p))| self.arg_for(cx, a, &p.ty, || format!("argument {} of `{}`", i + 1, f.name)))
            .collect();
        (HExprKind::ExternCall(idx, hargs), f.ret.map_or(Ty::Unit, |r| r.ty))
    }
}

/// A type as written, for diagnostics.
fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Name(n, _) => n.clone(),
        TypeExpr::Opt(inner, _) => format!("{}?", type_text(inner)),
        TypeExpr::Array(inner, _) => format!("[{}]", type_text(inner)),
        _ => "this type".to_string(),
    }
}
