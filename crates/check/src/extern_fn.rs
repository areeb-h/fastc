//! `extern` blocks (ADR 0042): handles, the boundary types of C functions
//! and constants, and calls to them.

use super::*;
use fastc_syntax::ast::{HandleRepr, ParamMode};

/// Where a boundary type appears.
#[derive(Clone, Copy, PartialEq)]
enum Pos {
    Param(ParamMode),
    Result,
    Const,
}

impl Checker<'_> {
    /// Register the handle types `prog` declares, before any type that
    /// names one is resolved. `module` is the module they belong to.
    pub(crate) fn collect_handles(&mut self, prog: &ast::Program, module: usize) {
        let previous = self.current_module;
        self.current_module = module;
        for block in &prog.externs {
            for h in &block.handles {
                if self.handle_id(&h.name).is_some() || prog.types.iter().any(|t| t.name == h.name) {
                    self.err(h.name_span, format!("`{}` is declared twice", h.name), "rename one of them");
                    continue;
                }
                let (repr, int) = match &h.repr {
                    HandleRepr::Ptr(c, _) => (format!("{c} *"), false),
                    HandleRepr::Int(t) => match self.scalar(t) {
                        Some((c, ty)) if ty.is_integer() => (c.to_string(), true),
                        _ => {
                            self.err(t.span(), format!("a handle holds a pointer or an integer, not {}", type_text(t)),
                                format!("write `type {} = ptr name drop close` or `type {} = c_int drop close`", h.name, h.name));
                            continue;
                        }
                    },
                };
                let id = self.handles.len();
                self.handles.push(HHandle {
                    name: h.name.clone(), c: format!("FCHandle{id}_{}", h.name), module, repr, int,
                    drop: h.drop.clone(), header: block.header.clone(),
                    path: self.files.get(module).map(|f| f.path.clone()).unwrap_or_default(),
                    line: self.line(h.drop_span),
                });
            }
        }
        self.current_module = previous;
    }

    /// The handle type `name` names in the current module.
    pub(crate) fn handle_id(&self, name: &str) -> Option<usize> {
        self.handles.iter().position(|h| h.module == self.current_module && h.name == name)
    }

    pub(crate) fn handle_ty(&self, id: usize) -> Ty {
        let h = &self.handles[id];
        Ty::Handle(TyRef { id, name: h.name.clone(), c: h.c.clone(), drop: true, args: Vec::new() })
    }

    /// Register the C functions and constants `prog` declares, in the
    /// current scope. `file` is the module they're in.
    pub(crate) fn collect_externs(&mut self, prog: &ast::Program, file: usize) {
        for block in &prog.externs {
            for (lib, _) in &block.links {
                if let Err(at) = self.links.binary_search(lib) {
                    self.links.insert(at, lib.clone());
                }
            }
            for k in &block.consts {
                if let Some(ty) = self.c_type(&k.ty, Pos::Const) {
                    let e = self.new_extern(&k.name, k.name_span, &block.header, file);
                    self.declare_extern(HExtern { ret: Some(ty), konst: true, ..e }, k.name_span);
                }
            }
            for f in &block.fns {
                let params: Vec<_> = f.params.iter().filter_map(|p| self.c_type(&p.ty, Pos::Param(p.mode))).collect();
                let ret = f.ret.as_ref().map(|t| self.c_type(t, Pos::Result));
                if params.len() == f.params.len() && !ret.as_ref().is_some_and(|r| r.is_none()) {
                    let e = self.new_extern(&f.name, f.name_span, &block.header, file);
                    self.declare_extern(HExtern { params, ret: ret.flatten(), ..e }, f.name_span);
                }
            }
        }
    }

    /// A C function named `name`, declared at `span` in `file`, with no
    /// parameters or result yet.
    fn new_extern(&self, name: &str, span: Span, header: &str, file: usize) -> HExtern {
        HExtern {
            name: name.to_string(), header: header.to_string(), params: Vec::new(), ret: None, konst: false,
            path: self.files.get(file).map(|f| f.path.clone()).unwrap_or_default(),
            line: self.line(span),
        }
    }

    fn declare_extern(&mut self, e: HExtern, span: Span) {
        if BUILTIN_FNS.contains(&e.name.as_str()) {
            self.err(span, format!("`{}` is a builtin, so it can't be redefined", e.name), "");
            return;
        }
        if self.fn_index.contains_key(&e.name) || self.extern_index.contains_key(&e.name) {
            self.err(span, format!("`{}` is declared twice", e.name), "rename one of them");
            return;
        }
        self.extern_index.insert(e.name.clone(), self.externs.len());
        self.externs.push(e);
    }

    /// A C scalar type's C spelling and fastc type.
    fn scalar(&self, t: &TypeExpr) -> Option<(&'static str, Ty)> {
        let TypeExpr::Name(name, _) = t else { return None };
        Some(match name.as_str() {
            "i8" => ("int8_t", Ty::Fixed(Fixed::I8)),
            "i16" => ("int16_t", Ty::Fixed(Fixed::I16)),
            "i32" => ("int32_t", Ty::Fixed(Fixed::I32)),
            "i64" => ("int64_t", Ty::Int),
            "byte" => ("uint8_t", Ty::Fixed(Fixed::Byte)),
            "u16" => ("uint16_t", Ty::Fixed(Fixed::U16)),
            "u32" => ("uint32_t", Ty::Fixed(Fixed::U32)),
            "u64" => ("uint64_t", Ty::Fixed(Fixed::U64)),
            "c_int" => ("int", Ty::Fixed(Fixed::I32)),
            "c_uint" => ("unsigned int", Ty::Fixed(Fixed::U32)),
            "c_long" => ("long", Ty::Int),
            "c_ulong" => ("unsigned long", Ty::Fixed(Fixed::U64)),
            "size_t" => ("size_t", Ty::Fixed(Fixed::U64)),
            "ssize_t" => ("ssize_t", Ty::Int),
            "c_double" => ("double", Ty::Float),
            "bool" => ("bool", Ty::Bool),
            _ => return None,
        })
    }

    /// Whether the current module is one of std's.
    fn in_std(&self) -> bool {
        self.files.get(self.current_module).is_some_and(|f| f.path.starts_with("<std>/"))
    }

    /// The C type a boundary type names at `pos`, or an error saying what
    /// to write.
    fn c_type(&mut self, t: &TypeExpr, pos: Pos) -> Option<CType> {
        let bytes = Ty::Array(Box::new(Ty::Fixed(Fixed::Byte)));
        let is_bytes = matches!(t, TypeExpr::Array(inner, _) if matches!(&**inner, TypeExpr::Name(n, _) if n == "byte"));
        let (inner, optional) = match t {
            TypeExpr::Opt(inner, _) => (&**inner, true),
            _ => (t, false),
        };
        let opt = |ty: Ty| if optional { Ty::Opt(Box::new(ty)) } else { ty };
        let name = match inner {
            TypeExpr::Name(n, _) => n.as_str(),
            _ => "",
        };
        let handle = self.handle_id(name);
        let found = match pos {
            Pos::Param(ParamMode::Mut) if is_bytes => Some(CType { c: "void *".into(), ty: bytes, kind: CKind::BytesMut }),
            Pos::Param(ParamMode::Mut) => {
                self.err(t.span(), "only a byte buffer can be `mut`", "write `buf: mut [byte]`: C may write up to its length");
                return None;
            }
            Pos::Param(ParamMode::Out) => match handle {
                Some(id) => Some(CType { c: format!("{} *", self.handles[id].repr), ty: opt(self.handle_ty(id)), kind: CKind::Out }),
                None => {
                    self.err(t.span(), "only a handle can be `out`", "declare a handle with `type Db = ptr sqlite3 drop sqlite3_close`");
                    return None;
                }
            },
            _ if optional && !matches!(pos, Pos::Result) => {
                let help = if matches!(pos, Pos::Const) { "a constant is always there" } else { "C can't be given `none`; pass a value" };
                self.err(t.span(), format!("{} can't be optional here", type_text(inner)), help);
                return None;
            }
            Pos::Param(ParamMode::In) if is_bytes => Some(CType { c: "const void *".into(), ty: bytes, kind: CKind::Bytes }),
            Pos::Param(ParamMode::In) if self.in_std() && small_ints(t).is_some() => small_ints(t).map(|ty| CType { c: "const void *".into(), ty, kind: CKind::Bytes }),
            Pos::Param(ParamMode::In) if name == "cstr" => Some(CType { c: "const char *".into(), ty: Ty::Str, kind: CKind::Cstr }),
            Pos::Result if name == "cstr" => Some(CType { c: "const char *".into(), ty: opt(bytes), kind: CKind::Cstr }),
            Pos::Param(_) | Pos::Result if handle.is_some() => {
                let id = handle.unwrap_or_default();
                Some(CType { c: self.handles[id].repr.clone(), ty: opt(self.handle_ty(id)), kind: CKind::Handle })
            }
            _ if optional => {
                self.err(t.span(), format!("{} can't be optional", type_text(inner)), "only a cstr or a handle result can be `?`, for NULL");
                return None;
            }
            _ => self.scalar(t).map(|(c, ty)| CType { c: c.into(), ty, kind: CKind::Scalar }),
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
            _ if is_bytes && matches!(pos, Pos::Result) => ("a C function can't return a buffer".to_string(),
                "pass one in as `mut [byte]` for C to fill"),
            _ if matches!(pos, Pos::Const) => (format!("a constant is a C scalar, not {}", type_text(t)), "like c_int or c_double"),
            _ => (format!("{} can't cross into C", type_text(t)),
                "C functions take C scalars (c_int, size_t, c_double, …), cstr, [byte] and handles"),
        };
        self.err(t.span(), message, help);
        None
    }

    /// `name(args…)` for a C function, or `NAME` for a constant: arguments
    /// by position, each converted to its boundary type. `out` parameters
    /// take no argument; they become results after the return value.
    pub(crate) fn extern_call(&mut self, cx: &mut FnCx, idx: usize, args: &[&Expr], span: Span) -> (HExprKind, Ty) {
        let f = self.externs[idx].clone();
        if f.konst {
            self.err(span, format!("`{}` is a C constant, not a function", f.name), format!("write `{}` without parentheses", f.name));
            return (HExprKind::Int(0), Ty::Error);
        }
        let takes: Vec<&CType> = f.params.iter().filter(|p| p.kind != CKind::Out).collect();
        if args.len() != takes.len() {
            let s = if takes.len() == 1 { "" } else { "s" };
            self.err(span, format!("`{}` takes {} argument{s}, but {} {} given", f.name, takes.len(), args.len(),
                if args.len() == 1 { "was" } else { "were" }), "");
            for a in args {
                self.expr(cx, a, None);
            }
            return (HExprKind::Int(0), Ty::Error);
        }
        let mut hargs = Vec::new();
        for (i, (a, p)) in args.iter().zip(&takes).enumerate() {
            let what = || format!("argument {} of `{}`", i + 1, f.name);
            if p.kind == CKind::BytesMut {
                hargs.push(self.lent_buffer(cx, a, &f.name));
            } else {
                hargs.push(self.arg_for(cx, a, &p.ty, what));
            }
        }
        let mut results: Vec<Ty> = f.ret.iter().map(|r| r.ty.clone()).collect();
        results.extend(f.params.iter().filter(|p| p.kind == CKind::Out).map(|p| p.ty.clone()));
        let ty = match results.len() {
            0 => Ty::Unit,
            1 => results.remove(0),
            _ => Ty::Tuple(results),
        };
        (HExprKind::ExternCall(idx, hargs), ty)
    }

    /// The argument for a `mut [byte]` parameter: a `mut` local holding a
    /// `[byte]`, which C may write to.
    fn lent_buffer(&mut self, cx: &mut FnCx, a: &Expr, callee: &str) -> HExpr {
        let bytes = Ty::Array(Box::new(Ty::Fixed(Fixed::Byte)));
        if let ExprKind::Name(n) = &a.kind {
            if let Some(id) = self.lookup(cx, n) {
                cx.locals[id].used = true;
                if cx.locals[id].ty == bytes && cx.locals[id].mutable {
                    return HExpr { kind: HExprKind::Local(id), ty: bytes };
                }
                if cx.locals[id].ty == bytes {
                    self.err(a.span, format!("`{callee}` writes to `{n}`, so it must be declared `mut`"), format!("write `mut {n} = …`"));
                    return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
                }
            }
        }
        let value = self.expr(cx, a, Some(&bytes));
        if !value.ty.has_error() {
            self.err(a.span, format!("`{callee}` writes to this buffer, so it must be a `mut` variable holding a [byte]"),
                "make one with `mut buf = [0].repeat(n)`");
        }
        HExpr { kind: HExprKind::Int(0), ty: Ty::Error }
    }

    /// Does a value of this type hold a handle somewhere? Handles have no
    /// meaningful equality and no hash.
    pub(crate) fn holds_handle(&self, t: &Ty) -> bool {
        self.holds(t, &|t| matches!(t, Ty::Handle(_)), &mut Vec::new())
    }

    /// Holds what isn't data (ADR 0056): a function value, a handle, or a
    /// map whose keys aren't `str`.
    pub(crate) fn holds_non_data(&self, t: &Ty) -> bool {
        let non_data = |t: &Ty| matches!(t, Ty::Fn(..) | Ty::Handle(_) | Ty::Unit) || matches!(t, Ty::Map(k, _) if **k != Ty::Str);
        self.holds(t, &non_data, &mut Vec::new())
    }

    /// Holds a float, or a type parameter that might be one.
    pub(crate) fn holds_float(&self, t: &Ty) -> bool {
        self.holds(t, &|t| matches!(t, Ty::Float | Ty::Param(_)), &mut Vec::new())
    }

    /// Holds a function value, which has no equality (ADR 0008).
    pub(crate) fn holds_fn(&self, t: &Ty) -> bool {
        self.holds(t, &|t| matches!(t, Ty::Fn(..)), &mut Vec::new())
    }

    /// Whether `t` is, or holds somewhere inside, a type `is` picks.
    pub(crate) fn holds(&self, t: &Ty, is: &dyn Fn(&Ty) -> bool, seen: &mut Vec<usize>) -> bool {
        if is(t) {
            return true;
        }
        match t {
            Ty::Array(t) | Ty::Opt(t) => self.holds(t, is, seen),
            Ty::Map(k, v) => self.holds(k, is, seen) || self.holds(v, is, seen),
            // What `catch e` names when a call fails in several ways: any
            // of its errors may be the one held.
            Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(|t| self.holds(t, is, seen)),
            Ty::Record(r) | Ty::Sum(r) if !seen.contains(&r.id) => {
                seen.push(r.id);
                self.types.get(r.id).is_some_and(|ty| (0..ty.variants.len()).flat_map(|tag| self.fields_at(r, tag)).any(|(_, t)| self.holds(&t, is, seen)))
            }
            _ => false,
        }
    }
}

/// `[i8]` or `[i16]`, which only std's own C takes (ADR 0134): a pointer
/// and a count of elements.
fn small_ints(t: &TypeExpr) -> Option<Ty> {
    let TypeExpr::Array(inner, _) = t else { return None };
    let TypeExpr::Name(n, _) = &**inner else { return None };
    let item = match n.as_str() {
        "i8" => Fixed::I8,
        "i16" => Fixed::I16,
        _ => return None,
    };
    Some(Ty::Array(Box::new(Ty::Fixed(item))))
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
