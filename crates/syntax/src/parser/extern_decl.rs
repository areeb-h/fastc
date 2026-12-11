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
        let mut fns = Vec::new();
        loop {
            self.skip_newlines();
            if self.eat_sym(Sym::RBrace) {
                break;
            }
            if !self.is_sym(Sym::RBrace) && !matches!(self.peek(), Tok::Kw(Kw::Fn)) {
                let span = self.span();
                return self.error(span, "an extern block holds only `fn` declarations",
                    "declare each C function as `fn name(x: c_int) -> c_int`");
            }
            fns.push(self.extern_fn()?);
        }
        Ok(ExternBlock { header, header_span, links, fns, span: start.to(self.prev_span()) })
    }

    fn extern_fn(&mut self) -> PResult<ExternFn> {
        let start = self.bump().span; // fn
        let (name, name_span) = self.ident("the C function's name")?;
        if name.starts_with("fc_") || name.starts_with("FC") {
            return self.error(name_span, format!("`{name}` is in the fastc runtime's namespace"),
                "C functions starting with fc_ or FC can't be declared");
        }
        self.expect_sym(Sym::LParen, "after the function name")?;
        let params = self.params("parameter")?;
        self.expect_sym(Sym::RParen, "to close the parameter list")?;
        let ret = if self.eat_sym(Sym::Arrow) { Some(self.type_expr()?) } else { None };
        if self.is_sym(Sym::LBrace) || self.is_sym(Sym::Eq) {
            let span = self.span();
            return self.error(span, "a C function declared in an extern block has no body",
                "its body is in C; remove this one");
        }
        Ok(ExternFn { name, name_span, params, ret, span: start.to(self.prev_span()) })
    }

    /// A string literal with no interpolation.
    fn plain_string(&mut self, what: &str) -> PResult<(String, Span)> {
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
    }

    #[test]
    fn extern_blocks_refuse_unsafe_names_and_bodies() {
        assert_eq!(errors("extern \"../evil.h\" {}\n")[0], "`../evil.h` isn't a header name fastc can include");
        assert_eq!(errors("extern \"-include.h\" {}\n")[0], "`-include.h` isn't a header name fastc can include");
        assert_eq!(errors("extern \"stdio.h\" link \"-lfoo\" {}\n")[0], "`-lfoo` isn't a library name fastc can link");
        assert_eq!(errors("extern \"a.h\" {\n    fn f() -> c_int = 1\n}\n")[0], "a C function declared in an extern block has no body");
        assert_eq!(errors("extern \"a.h\" {\n    type T(x: int)\n}\n")[0], "an extern block holds only `fn` declarations");
        assert_eq!(errors("extern \"a.h\" {\n    fn fc_panic()\n}\n")[0], "`fc_panic` is in the fastc runtime's namespace");
        assert_eq!(errors("export extern \"a.h\" {}\n")[0], "nothing in an extern block can be exported");
    }
}
