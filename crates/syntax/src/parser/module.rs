use super::*;
use crate::module_path::ModulePath;

impl Parser {
    /// `database NAME`, alone on its line (ADR 0083 section 2).
    pub(super) fn database_decl(&mut self) -> PResult<DatabaseDecl> {
        let start = self.bump().span;
        let (name, name_span) = self.ident("the database's name")?;
        if !matches!(self.peek(), Tok::Newline | Tok::Eof) {
            return self.error(self.span(), "expected the end of the line after `database NAME`",
                "write the database's name alone: `database ledger`");
        }
        Ok(DatabaseDecl { name, name_span, span: start.to(name_span) })
    }

    /// `predicate name(params) { SQL }` (ADR 0083 section 9). The lexer
    /// reads the body in SQL mode, as one `sql` token.
    pub(super) fn predicate_decl(&mut self) -> PResult<PredicateDecl> {
        let start = self.bump().span;
        let (name, name_span) = self.ident("the predicate's name")?;
        self.expect_sym(Sym::LParen, "after the predicate's name")?;
        let params = self.params("parameter")?;
        self.expect_sym(Sym::RParen, "to close the parameter list")?;
        for p in &params {
            let refused = [(p.default.as_ref().map(|d| d.span), "have a default value"), (p.borrow, "be `borrow`"), (p.mutable, "be `mut`")];
            if let Some((Some(at), what)) = refused.into_iter().find(|(s, _)| s.is_some()) {
                return self.error(at, format!("a predicate's parameter can't {what}"),
                    "give each parameter a plain type; every argument is passed at the `@{…}`");
            }
        }
        let span = self.span();
        let Tok::Sql(None, pieces) = self.peek().clone() else {
            return self.error(span, "expected `{` and the predicate's SQL",
                "write the condition in braces: `predicate open_books(year: int) { year >= $year }`");
        };
        let end = self.bump().span;
        let body = self.sql_parts(pieces)?;
        if !body.iter().any(|p| matches!(p, SqlPart::Text(t, _) if !t.trim().is_empty()) || !matches!(p, SqlPart::Text(..))) {
            return self.error(end, "a predicate's body is empty", "write one SQL condition, like `year >= $year`");
        }
        if !matches!(self.peek(), Tok::Newline | Tok::Eof) {
            return self.error(self.span(), "expected the end of the line after the predicate's `}`",
                "start the next declaration on its own line");
        }
        Ok(PredicateDecl { name, name_span, params, body, span: start.to(end) })
    }

    pub(super) fn import_decl(&mut self) -> PResult<ImportDecl> {
        let start = self.bump().span;
        let (mut name, _) = self.ident("a module name")?;
        let mut selection = ImportSelection::Module;
        while self.eat_sym(Sym::Dot) {
            if self.eat_sym(Sym::LBrace) {
                self.skip_newlines();
                let mut names = Vec::new();
                loop {
                    let (name, span) = self.ident("an imported name")?;
                    names.push(ImportedName { name, span });
                    self.skip_newlines();
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                    self.skip_newlines();
                    if self.is_sym(Sym::RBrace) {
                        break;
                    }
                }
                self.expect_sym(Sym::RBrace, "to close the import list")?;
                selection = ImportSelection::Names(names);
                break;
            }
            let (part, _) = self.ident("a module path segment")?;
            name.push('.');
            name.push_str(&part);
            if name.len() > 4096 {
                return self.error(start.to(self.prev_span()), "module path is too long", "");
            }
        }
        let span = start.to(self.prev_span());
        let Ok(path) = ModulePath::parse(&name) else {
            return self.error(span, "invalid module path", "");
        };
        if !matches!(self.peek(), Tok::Newline | Tok::Eof) {
            return self.error(self.span(), "expected end of import declaration", "");
        }
        Ok(ImportDecl { path, selection, span })
    }
}
