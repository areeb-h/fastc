//! `interface Name { fn f(self, …) -> T … }` declarations.

use super::*;

impl Parser {
    /// `interface` is a word only where a declaration starts, followed
    /// by the interface's name.
    pub(super) fn at_interface_decl(&self) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n == "interface") && matches!(self.peek_at(1), Tok::Ident(_))
    }

    /// `interface Shape { fn area(self) -> float … }`: the functions a type
    /// needs, each taking `self` first.
    pub(super) fn interface_decl(&mut self) -> PResult<TypeDecl> {
        let start = self.bump().span; // interface
        let (name, name_span) = self.ident("an interface name")?;
        if self.is_sym(Sym::LBracket) {
            let span = self.span();
            return self.error(span, "an interface can't take type parameters yet", "list functions of `self` and of concrete types");
        }
        self.expect_sym(Sym::LBrace, "to start the interface's functions")?;
        let mut fns = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RBrace) {
                break;
            }
            if !self.is_kw(Kw::Fn) {
                let span = self.span();
                return self.error(span, "an interface lists functions", "write `fn area(self) -> float`");
            }
            let fstart = self.bump().span;
            let (fname, _) = self.ident("a function name")?;
            self.expect_sym(Sym::LParen, "after the function name")?;
            self.skip_newlines();
            let at = self.span();
            if !matches!(self.peek(), Tok::Ident(n) if n == "self") {
                return self.error(at, format!("`{fname}` must take `self` first"), format!("write `fn {fname}(self, …)`: `self` is the type that has it"));
            }
            self.bump();
            let params = if self.eat_sym(Sym::Comma) { self.params("parameter")? } else { Vec::new() };
            if let Some(at) = params.iter().find_map(|p| p.mutable) {
                return self.error(at, "an interface's functions can't take `mut` parameters yet",
                    "remove `mut`; a type's function may take one, but the interface can't require it");
            }
            if let Some(at) = params.iter().find_map(|p| p.borrow) {
                return self.error(at, "an interface's functions have no bodies to check `borrow` against",
                    "remove `borrow`; write it on each type's function instead");
            }
            self.expect_sym(Sym::RParen, "to close the parameter list")?;
            // As for any function, `-> R` may start the next line.
            let line_end = self.pos;
            self.skip_newlines();
            if !self.is_sym(Sym::Arrow) {
                self.pos = line_end;
            }
            let ret = if self.eat_sym(Sym::Arrow) { Some(self.type_expr()?) } else { None };
            let fails = if matches!(self.peek(), Tok::Ident(n) if n == "fails") { Some(self.fails()?) } else { None };
            if self.is_sym(Sym::Eq) || self.is_sym(Sym::LBrace) {
                let span = self.span();
                return self.error(span, "an interface's functions have no bodies", "write the function for each type, outside the interface");
            }
            fns.push(InterfaceFn { name: fname, span: fstart.to(self.prev_span()), params, ret, fails });
        }
        let end = self.expect_sym(Sym::RBrace, "to close the interface")?;
        Ok(TypeDecl { name, name_span, generics: Vec::new(), body: TypeBody::Interface(fns), json: Vec::new(), access: Access::default(), builtin: None, span: start.to(end) })
    }
}
