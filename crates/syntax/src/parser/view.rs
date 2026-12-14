//! `view` declarations (docs/ui-grammar.md). The UI grammar extends the
//! existing expression grammar: properties go in parentheses, children in
//! a trailing block, and every value is an ordinary Fastc expression.

use super::*;
use crate::ui::ast::*;

/// Most items one UI block may hold; more is a structural budget error.
const MAX_UI_ITEMS: usize = 4096;

impl Parser {
    /// `view Name`, `client view Name` or `server view Name` at the start of
    /// a declaration. `view` stays an ordinary name everywhere else.
    pub(super) fn at_view_decl(&self) -> bool {
        let view_at = |n: usize| matches!(self.peek_at(n), Tok::Ident(w) if w == "view") && matches!(self.peek_at(n + 1), Tok::Ident(_));
        view_at(0) || (matches!(self.peek(), Tok::Ident(w) if w == "client" || w == "server") && view_at(1))
    }

    pub(super) fn view_decl(&mut self) -> PResult<ViewDecl> {
        let start = self.span();
        let declared = match self.peek() {
            Tok::Ident(w) if w == "client" => Some((Execution::Client, self.bump().span)),
            Tok::Ident(w) if w == "server" => Some((Execution::Server, self.bump().span)),
            _ => None,
        };
        self.bump(); // view
        let (name, name_span) = self.ident("a view name")?;
        if self.is_sym(Sym::LBracket) {
            let span = self.span();
            return self.error(span, "views can't take type parameters yet", "use concrete parameter types");
        }
        let params = if self.eat_sym(Sym::LParen) {
            let params = self.params("parameter")?;
            self.expect_sym(Sym::RParen, "to close the parameter list")?;
            params
        } else {
            Vec::new()
        };
        if self.is_sym(Sym::Arrow) {
            let span = self.span();
            return self.error(span, "a view has no return type", "views always produce a View; remove `-> …`");
        }
        if !self.is_sym(Sym::LBrace) {
            let span = self.span();
            let found = Self::describe(self.peek());
            return self.error(span, format!("expected `{{` to start the body of view `{name}`, found {found}"), "");
        }
        let body = self.ui_block()?;
        Ok(ViewDecl { name, name_span, declared, params, body, span: start.to(self.prev_span()) })
    }

    fn ui_block(&mut self) -> PResult<UiBlock> {
        self.nested(|p| p.ui_block_inner())
    }

    fn ui_block_inner(&mut self) -> PResult<UiBlock> {
        let start = self.expect_sym(Sym::LBrace, "to start a UI block")?;
        let mut items = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RBrace) || *self.peek() == Tok::Eof {
                break;
            }
            if items.len() >= MAX_UI_ITEMS {
                let span = self.span();
                return self.error(span, "UI block item budget exceeded", "split the block into smaller views");
            }
            match self.ui_item() {
                Ok(item) => {
                    items.push(item);
                    match self.peek() {
                        Tok::Newline => {
                            self.bump();
                        }
                        Tok::Sym(Sym::RBrace) | Tok::Eof => {}
                        t => {
                            let found = Self::describe(t);
                            let span = self.span();
                            let _: PResult<()> = self.error(span, format!("expected a new line after the UI item, found {found}"),
                                "put each child on its own line, or end the block with `}`");
                            self.synchronize();
                        }
                    }
                }
                Err(()) => self.synchronize(),
            }
        }
        let end = self.expect_sym(Sym::RBrace, "to close the UI block")?;
        Ok(UiBlock { items, span: start.to(end) })
    }

    fn ui_item(&mut self) -> PResult<UiItem> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Ident(w) if w == "state" && matches!(self.peek_at(1), Tok::Ident(_)) => {
                self.bump();
                let (name, name_span) = self.ident("a state name")?;
                let ty = if self.eat_sym(Sym::Colon) { Some(self.type_expr()?) } else { None };
                self.expect_sym(Sym::Eq, "after the state name: state needs an initial value")?;
                let init = self.expr()?;
                Ok(UiItem::State { name, name_span, ty, init, span: start.to(self.prev_span()) })
            }
            Tok::Ident(w) if w == "derive" && matches!(self.peek_at(1), Tok::Ident(_)) && *self.peek_at(2) == Tok::Sym(Sym::Eq) => {
                self.bump();
                let (name, name_span) = self.ident("a derived value name")?;
                self.bump(); // =
                let value = self.expr()?;
                Ok(UiItem::Derive { name, name_span, value, span: start.to(self.prev_span()) })
            }
            Tok::Kw(Kw::If) => self.nested(|p| p.ui_if()),
            Tok::Kw(Kw::For) => self.nested(|p| p.ui_for()),
            Tok::Kw(Kw::Match) => self.nested(|p| p.ui_match()),
            Tok::Ident(_) if matches!(self.peek_at(1), Tok::Sym(Sym::LParen) | Tok::Sym(Sym::LBrace)) => {
                // Parse a node; if more expression follows (`f(x) + 1`),
                // reparse the whole child as an ordinary expression.
                let saved = self.pos;
                let saved_diags = self.diags.len();
                let node = self.ui_node();
                if node.is_ok() && matches!(self.peek(), Tok::Newline | Tok::Sym(Sym::RBrace) | Tok::Eof) {
                    return node.map(UiItem::Node);
                }
                let had_block = matches!(&node, Ok(n) if n.block.is_some());
                if had_block {
                    // A trailing block was consumed: this can only be a node.
                    return node.map(UiItem::Node);
                }
                self.pos = saved;
                self.diags.truncate(saved_diags);
                Ok(UiItem::Expr(self.expr()?))
            }
            Tok::Kw(Kw::Mut) | Tok::Kw(Kw::Return) | Tok::Kw(Kw::While) | Tok::Kw(Kw::Fail) => {
                let span = self.span();
                let found = Self::describe(self.peek());
                self.error(span, format!("{found} is a statement and can't be a view child"),
                    "views describe markup; put statements in `on.click: { … }` handlers or in a function")
            }
            _ => Ok(UiItem::Expr(self.expr()?)),
        }
    }

    fn ui_node(&mut self) -> PResult<UiNode> {
        let (name, name_span) = self.ident("an element or view name")?;
        let args = if self.is_sym(Sym::LParen) { Some(self.ui_args()?) } else { None };
        let block = if self.is_sym(Sym::LBrace) { Some(self.ui_block()?) } else { None };
        Ok(UiNode { name, name_span, args, block, span: name_span.to(self.prev_span()) })
    }

    fn ui_args(&mut self) -> PResult<Vec<UiArg>> {
        self.expect_sym(Sym::LParen, "")?;
        let mut args = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RParen) {
                break;
            }
            if args.len() >= 256 {
                let span = self.span();
                return self.error(span, "too many properties", "split the element or view");
            }
            args.push(self.ui_arg()?);
            self.skip_newlines();
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.skip_newlines();
        self.expect_sym(Sym::RParen, "to close the property list")?;
        Ok(args)
    }

    /// The property path `a.b.c:` if one starts here; the position is left
    /// unchanged when none does.
    fn ui_property_path(&mut self) -> Option<Vec<(String, Span)>> {
        let saved = self.pos;
        let mut path = Vec::new();
        loop {
            match self.peek().clone() {
                Tok::Ident(n) => {
                    let s = self.bump().span;
                    path.push((n, s));
                }
                // HTML names such as `type` and `for` are Fastc keywords;
                // as a property name, followed by `:`, they are unambiguous.
                Tok::Kw(k) if matches!(self.peek_at(1), Tok::Sym(Sym::Colon) | Tok::Sym(Sym::Dot)) => {
                    let s = self.bump().span;
                    path.push((format!("{k:?}").to_lowercase(), s));
                }
                _ => break,
            }
            if self.is_sym(Sym::Colon) {
                self.bump();
                return Some(path);
            }
            if !self.eat_sym(Sym::Dot) || path.len() >= 8 {
                break;
            }
        }
        self.pos = saved;
        None
    }

    fn ui_arg(&mut self) -> PResult<UiArg> {
        let start = self.span();
        let path = self.ui_property_path();
        let value = if path.is_some() {
            self.skip_newlines();
            if self.is_sym(Sym::LBrace) {
                UiValue::Handler(self.block()?)
            } else if matches!(self.peek(), Tok::Ident(w) if w == "bind") && matches!(self.peek_at(1), Tok::Ident(_))
                && matches!(self.peek_at(2), Tok::Sym(Sym::Comma) | Tok::Sym(Sym::RParen) | Tok::Newline)
            {
                self.bump();
                let (name, span) = self.ident("a state name")?;
                UiValue::Bind(name, span)
            } else if matches!(self.peek(), Tok::Sym(Sym::Comma) | Tok::Sym(Sym::RParen)) {
                // `name:` alone: the value is the name itself, as in calls.
                let path = path.as_ref().expect("a path");
                if path.len() != 1 {
                    let span = self.span();
                    return self.error(span, "a dotted property needs a value", "write `aria.label: \"…\"`");
                }
                UiValue::Expr(Expr { kind: ExprKind::Name(path[0].0.clone()), span: path[0].1 })
            } else {
                UiValue::Expr(self.expr()?)
            }
        } else if self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "a handler block needs a property name", "write `on.click: { … }`");
        } else {
            UiValue::Expr(self.expr()?)
        };
        Ok(UiArg { path, value, span: start.to(self.prev_span()) })
    }

    fn ui_if(&mut self) -> PResult<UiItem> {
        let saved = self.pos;
        let start = self.bump().span; // if
        let cond = self.expr()?;
        if self.is_kw(Kw::Then) {
            // `if c then a else b`: an ordinary conditional expression whose
            // value is the child, placed by type like any other expression.
            self.pos = saved;
            return Ok(UiItem::Expr(self.expr()?));
        }
        let then = self.ui_block()?;
        let saved = self.pos;
        self.skip_newlines();
        let els = if self.eat_kw(Kw::Else) {
            if self.is_kw(Kw::If) {
                let item = self.nested(|p| p.ui_if())?;
                let span = match &item { UiItem::If { span, .. } => *span, _ => self.prev_span() };
                Some(UiBlock { items: vec![item], span })
            } else {
                Some(self.ui_block()?)
            }
        } else {
            self.pos = saved;
            None
        };
        Ok(UiItem::If { cond, then, els, span: start.to(self.prev_span()) })
    }

    fn ui_for(&mut self) -> PResult<UiItem> {
        let start = self.bump().span; // for
        let (name, name_span) = self.ident("a loop variable")?;
        if !self.eat_kw(Kw::In) {
            let span = self.span();
            return self.error(span, "expected `in` after the loop variable", "write `for item in items by item.id { … }`");
        }
        let iter = self.expr()?;
        if !matches!(self.peek(), Tok::Ident(w) if w == "by") {
            let span = self.span();
            return self.error(span, "a UI loop needs a key", format!("write `for {name} in … by {name}.id {{ … }}`; keys must be unique"));
        }
        self.bump();
        let key = self.expr()?;
        let body = self.ui_block()?;
        let saved = self.pos;
        self.skip_newlines();
        let empty = if matches!(self.peek(), Tok::Ident(w) if w == "empty") && *self.peek_at(1) == Tok::Sym(Sym::LBrace) {
            self.bump();
            Some(self.ui_block()?)
        } else {
            self.pos = saved;
            None
        };
        Ok(UiItem::For { name, name_span, iter, key, body, empty, span: start.to(self.prev_span()) })
    }

    fn ui_match(&mut self) -> PResult<UiItem> {
        let start = self.bump().span; // match
        let scrut = self.expr()?;
        self.expect_sym(Sym::LBrace, "to start the arms of the `match`")?;
        let mut arms = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RBrace) || *self.peek() == Tok::Eof {
                break;
            }
            let astart = self.span();
            let pat = self.pattern()?;
            let guard = if self.eat_kw(Kw::If) { Some(self.expr()?) } else { None };
            self.expect_sym(Sym::FatArrow, "after the pattern")?;
            let body = if self.is_sym(Sym::LBrace) {
                self.ui_block()?
            } else {
                let item = self.ui_item()?;
                UiBlock { items: vec![item], span: astart.to(self.prev_span()) }
            };
            arms.push(UiArm { pat, guard, body, span: astart.to(self.prev_span()) });
            if !matches!(self.peek(), Tok::Newline | Tok::Sym(Sym::RBrace)) {
                let span = self.span();
                let found = Self::describe(self.peek());
                return self.error(span, format!("expected a new line after the arm, found {found}"), "put each arm on its own line");
            }
        }
        let end = self.expect_sym(Sym::RBrace, "to close the `match`")?;
        if arms.is_empty() {
            return self.error(start.to(end), "this `match` has no arms", "add one per case: `pattern => { … }`");
        }
        Ok(UiItem::Match { scrut, arms, span: start.to(end) })
    }
}
