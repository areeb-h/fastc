//! `extern "header.h" link "lib" { fn name(x: c_int) -> c_int }` (ADR 0042).

use super::*;

impl Parser {
    pub(super) fn extern_block(&mut self) -> PResult<ExternBlock> {
        let start = self.bump().span; // extern
        let (header, header_span) = self.plain_string("the header to include")?;
        if !Self::safe_name(&header) || !header.ends_with(".h") {
            return self.error(header_span, format!("`{header}` isn't a header name fastc can include"),
                "write a header like \"math.h\" or \"sys/socket.h\": letters, digits and _ + . / -, ending in .h");
        }
        let mut links = Vec::new();
        while matches!(self.peek(), Tok::Ident(n) if n == "link") {
            self.bump();
            let (lib, span) = self.plain_string("the library to link")?;
            if !Self::safe_name(&lib) || lib.contains('/') {
                return self.error(span, format!("`{lib}` isn't a library name fastc can link"),
                    "write the name `-l` takes, like \"m\" or \"sqlite3\"");
            }
            links.push((lib, span));
        }
        self.expect_sym(Sym::LBrace, "to open the extern block")?;
        let (mut handles, mut consts, mut fns) = (Vec::new(), Vec::new(), Vec::new());
        loop {
            self.skip_newlines();
            if self.eat_sym(Sym::RBrace) {
                break;
            }
            match self.peek() {
                Tok::Kw(Kw::Fn) => fns.push(self.extern_fn()?),
                Tok::Kw(Kw::Type) => handles.push(self.extern_handle()?),
                Tok::Ident(n) if n == "const" => consts.push(self.extern_const()?),
                _ => {
                    let span = self.span();
                    return self.error(span, "an extern block holds `fn`, `type` and `const` declarations",
                        "declare a C function as `fn name(x: c_int) -> c_int`");
                }
            }
        }
        Ok(ExternBlock { header, header_span, links, handles, consts, fns, span: start.to(self.prev_span()) })
    }

    fn extern_fn(&mut self) -> PResult<ExternFn> {
        let start = self.bump().span; // fn
        let (name, name_span) = self.c_name("the C function's name")?;
        self.expect_sym(Sym::LParen, "after the function name")?;
        let mut params = Vec::new();
        self.skip_newlines();
        while !self.is_sym(Sym::RParen) {
            let (pname, span) = self.ident("a parameter name")?;
            self.expect_sym(Sym::Colon, "between the parameter and its type")?;
            if self.at_borrow() {
                let at = self.span();
                return self.error(at, "C's parameters can't be borrowed: C only reads one during the call unless it's `mut` or `out`",
                    "remove `borrow`");
            }
            let mode = if self.eat_kw(Kw::Mut) {
                ParamMode::Mut
            } else if matches!(self.peek(), Tok::Ident(n) if n == "out") {
                self.bump();
                ParamMode::Out
            } else {
                ParamMode::In
            };
            let ty = self.type_expr()?;
            params.push(ExternParam { name: pname, span, mode, ty });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.skip_newlines();
        self.expect_sym(Sym::RParen, "to close the parameter list")?;
        let ret = if self.eat_sym(Sym::Arrow) { Some(self.type_expr()?) } else { None };
        if self.is_sym(Sym::LBrace) || self.is_sym(Sym::Eq) {
            let span = self.span();
            return self.error(span, "a C function declared in an extern block has no body",
                "its body is in C; remove this one");
        }
        Ok(ExternFn { name, name_span, params, ret, span: start.to(self.prev_span()) })
    }

    /// `type Db = ptr sqlite3 drop sqlite3_close`, `type Fd = c_int drop close`.
    fn extern_handle(&mut self) -> PResult<ExternHandle> {
        let start = self.bump().span; // type
        let (name, name_span) = self.ident("the handle type's name")?;
        let help = "declare a handle as `type Db = ptr sqlite3 drop sqlite3_close` or `type Fd = c_int drop close`";
        if !self.eat_sym(Sym::Eq) {
            let span = self.span();
            return self.error(span, "a type in an extern block is a handle", help);
        }
        let repr = if matches!(self.peek(), Tok::Ident(n) if n == "ptr") {
            self.bump();
            let (c, span) = self.c_name("the C struct the handle points to")?;
            HandleRepr::Ptr(c, span)
        } else {
            HandleRepr::Int(self.type_expr()?)
        };
        if !matches!(self.peek(), Tok::Ident(n) if n == "drop") {
            let span = self.span();
            return self.error(span, format!("the handle `{name}` needs a destructor"), help);
        }
        self.bump();
        let (drop, drop_span) = self.c_name("the C function that closes it")?;
        Ok(ExternHandle { name, name_span, repr, drop, drop_span, span: start.to(self.prev_span()) })
    }

    /// `const SQLITE_OK: c_int`.
    fn extern_const(&mut self) -> PResult<ExternConst> {
        let start = self.bump().span; // const
        let (name, name_span) = self.c_name("the C constant's name")?;
        self.expect_sym(Sym::Colon, "between the constant and its type")?;
        let ty = self.type_expr()?;
        Ok(ExternConst { name, name_span, ty, span: start.to(self.prev_span()) })
    }

    /// A C identifier outside the fastc runtime's namespace.
    fn c_name(&mut self, what: &str) -> PResult<(String, Span)> {
        let (name, span) = self.ident(what)?;
        if name.starts_with("fc_") || name.starts_with("FC") {
            return self.error(span, format!("`{name}` is in the fastc runtime's namespace"),
                "C names starting with fc_ or FC can't be declared");
        }
        Ok((name, span))
    }

    /// A string literal with no interpolation.
    pub(super) fn plain_string(&mut self, what: &str) -> PResult<(String, Span)> {
        match self.peek().clone() {
            Tok::Str(pieces) => {
                let span = self.bump().span;
                match pieces.as_slice() {
                    [] => Ok((String::new(), span)),
                    [StrPiece::Lit(text)] => Ok((text.clone(), span)),
                    _ => self.error(span, format!("{what} must be a plain string"), "remove the interpolation"),
                }
            }
            _ => {
                let span = self.span();
                self.error(span, format!("expected {what}, as a string"), "")
            }
        }
    }

    /// Letters, digits and `_ + . / -`, not starting with `/` or `-` and
    /// never `..`, so no header or library name can become a compiler flag
    /// or leave the system's search paths.
    fn safe_name(name: &str) -> bool {
        !name.is_empty() && !name.starts_with(['/', '-']) && !name.contains("..")
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+./-".contains(&b))
    }
}

#[cfg(test)]
mod tests {
    use crate::parser::parse_module;

    fn errors(src: &str) -> Vec<String> {
        parse_module(src).2.into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn extern_blocks_parse_headers_links_and_signatures() {
        let (program, _, diagnostics) = parse_module(
            "extern \"math.h\" link \"m\" {\n    fn cbrt(x: c_double) -> c_double\n\n    fn abort()\n}\nfn main() {}\n");
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let block = &program.externs[0];
        assert_eq!(block.header, "math.h");
        assert_eq!(block.links.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), ["m"]);
        assert_eq!(block.fns.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["cbrt", "abort"]);
        assert!(block.fns[0].ret.is_some() && block.fns[1].ret.is_none());
        assert_eq!(program.fns.len(), 1);
        let (program, _, diagnostics) = parse_module("extern \"sqlite3.h\" link \"sqlite3\" {\n    type Db = ptr sqlite3 drop sqlite3_close\n    type Fd = c_int drop close\n    const SQLITE_OK: c_int\n    fn sqlite3_open(path: cstr, db: out Db?) -> c_int\n    fn read(fd: Fd, buf: mut [byte]) -> ssize_t\n}\n");
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let block = &program.externs[0];
        assert!(matches!(&block.handles[0].repr, crate::ast::HandleRepr::Ptr(c, _) if c == "sqlite3"));
        assert!(matches!(&block.handles[1].repr, crate::ast::HandleRepr::Int(_)));
        assert_eq!(block.handles[0].drop, "sqlite3_close");
        assert_eq!(block.consts[0].name, "SQLITE_OK");
        assert_eq!(block.fns[0].params[1].mode, crate::ast::ParamMode::Out);
        assert_eq!(block.fns[1].params[1].mode, crate::ast::ParamMode::Mut);
    }

    #[test]
    fn extern_blocks_refuse_unsafe_names_and_bodies() {
        assert_eq!(errors("extern \"../evil.h\" {}\n")[0], "`../evil.h` isn't a header name fastc can include");
        assert_eq!(errors("extern \"-include.h\" {}\n")[0], "`-include.h` isn't a header name fastc can include");
        assert_eq!(errors("extern \"stdio.h\" link \"-lfoo\" {}\n")[0], "`-lfoo` isn't a library name fastc can link");
        assert_eq!(errors("extern \"a.h\" {\n    fn f() -> c_int = 1\n}\n")[0], "a C function declared in an extern block has no body");
        assert_eq!(errors("extern \"a.h\" {\n    type T(x: int)\n}\n")[0], "a type in an extern block is a handle");
        assert_eq!(errors("extern \"a.h\" {\n    type T = ptr t\n}\n")[0], "the handle `T` needs a destructor");
        assert_eq!(errors("extern \"a.h\" {\n    let x = 1\n}\n")[0], "an extern block holds `fn`, `type` and `const` declarations");
        assert_eq!(errors("extern \"a.h\" {\n    fn fc_panic()\n}\n")[0], "`fc_panic` is in the fastc runtime's namespace");
        assert_eq!(errors("export extern \"a.h\" {}\n")[0], "nothing in an extern block can be exported");
    }
}
