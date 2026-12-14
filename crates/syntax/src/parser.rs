//! Recursive-descent parser: items and types here; statements, expressions
//! and patterns in the submodules.

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::lexer::{lex, Kw, SqlPiece, StrPiece, Sym, Tok, Token};

use crate::module_decl::*;

mod module;
mod expr;
mod pat;
mod stmt;
mod structure;
mod extern_decl;
mod test_decl;
mod view;

pub fn parse(src: &str) -> (Program, Vec<Diagnostic>) {
    let (prog, modules, mut diags) = parse_module(src);
    // Imports generated for views have empty spans and are reported by
    // the views' own need for module-aware compilation below.
    for span in modules.imports.iter().map(|d| d.span).filter(|s| s.start != s.end)
        .chain(modules.exports.iter().map(|d| d.span))
    {
        diags.push(Diagnostic::new(span, "module declarations require module-aware compilation"));
    }
    diags.sort_by_key(|d| d.span.start);
    (prog, diags)
}

/// Parse module metadata without resolving or loading dependencies.
pub fn parse_module(src: &str) -> (Program, ModuleDeclarations, Vec<Diagnostic>) {
    let (toks, mut diags) = lex(src, 0);
    let mut p = Parser::new(toks, src.into(), 0, 0);
    let (prog, modules) = p.program();
    diags.extend(p.diags.into_iter().take(129usize.saturating_sub(diags.len())));
    if diags.is_empty() {
        if let Err(span) = structure::verify(&prog) {
            diags.push(Diagnostic::new(span, "syntax tree structural budget exceeded"));
        }
    }
    diags.sort_by_key(|d| d.span.start);
    (prog, modules, diags)
}

/// What a fragment parses as: self-hosting parity (ADR 0072, SH2a and
/// SH2b) compares parsers on expressions, types, patterns and blocks.
#[doc(hidden)]
pub enum Fragment {
    Expr(Expr),
    Type(TypeExpr),
    Pat(Pat),
    Block(Block),
}

/// Parses `src` as one expression (`"expr"`), type (`"type"`, a union
/// allowed), block (`"block"`) or pattern (`"pat"`), which must be all
/// of it. Not a public
/// interface: `crates/syntax/examples/parse_dump.rs` uses it.
#[doc(hidden)]
pub fn parse_fragment(src: &str, kind: &str) -> (Option<Fragment>, Vec<Diagnostic>) {
    let (toks, mut diags) = lex(src, 0);
    let mut p = Parser::new(toks, src.into(), 0, 0);
    let parsed = match kind {
        "expr" => p.expr().map(Fragment::Expr),
        "type" => p.type_or_union().map(Fragment::Type),
        "block" => p.block().map(Fragment::Block),
        _ => p.pattern().map(Fragment::Pat),
    };
    let parsed = parsed.and_then(|f| {
        p.skip_newlines();
        if *p.peek() == Tok::Eof {
            return Ok(f);
        }
        let (span, found) = (p.span(), Parser::describe(p.peek()));
        p.error(span, format!("expected the end of the fragment, found {found}"), "")
    });
    diags.extend(p.diags.into_iter().take(129usize.saturating_sub(diags.len())));
    diags.sort_by_key(|d| d.span.start);
    (parsed.ok(), diags)
}

struct Parser {
    toks: Vec<Token>,
    /// The whole file, for the text an `assert` failure shows.
    src: std::rc::Rc<str>,
    pos: usize,
    depth: usize,
    interpolation_bytes: usize,
    diags: Vec<Diagnostic>,
    /// Each token's nesting: the `(`, `[` and `{` open around it.
    levels: Vec<u32>,
    /// Inside a `match` guard, at this nesting: `name =>` and `(…) =>`
    /// end the guard rather than start a lambda.
    guard_level: Option<u32>,
    /// Inside the head of an `if`, `while`, `for` or `match`, at this
    /// nesting: `catch e {` is the value `e`, then the body, not a block
    /// handler (ADR 0082).
    head_level: Option<u32>,
}

type PResult<T> = Result<T, ()>;

impl Parser {
    fn new(toks: Vec<Token>, src: std::rc::Rc<str>, depth: usize, interpolation_bytes: usize) -> Parser {
        let mut levels = Vec::with_capacity(toks.len());
        let mut level = 0u32;
        for t in &toks {
            match t.tok {
                Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => {
                    level = level.saturating_sub(1);
                    levels.push(level);
                }
                Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace) => {
                    levels.push(level);
                    level += 1;
                }
                _ => levels.push(level),
            }
        }
        Parser { toks, src, pos: 0, depth, interpolation_bytes, diags: Vec::new(), levels, guard_level: None, head_level: None }
    }

    fn level(&self) -> u32 {
        self.levels[self.pos]
    }

    /// The head of an `if`, `while`, `for` or `match`: an expression whose
    /// `{` starts the statement's body.
    fn head_expr(&mut self) -> PResult<Expr> {
        let saved = self.head_level.replace(self.level());
        let e = self.expr();
        self.head_level = saved;
        e
    }

    /// A `match` guard: an expression whose `=>` starts the arm's body.
    fn guard_expr(&mut self) -> PResult<Expr> {
        let saved = self.guard_level.replace(self.level());
        let e = self.expr();
        self.guard_level = saved;
        e
    }

    /// At a `=>`: is it a lambda's? Not at a guard's own nesting.
    fn lambda_arrow(&self) -> bool {
        self.is_sym(Sym::FatArrow) && self.guard_level != Some(self.level())
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth >= 64 {
            return self.error(self.span(), "parser nesting budget exceeded", "split deeply nested expressions or declarations");
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        &self.toks[(self.pos + n).min(self.toks.len() - 1)].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }
    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is_sym(&self, s: Sym) -> bool {
        *self.peek() == Tok::Sym(s)
    }
    fn is_kw(&self, k: Kw) -> bool {
        *self.peek() == Tok::Kw(k)
    }
    fn eat_sym(&mut self, s: Sym) -> bool {
        if self.is_sym(s) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn eat_kw(&mut self, k: Kw) -> bool {
        if self.is_kw(k) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn skip_newlines(&mut self) {
        while *self.peek() == Tok::Newline {
            self.bump();
        }
    }

    fn error<T>(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) -> PResult<T> {
        if self.diags.len() < 128 {
            self.diags.push(Diagnostic::new(span, msg).help(help));
        }
        Err(())
    }

    fn describe(tok: &Tok) -> String {
        match tok {
            Tok::Int(_) => "a number".into(),
            Tok::Float(_) => "a number".into(),
            Tok::Byte(_) => "a byte".into(),
            Tok::Str(_) => "a string".into(),
            Tok::Sql(..) => "a `sql` block".into(),
            Tok::Ident(n) => format!("`{n}`"),
            Tok::Kw(k) => format!("`{}`", format!("{k:?}").to_lowercase()),
            Tok::Sym(s) => format!("`{}`", sym_text(*s)),
            Tok::Newline => "the end of the line".into(),
            Tok::Eof => "the end of the file".into(),
        }
    }

    fn expect_sym(&mut self, s: Sym, what: &str) -> PResult<Span> {
        if self.is_sym(s) {
            return Ok(self.bump().span);
        }
        let found = Self::describe(self.peek());
        let span = self.span();
        self.error(span, format!("expected `{}` {what}, found {found}", sym_text(s)), "")
    }

    fn ident(&mut self, what: &str) -> PResult<(String, Span)> {
        match self.peek().clone() {
            Tok::Ident(n) => {
                let s = self.bump().span;
                Ok((n, s))
            }
            Tok::Kw(k) => {
                let span = self.span();
                let kw = format!("{k:?}").to_lowercase();
                self.error(span, format!("`{kw}` is a keyword and can't be used as {what}"), format!("pick another name, like `{kw}_`"))
            }
            t => {
                let span = self.span();
                self.error(span, format!("expected {what}, found {}", Self::describe(&t)), "")
            }
        }
    }

    /// Skip to the start of the next statement after an error.
    fn synchronize(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Newline if depth <= 0 => {
                    self.bump();
                    return;
                }
                Tok::Sym(Sym::LBrace) => depth += 1,
                Tok::Sym(Sym::RBrace) => {
                    if depth <= 0 {
                        return;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.bump();
        }
    }

    // ------------------------------------------------------------ top level

    fn program(&mut self) -> (Program, ModuleDeclarations) {
        let mut modules = ModuleDeclarations::default();
        let mut fns = Vec::new();
        let mut types = Vec::new();
        let mut externs = Vec::new();
        let mut tests: Vec<TestDecl> = Vec::new();
        let mut views: Vec<crate::ui::ast::ViewDecl> = Vec::new();
        let mut database: Option<DatabaseDecl> = None;
        loop {
            self.skip_newlines();
            match self.peek() {
                Tok::Eof => break,
                Tok::Ident(n) if n == "extern" && matches!(self.peek_at(1), Tok::Str(_)) => {
                    match self.extern_block() {
                        Ok(b) => externs.push(b),
                        Err(()) => self.synchronize_top(),
                    }
                }
                Tok::Ident(n) if n == "test" && matches!(self.peek_at(1), Tok::Str(_)) => {
                    match self.test_decl() {
                        Ok(t) if tests.iter().any(|u| u.name == t.name) => {
                            let _: PResult<()> = self.error(t.name_span, format!("there is already a test named \"{}\" in this file", t.name),
                                "give each test its own name");
                        }
                        Ok(t) => tests.push(t),
                        Err(()) => self.synchronize_top(),
                    }
                }
                Tok::Ident(n) if n == "database" && matches!(self.peek_at(1), Tok::Ident(_)) => {
                    match self.database_decl() {
                        Ok(d) if database.is_some() => {
                            let _: PResult<()> = self.error(d.span, "this module already names its database",
                                "a module has one default database; name another in a block: `sql NAME { … }`");
                        }
                        Ok(d) => database = Some(d),
                        Err(()) => self.synchronize_top(),
                    }
                }
                Tok::Ident(n) if n == "import" => {
                    match self.import_decl() {
                        Ok(d) => modules.imports.push(d),
                        Err(()) => self.synchronize_top(),
                    }
                }
                Tok::Ident(n) if n == "export" => {
                    let start = self.bump().span;
                    match self.peek() {
                        _ if self.at_builtin_decl() => match self.builtin_decl() {
                            Ok(Ok(f)) => {
                                modules.exports.push(ExportDecl { kind: DefinitionKind::Function, name: f.name.clone(), span: start.to(f.span) });
                                fns.push(f);
                            }
                            Ok(Err(t)) => {
                                modules.exports.push(ExportDecl { kind: DefinitionKind::Type, name: t.name.clone(), span: start.to(t.span) });
                                types.push(t);
                            }
                            Err(()) => self.synchronize_top(),
                        },
                        _ if self.at_view_decl() => match self.view_decl() {
                            Ok(v) => {
                                modules.exports.push(ExportDecl { kind: DefinitionKind::Function, name: v.name.clone(), span: start.to(v.span) });
                                views.push(v);
                            }
                            Err(()) => self.synchronize_top(),
                        },
                        _ if self.at_function_decl() => match self.fn_decl() {
                            Ok(f) => {
                                modules.exports.push(ExportDecl { kind: DefinitionKind::Function,
                                    name: f.name.clone(), span: start.to(f.span) });
                                fns.push(f);
                            }
                            Err(()) => self.synchronize_top(),
                        },
                        Tok::Kw(Kw::Type) => match self.type_decl() {
                            Ok(t) => {
                                modules.exports.push(ExportDecl { kind: DefinitionKind::Type,
                                    name: t.name.clone(), span: start.to(t.span) });
                                types.push(t);
                            }
                            Err(()) => self.synchronize_top(),
                        },
                        _ if self.at_interface_decl() => match self.interface_decl() {
                            Ok(t) => {
                                modules.exports.push(ExportDecl { kind: DefinitionKind::Type,
                                    name: t.name.clone(), span: start.to(t.span) });
                                types.push(t);
                            }
                            Err(()) => self.synchronize_top(),
                        },
                        Tok::Ident(n) if n == "extern" => {
                            let _: PResult<()> = self.error(start.to(self.span()), "nothing in an extern block can be exported",
                                "export a fastc function that calls the C one");
                            self.synchronize_top();
                        }
                        _ => {
                            let _: PResult<()> = self.error(self.span(), "expected fn or type after export", "");
                            self.synchronize_top();
                        }
                    }
                }
                _ if self.at_builtin_decl() => match self.builtin_decl() {
                    Ok(Ok(f)) => fns.push(f),
                    Ok(Err(t)) => types.push(t),
                    Err(()) => self.synchronize_top(),
                },
                _ if self.at_view_decl() => match self.view_decl() {
                    Ok(v) => views.push(v),
                    Err(()) => self.synchronize_top(),
                },
                _ if self.at_function_decl() => match self.fn_decl() {
                    Ok(f) => fns.push(f),
                    Err(()) => self.synchronize_top(),
                },
                Tok::Kw(Kw::Type) => match self.type_decl() {
                    Ok(t) => types.push(t),
                    Err(()) => self.synchronize_top(),
                },
                _ if self.at_interface_decl() => match self.interface_decl() {
                    Ok(t) => types.push(t),
                    Err(()) => self.synchronize_top(),
                },
                Tok::Ident(n) if matches!(n.as_str(), "function" | "def" | "func" | "fun") => {
                    let span = self.span();
                    let n = n.clone();
                    let _: PResult<()> = self.error(span, format!("`{n}` is not a keyword in fastc"), "functions are declared with `fn`");
                    self.synchronize_top();
                }
                _ => {
                    let span = self.span();
                    let _: PResult<()> = self.error(
                        span,
                        "only `fn`, `type`, `view`, `test`, `import` and `database` declarations are allowed at the top level",
                        "put statements inside `fn main() { … }`",
                    );
                    self.synchronize_top();
                }
            }
        }
        let mut prog = Program { fns, types, externs, tests, views, database };
        crate::ui::expand(&mut prog, &mut modules, &mut self.diags);
        let defaults = crate::defaults::functions(&prog.fns, &prog.types);
        prog.fns.extend(defaults);
        (prog, modules)
    }

    fn synchronize_top(&mut self) {
        loop {
            match self.peek() {
                Tok::Eof => return,
                _ if (self.at_function_decl() || self.is_kw(Kw::Type) || self.at_test_decl() || self.at_interface_decl() || self.at_view_decl()) && (self.toks[self.pos.saturating_sub(1)].tok == Tok::Newline || self.pos == 0) => return,
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// `interface` is a word only where a declaration starts, followed
    /// by the interface's name.
    fn at_interface_decl(&self) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n == "interface") && matches!(self.peek_at(1), Tok::Ident(_))
    }

    /// `interface Shape { fn area(self) -> float … }`: the functions a type
    /// needs, each taking `self` first.
    fn interface_decl(&mut self) -> PResult<TypeDecl> {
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

    fn at_function_decl(&self) -> bool {
        self.is_kw(Kw::Fn) || (matches!(self.peek(), Tok::Ident(n) if matches!(n.as_str(), "sync" | "async"))
            && *self.peek_at(1) == Tok::Kw(Kw::Fn))
    }

    fn fn_decl(&mut self) -> PResult<FnDecl> {
        let start = self.span();
        let synchronous = matches!(self.peek(), Tok::Ident(n) if n == "sync");
        let asynchronous = matches!(self.peek(), Tok::Ident(n) if n == "async");
        if synchronous || asynchronous { self.bump(); }
        self.bump(); // fn
        let (name, name_span) = self.ident("a function name")?;
        let generics = self.type_params()?;
        self.expect_sym(Sym::LParen, "after the function name")?;
        let params = self.params("parameter")?;
        self.expect_sym(Sym::RParen, "to close the parameter list")?;
        let ret = if self.eat_sym(Sym::Arrow) {
            if self.is_sym(Sym::Bang) { None } else { Some(self.type_expr()?) }
        } else if self.is_sym(Sym::Colon) {
            let span = self.span();
            return self.error(span, "return types are written with `->`", "write `fn name(...) -> int { … }`");
        } else {
            None
        };
        // During SC1 migration accept the old marker until all source producers
        // are migrated. The final grammar will reject it.
        let saved = self.pos;
        self.skip_newlines();
        let fails = if self.is_sym(Sym::Bang)
            || matches!(self.peek(), Tok::Ident(n) if n == "fails")
        {
            let f = self.fails()?;
            self.skip_newlines();
            Some(f)
        } else {
            self.pos = saved;
            None
        };
        let mut builtin = None;
        let body = if self.eat_sym(Sym::Eq) {
            self.skip_newlines();
            if matches!(self.peek(), Tok::Ident(w) if w == "builtin") && matches!(self.peek_at(1), Tok::Newline | Tok::Eof) {
                let span = self.bump().span;
                builtin = Some(BuiltinMark::Compiler(span));
                FnBody::Builtin(span)
            } else {
                FnBody::Expr(self.expr()?)
            }
        } else if self.is_sym(Sym::LBrace) {
            FnBody::Block(self.block()?)
        } else {
            let span = self.span();
            let found = Self::describe(self.peek());
            return self.error(span, format!("expected `{{` or `=` to start the body of `{name}`, found {found}"), "");
        };
        Ok(FnDecl { synchronous, asynchronous, name, name_span, generics, params, ret, fails, body, builtin, span: start.to(self.prev_span()) })
    }

    /// Whether `builtin` starts a declaration here: `builtin fn` or
    /// `builtin type` (ADR 0062 section 4); it's a name anywhere else.
    fn at_builtin_decl(&self) -> bool {
        matches!(self.peek(), Tok::Ident(w) if w == "builtin")
            && (matches!(self.peek_at(1), Tok::Kw(Kw::Fn | Kw::Type)) || matches!(self.peek_at(1), Tok::Ident(n) if n == "sync" || n == "async"))
    }

    /// A declaration after `builtin`: the function or type it marks.
    fn builtin_decl(&mut self) -> PResult<Result<FnDecl, TypeDecl>> {
        let span = self.bump().span;
        if self.is_kw(Kw::Type) {
            let mut t = self.type_decl()?;
            t.builtin = Some(span);
            return Ok(Err(t));
        }
        let mut f = self.fn_decl()?;
        if let Some(BuiltinMark::Compiler(at)) = f.builtin {
            return self.error(at, "`builtin fn` has a body written in fastc", "write `fn f(…) = builtin` for one the compiler writes, without the prefix");
        }
        f.builtin = Some(BuiltinMark::Known(span));
        Ok(Ok(f))
    }

    /// `[T, U: Ordered + Show]` after a declaration's name, or nothing.
    fn type_params(&mut self) -> PResult<Vec<TypeParam>> {
        let mut out: Vec<TypeParam> = Vec::new();
        if !self.eat_sym(Sym::LBracket) {
            return Ok(out);
        }
        while !self.is_sym(Sym::RBracket) {
            let (name, span) = self.ident("a type parameter")?;
            if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
                return self.error(span, "a type parameter starts with an uppercase letter", "like `T`, or `Item`");
            }
            if out.iter().any(|p| p.name == name) {
                return self.error(span, format!("`{name}` is listed twice"), "give each type parameter its own name");
            }
            let mut bounds = Vec::new();
            if self.eat_sym(Sym::Colon) {
                loop {
                    bounds.push(self.ident("a constraint, like `Ordered`")?);
                    if !self.eat_sym(Sym::Plus) {
                        break;
                    }
                }
            }
            out.push(TypeParam { name, span, bounds });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RBracket, "to close the type parameters")?;
        if out.is_empty() {
            let span = self.prev_span();
            return self.error(span, "`[]` lists no type parameters", "remove it, or name one: `[T]`");
        }
        Ok(out)
    }

    /// `fails E | F`, or bare `fails` (the errors are inferred).
    fn fails(&mut self) -> PResult<Fails> {
        let start = self.bump().span; // failure marker
        let mut errs = Vec::new();
        if matches!(self.peek(), Tok::Ident(_)) {
            loop {
                errs.push(self.type_expr()?);
                if !self.eat_sym(Sym::Bar) {
                    break;
                }
            }
        }
        Ok(Fails { errs, span: start.to(self.prev_span()) })
    }

    /// `borrow` starting a parameter's type, with a type after it; it is
    /// an ordinary name anywhere else (ADR 0067 O2b).
    pub(crate) fn at_borrow(&self) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n == "borrow")
            && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Sym(Sym::LBracket | Sym::LBrace | Sym::LParen) | Tok::Kw(Kw::Fn))
    }

    /// `name: T, …` up to (not including) the closing `)`.
    fn params(&mut self, what: &str) -> PResult<Vec<Param>> {
        let mut params = Vec::new();
        self.skip_newlines();
        while !self.is_sym(Sym::RParen) {
            let (pname, pspan) = self.ident(&format!("a {what} name"))?;
            if !self.is_sym(Sym::Colon) {
                let span = self.span();
                return self.error(span, format!("{what} `{pname}` needs a type"), format!("write `{pname}: int` (or str, float, bool, [T])"));
            }
            self.bump();
            let borrow = if self.at_borrow() { Some(self.bump().span) } else { None };
            if let (Some(at), "field") = (borrow, what) {
                return self.error(at, "a field can't be borrowed: a record holds its fields",
                    "remove `borrow`; write it on a function's parameter to check the function only reads it");
            }
            let mutable = if borrow.is_none() && self.is_kw(Kw::Mut) { Some(self.bump().span) } else { None };
            if let (Some(at), "field") = (mutable, what) {
                return self.error(at, "a field isn't `mut`: a record's fields change when the record is a `mut` variable",
                    "remove `mut`; write `mut r = …` where the record is made");
            }
            let ty = self.type_or_union()?;
            let default = if self.eat_sym(Sym::Eq) { Some(self.expr()?) } else { None };
            if let (Some(at), Some(_)) = (mutable, &default) {
                return self.error(at, format!("`{pname}` is `mut`, so it can't have a default: the caller's variable is changed"),
                    "remove the default, or remove `mut`");
            }
            if default.is_none() {
                if let Some(d) = params.iter().find(|p: &&Param| p.default.is_some()) {
                    return self.error(pspan, format!("`{pname}` has no default, so it can't come after `{}`, which has one", d.name),
                        format!("move `{pname}` before the {what}s with defaults"));
                }
            }
            params.push(Param { name: pname, span: pspan, ty, default, borrow, mutable });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.skip_newlines();
        Ok(params)
    }

    fn type_decl(&mut self) -> PResult<TypeDecl> {
        let start = self.bump().span; // type
        let (name, name_span) = self.ident("a type name")?;
        let generics = self.type_params()?;
        if self.eat_sym(Sym::Eq) {
            return self.sum_decl(start, name, name_span, generics);
        }
        if self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "records are declared with parentheses", format!("write `type {name}(x: float, y: float)`"));
        }
        self.expect_sym(Sym::LParen, "after the type name")?;
        let fields = self.params("field")?;
        self.expect_sym(Sym::RParen, "to close the field list")?;
        let access = self.access()?;
        let json = self.json_clause()?;
        Ok(TypeDecl { name, name_span, generics, body: TypeBody::Record(fields), json, access, builtin: None, span: start.to(self.prev_span()) })
    }

    /// `sealed`, `opaque`, `literal` and `without(…)` after a type's fields or
    /// variants (ADR 0062), and `layout(c)` or `layout(packed)` (ADR
    /// 0069); they are names anywhere else.
    fn access(&mut self) -> PResult<Access> {
        let mut access = Access::default();
        let word = |t: &Tok| matches!(t, Tok::Ident(w) if ["sealed", "opaque", "literal", "without", "layout"].contains(&w.as_str()));
        if *self.peek() == Tok::Newline && word(self.peek_at(1)) {
            self.bump();
        }
        while let Tok::Ident(w) = self.peek() {
            let span = self.span();
            if w == "without" {
                if access.without.is_some() {
                    return self.error(span, "`without` is written once", "list everything in one: `without(Encode, Eq)`");
                }
                self.bump();
                self.expect_sym(Sym::LParen, "after `without`, listing what the type can't do")?;
                let mut names = Vec::new();
                while !self.is_sym(Sym::RParen) {
                    names.push(self.ident("a constraint, like `Encode` or `Eq`")?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                self.expect_sym(Sym::RParen, "to close `without(…)`")?;
                access.without = Some((names, span));
                continue;
            }
            if w == "layout" {
                if access.layout.is_some() {
                    return self.error(span, "`layout` is written once", "remove the second one");
                }
                self.bump();
                self.expect_sym(Sym::LParen, "after `layout`, naming the layout: `layout(c)` or `layout(packed)`")?;
                let kind = match self.peek() {
                    Tok::Ident(k) if k == "c" => Layout::C,
                    Tok::Ident(k) if k == "packed" => Layout::Packed,
                    _ => return self.error(self.span(), "a layout is `c` or `packed`", "`layout(c)` keeps C's alignment and padding; `layout(packed)` has none"),
                };
                self.bump();
                self.expect_sym(Sym::RParen, "to close `layout(…)`")?;
                access.layout = Some((kind, span));
                continue;
            }
            let slot = match w.as_str() {
                "sealed" => &mut access.sealed,
                "opaque" => &mut access.opaque,
                "literal" => &mut access.literal,
                _ => break,
            };
            if slot.is_some() {
                return self.error(span, format!("`{w}` is written once"), "remove the second one");
            }
            *slot = Some(span);
            self.bump();
        }
        Ok(access)
    }

    /// `json(case: camel, omit_none, skip: [a], rename: [b: "c"])` after a
    /// type's fields (ADR 0060), on the same line or the next;
    /// `json` is a name anywhere else.
    fn json_clause(&mut self) -> PResult<Vec<JsonOption>> {
        let at = if *self.peek() == Tok::Newline { 1 } else { 0 };
        if !matches!(self.peek_at(at), Tok::Ident(w) if w == "json") || *self.peek_at(at + 1) != Tok::Sym(Sym::LParen) {
            return Ok(Vec::new());
        }
        for _ in 0..at + 2 {
            self.bump();
        }
        let mut options = Vec::new();
        self.skip_newlines();
        while !self.is_sym(Sym::RParen) {
            let (name, span) = self.ident("a JSON option, like `case: camel` or `omit_none`")?;
            let value = if !self.eat_sym(Sym::Colon) {
                JsonValue::None
            } else if self.eat_sym(Sym::LBracket) {
                let mut names = Vec::new();
                let mut renames = Vec::new();
                let mut rules = Vec::new();
                self.skip_newlines();
                while !self.is_sym(Sym::RBracket) {
                    let (field, fspan) = self.ident("a field name")?;
                    if !self.eat_sym(Sym::Colon) {
                        names.push((field, fspan));
                    } else if matches!(self.peek(), Tok::Ident(_)) {
                        let (rule, rspan) = self.ident("a function's name")?;
                        rules.push((field, fspan, rule, rspan));
                    } else {
                        let key = match self.peek() {
                            Tok::Str(parts) => match parts.as_slice() {
                                [crate::lexer::StrPiece::Lit(k)] => k.clone(),
                                [] => String::new(),
                                _ => return self.error(self.span(), "a JSON key is written out", "like `title: \"name\"`"),
                            },
                            _ => return self.error(self.span(), "expected the key in quotes or a function's name", format!("like `{field}: \"{field}\"`")),
                        };
                        self.bump();
                        renames.push((field, fspan, key));
                    }
                    self.skip_newlines();
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                    self.skip_newlines();
                }
                self.expect_sym(Sym::RBracket, "to close the list")?;
                match (names.is_empty(), renames.is_empty(), rules.is_empty()) {
                    (true, true, false) => JsonValue::Rules(rules),
                    (true, false, true) => JsonValue::Renames(renames),
                    (_, true, true) => JsonValue::Names(names),
                    _ => return self.error(span, format!("`{name}` takes one kind of list"), "fields alone, fields and keys in quotes, or fields and functions"),
                }
            } else {
                let (word, wspan) = self.ident("a word, like `camel`")?;
                JsonValue::Word(word, wspan)
            };
            options.push(JsonOption { name, span, value });
            self.skip_newlines();
            if !self.eat_sym(Sym::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.expect_sym(Sym::RParen, "to close `json(…)`")?;
        Ok(options)
    }

    /// After `type Name =`: `A(x: int) | B | C(…)`, which may continue on
    /// lines that start with `|`.
    fn sum_decl(&mut self, start: Span, name: String, name_span: Span, generics: Vec<TypeParam>) -> PResult<TypeDecl> {
        self.skip_newlines();
        let mut variants = Vec::new();
        loop {
            let (vname, vspan) = self.ident("a variant name")?;
            let fields = if self.eat_sym(Sym::LParen) {
                let f = self.params("field")?;
                self.expect_sym(Sym::RParen, "to close the field list")?;
                if f.is_empty() {
                    return self.error(vspan.to(self.prev_span()), format!("`{vname}()` has no fields"), format!("write `{vname}` without parentheses"));
                }
                f
            } else {
                Vec::new()
            };
            variants.push(Variant { name: vname, span: vspan, fields });
            if self.is_sym(Sym::Comma) {
                let span = self.span();
                return self.error(span, "variants are separated by `|`", format!("write `type {name} = A | B`"));
            }
            if !self.eat_sym(Sym::Bar) {
                break;
            }
        }
        let access = self.access()?;
        let json = self.json_clause()?;
        Ok(TypeDecl { name, name_span, generics, body: TypeBody::Sum(variants), json, access, builtin: None, span: start.to(self.prev_span()) })
    }

    /// A type, or a set of errors as one: `SqlError | AuthError`, where a
    /// parameter's or field's type or a type argument is written.
    fn type_or_union(&mut self) -> PResult<TypeExpr> {
        let first = self.type_expr()?;
        if !self.is_sym(Sym::Bar) {
            return Ok(first);
        }
        let start = first.span();
        let mut members = vec![first];
        while self.eat_sym(Sym::Bar) {
            members.push(self.type_expr()?);
        }
        Ok(TypeExpr::Union(members, start.to(self.prev_span())))
    }

    fn type_expr(&mut self) -> PResult<TypeExpr> {
        self.nested(|p| p.type_expr_inner())
    }

    fn type_expr_inner(&mut self) -> PResult<TypeExpr> {
        if self.is_kw(Kw::Fn) {
            let start = self.bump().span;
            self.expect_sym(Sym::LParen, "to start the parameter types")?;
            let mut params = Vec::new();
            while !self.is_sym(Sym::RParen) {
                if self.at_borrow() {
                    let at = self.span();
                    return self.error(at, "a function type's parameters can't be borrowed",
                        "remove `borrow`; write it on the parameters of the function you pass, where it's checked");
                }
                params.push(self.type_expr()?);
                if !self.eat_sym(Sym::Comma) {
                    break;
                }
            }
            self.expect_sym(Sym::RParen, "to close the parameter types")?;
            let ret = if self.eat_sym(Sym::Arrow) { Some(Box::new(self.type_expr()?)) } else { None };
            // `fails E | F` on the same line belongs to this type (ADR 0054).
            let mut errs = Vec::new();
            if matches!(self.peek(), Tok::Ident(n) if n == "fails") {
                let at = self.bump().span;
                if !matches!(self.peek(), Tok::Ident(_)) {
                    return self.error(at, "a function type lists the errors it can fail with", "like `fn(str) -> int fails ParseError`");
                }
                loop {
                    errs.push(self.type_expr()?);
                    if !self.eat_sym(Sym::Bar) {
                        break;
                    }
                }
            }
            return Ok(TypeExpr::Fn(params, ret, errs, start.to(self.prev_span())));
        }
        if self.is_sym(Sym::LParen) {
            let start = self.bump().span;
            let mut items = vec![self.type_expr()?];
            while self.eat_sym(Sym::Comma) && !self.is_sym(Sym::RParen) {
                items.push(self.type_expr()?);
            }
            let end = self.expect_sym(Sym::RParen, "to close the tuple type")?;
            if items.len() == 1 {
                // `(fn(int) -> int)?`: parentheses group a function type, so
                // its `?` applies to it rather than to what it returns.
                if let Some(TypeExpr::Fn(..)) = items.first() {
                    return self.optional(items.remove(0));
                }
                return self.error(start.to(end), "a tuple has two or more parts", "write the type without parentheses");
            }
            return self.optional(TypeExpr::Tuple(items, start.to(end)));
        }
        if self.is_sym(Sym::LBracket) {
            let start = self.bump().span;
            let inner = self.type_expr()?;
            let end = self.expect_sym(Sym::RBracket, "to close the array type")?;
            return self.optional(TypeExpr::Array(Box::new(inner), start.to(end)));
        }
        if self.is_sym(Sym::LBrace) {
            let start = self.bump().span;
            let key = self.type_expr()?;
            self.expect_sym(Sym::Colon, "between the key and value types, as in `{str: int}`")?;
            let value = self.type_expr()?;
            let end = self.expect_sym(Sym::RBrace, "to close the map type")?;
            return self.optional(TypeExpr::Map(Box::new(key), Box::new(value), start.to(end)));
        }
        let (mut name, mut span) = self.ident("a type")?;
        if self.is_sym(Sym::Dot) && matches!(self.peek_at(1), Tok::Ident(_)) {
            // `shapes.Shape`: a type reached through a module.
            self.bump();
            let (part, end) = self.ident("a type")?;
            name = format!("{name}.{part}");
            span = span.to(end);
        }
        if self.is_sym(Sym::Lt) {
            let span = self.span();
            return self.error(span, "generic types use square brackets, and arrays are written `[T]`", "write `[int]` instead of `Array<int>`");
        }
        if self.eat_sym(Sym::LBracket) {
            // `Page[int]`: a generic type with its type arguments.
            let mut args = Vec::new();
            while !self.is_sym(Sym::RBracket) {
                args.push(self.type_or_union()?);
                if !self.eat_sym(Sym::Comma) {
                    break;
                }
            }
            let end = self.expect_sym(Sym::RBracket, "to close the type arguments")?;
            if args.is_empty() {
                return self.error(span.to(end), format!("`{name}[]` gives no type arguments"), format!("give one, like `{name}[int]`"));
            }
            return self.optional(TypeExpr::Applied(name, args, span.to(end)));
        }
        self.optional(TypeExpr::Name(name, span))
    }

    /// A type followed by `?`.
    fn optional(&mut self, t: TypeExpr) -> PResult<TypeExpr> {
        if !self.is_sym(Sym::Question) {
            return Ok(t);
        }
        let q = self.bump().span;
        if self.is_sym(Sym::Question) {
            let span = self.span();
            return self.error(span, "`T??` would mean the same as `T?`", "write one `?`");
        }
        let span = t.span().to(q);
        Ok(TypeExpr::Opt(Box::new(t), span))
    }
}

pub fn sym_text(s: Sym) -> &'static str {
    use Sym::*;
    match s {
        LParen => "(", RParen => ")", LBracket => "[", RBracket => "]", LBrace => "{", RBrace => "}",
        Comma => ",", Dot => ".", DotDot => "..", DotDotEq => "..=", Ellipsis => "...", Colon => ":", Arrow => "->", FatArrow => "=>",
        Eq => "=", EqEq => "==", NotEq => "!=", Lt => "<", Le => "<=", Gt => ">", Ge => ">=",
        Plus => "+", Minus => "-", Star => "*", Slash => "/", SlashSlash => "//", Percent => "%",
        PlusEq => "+=", MinusEq => "-=", StarEq => "*=", SlashEq => "/=", Bar => "|", Question => "?", Bang => "!",
        Amp => "&", Caret => "^", Tilde => "~", Shl => "<<", Shr => ">>",
        AmpEq => "&=", BarEq => "|=", CaretEq => "^=", ShlEq => "<<=", ShrEq => ">>=",
    }
}

#[test]
fn recursive_parser_budget_rejects_deep_inputs() {
    for source in [
        format!("fn main() = {}1", "not ".repeat(200)),
        format!("fn main() = {}1{}", "(".repeat(200), ")".repeat(200)),
        format!("fn f(x: {}int{}) {{}}", "[".repeat(200), "]".repeat(200)),
    ] {
        let (_, diagnostics) = parse(&source);
        assert!(!diagnostics.is_empty());
    }
}

#[test]
fn execution_declarations_survive_formatting() {
    let src = "async fn work() {}\nsync fn main() { work() }\n";
    let formatted = crate::fmt::format(src);
    let (program, errors) = parse(&formatted);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(program.fns[0].asynchronous);
    assert!(!program.fns[0].synchronous);
    assert!(program.fns[1].synchronous);
    assert!(!program.fns[1].asynchronous);
    let (_, _, errors) = parse_module("export async fn work() {}\n");
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn sealed_and_opaque_follow_a_records_fields() {
    let (program, errors) = parse("type Key(bytes: [byte]) sealed opaque json(case: camel)\ntype Money(minor: int)\n    sealed\ntype Plain(sealed: bool)\n");
    assert!(errors.is_empty(), "{errors:?}");
    let access: Vec<(bool, bool)> = program.types.iter().map(|t| (t.access.sealed.is_some(), t.access.opaque.is_some())).collect();
    assert_eq!(access, [(true, true), (true, false), (false, false)]);
    assert_eq!(program.types[0].json.len(), 1);
    let (_, errors) = parse("type Key(bytes: [byte]) sealed sealed\n");
    assert_eq!(errors[0].message, "`sealed` is written once");
    let (program, errors) = parse("type Sql(text: str) sealed opaque literal\n");
    assert!(errors.is_empty() && program.types[0].access.literal.is_some(), "{errors:?}");
    let (program, errors) = parse("type Secret[T](value: T) opaque without(Encode, Eq) json(case: camel)\ntype Shape = Dot | Box(w: int) without(Hash)\n");
    assert!(errors.is_empty(), "{errors:?}");
    let names = |i: usize| program.types[i].access.without.as_ref().map(|(n, _)| n.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>());
    assert_eq!(names(0), Some(vec!["Encode".to_string(), "Eq".to_string()]));
    assert_eq!(names(1), Some(vec!["Hash".to_string()]));
    assert_eq!(program.types[0].json.len(), 1);
}

#[test]
fn builtin_marks_a_function_or_type_and_is_a_name_elsewhere() {
    let (program, _, errors) = parse_module("export builtin fn known(x: int) -> int = x\nexport fn written[T](v: T) -> str = builtin\nexport builtin type Known(x: int)\nfn f(builtin: int) -> int = builtin * 2\n");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(matches!(program.fns[0].builtin, Some(BuiltinMark::Known(_))));
    assert!(matches!(program.fns[1].builtin, Some(BuiltinMark::Compiler(_))) && matches!(program.fns[1].body, FnBody::Builtin(_)));
    assert!(program.types[0].builtin.is_some());
    assert!(program.fns[2].builtin.is_none() && matches!(program.fns[2].body, FnBody::Expr(_)));
    let (_, errors) = parse("builtin fn twice() -> int = builtin\n");
    assert_eq!(errors[0].message, "`builtin fn` has a body written in fastc");
}
