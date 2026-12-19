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
                    let alias = self.import_alias()?;
                    names.push(ImportedName { name, span, alias });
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
                if self.at_word("as") {
                    return self.error(self.span(), "an import list has no alias of its own",
                        "give each name its alias inside the braces: `import a.b.{x as y}`");
                }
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
        let path_end = self.prev_span();
        let alias = match selection {
            ImportSelection::Module => self.import_alias()?,
            ImportSelection::Names(_) => None,
        };
        let span = start.to(path_end);
        let Ok(path) = ModulePath::parse(&name) else {
            return self.error(span, "invalid module path", "");
        };
        if !matches!(self.peek(), Tok::Newline | Tok::Eof) {
            return self.error(self.span(), "expected end of import declaration", "");
        }
        Ok(ImportDecl { path, selection, span, alias })
    }

    fn at_word(&self, w: &str) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n == w)
    }

    /// `as NAME` after an imported module or name (ADR 0116), or nothing.
    fn import_alias(&mut self) -> PResult<Option<(String, Span)>> {
        if !self.at_word("as") {
            return Ok(None);
        }
        self.bump();
        Ok(Some(self.ident("the import's alias")?))
    }

    /// After `export`: the declaration exported, recorded in `modules`.
    pub(super) fn export_decl(&mut self, start: Span, out: &mut Declared<'_>, modules: &mut ModuleDeclarations) {
        match self.peek() {
            Tok::Ident(n) if n == "predicate" && matches!(self.peek_at(1), Tok::Ident(_)) => {
                if let Ok(d) = self.predicate_decl() {
                    let _: PResult<()> = self.error(start.to(d.name_span), "a predicate is used only in its own module",
                        "remove `export`; a module that needs the condition declares its own predicate");
                    out.predicates.push(d);
                } else {
                    self.synchronize_top();
                }
            }
            _ if self.at_builtin_decl() => match self.builtin_decl() {
                Ok(Ok(f)) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Function, name: f.name.clone(), span: start.to(f.span) });
                    out.fns.push(f);
                }
                Ok(Err(t)) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Type, name: t.name.clone(), span: start.to(t.span) });
                    out.types.push(t);
                }
                Err(()) => self.synchronize_top(),
            },
            _ if self.at_view_decl() => match self.view_decl() {
                Ok(v) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Function, name: v.name.clone(), span: start.to(v.span) });
                    out.views.push(v);
                }
                Err(()) => self.synchronize_top(),
            },
            _ if self.at_function_decl() => match self.fn_decl() {
                Ok(f) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Function,
                        name: f.name.clone(), span: start.to(f.span) });
                    out.fns.push(f);
                }
                Err(()) => self.synchronize_top(),
            },
            Tok::Kw(Kw::Type) => match self.type_decl() {
                Ok(t) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Type,
                        name: t.name.clone(), span: start.to(t.span) });
                    out.types.push(t);
                }
                Err(()) => self.synchronize_top(),
            },
            _ if self.at_interface_decl() => match self.interface_decl() {
                Ok(t) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Type,
                        name: t.name.clone(), span: start.to(t.span) });
                    out.types.push(t);
                }
                Err(()) => self.synchronize_top(),
            },
            Tok::Ident(n) if n == "extern" => {
                let _: PResult<()> = self.error(start.to(self.span()), "nothing in an extern block can be exported",
                    "export a fastc function that calls the C one");
                self.synchronize_top();
            }
            Tok::Ident(n) if n == "const" && matches!(self.peek_at(1), Tok::Ident(_)) => match self.const_decl() {
                Ok(c) => {
                    modules.exports.push(ExportDecl { kind: DefinitionKind::Constant, name: c.name.clone(), span: start.to(c.span) });
                    out.consts.push(c);
                }
                Err(()) => self.synchronize_top(),
            },
            _ => {
                let _: PResult<()> = self.error(self.span(), "expected fn, type or const after export", "");
                self.synchronize_top();
            }
        }
    }

    /// `const NAME = value` or `const NAME: T = value` (ADR 0116), alone
    /// on its line.
    pub(super) fn const_decl(&mut self) -> PResult<ConstDecl> {
        let start = self.bump().span;
        let (name, name_span) = self.ident("the constant's name")?;
        let ty = if self.eat_sym(Sym::Colon) { Some(self.type_expr()?) } else { None };
        if !self.is_sym(Sym::Eq) {
            let at = self.span();
            return self.error(at, "expected `=` and the constant's value", "like `const LIMIT = 64` or `const RATE: float = 0.5`");
        }
        self.bump();
        let value = self.expr()?;
        if !matches!(self.peek(), Tok::Newline | Tok::Eof) {
            return self.error(self.span(), "expected the end of the line after the constant's value", "");
        }
        let span = start.to(value.span);
        Ok(ConstDecl { name, name_span, ty, value, span })
    }
}

/// Where the declarations of a file are collected, for those `export`
/// may precede.
pub(super) struct Declared<'a> {
    pub fns: &'a mut Vec<FnDecl>,
    pub types: &'a mut Vec<TypeDecl>,
    pub views: &'a mut Vec<crate::ui::ast::ViewDecl>,
    pub predicates: &'a mut Vec<PredicateDecl>,
    pub consts: &'a mut Vec<ConstDecl>,
}
