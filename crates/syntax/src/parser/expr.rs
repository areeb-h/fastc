//! Expressions (Pratt), calls and string interpolation.
//!
//! Binding power, loosest first (Python's order for the bitwise operators,
//! so `x & 1 == 0` is `(x & 1) == 0`; ADR 0011):
//!   or < and < not < comparisons (non-associative) < | < ^ < & < << >>
//!   < ranges < + - < * / // % < unary - ~ < postfix

use super::*;

impl Parser {
    /// An expression, possibly followed by `catch`, which binds loosest:
    /// `a + f() catch 0` is `(a + f()) catch 0`.
    pub fn expr(&mut self) -> PResult<Expr> {
        self.nested(|p| p.expr_inner())
    }

    fn expr_inner(&mut self) -> PResult<Expr> {
        let e = self.expr_bp(0)?;
        if !self.eat_kw(Kw::Catch) {
            return Ok(e);
        }
        // `catch e { … }` is a block handler, except in an `if`, `while`,
        // `for` or `match` head, where that `{` starts the body: there
        // `catch e {` is the value `e` (ADR 0082).
        let block = matches!(self.peek_at(1), Tok::Sym(Sym::LBrace)) && self.head_level != Some(self.level());
        let bind = match (self.peek().clone(), self.peek_at(1)) {
            (Tok::Ident(n), Tok::Sym(Sym::FatArrow)) => {
                let s = self.bump().span;
                self.bump(); // =>
                Some((n, s))
            }
            (Tok::Ident(n), Tok::Sym(Sym::LBrace)) if block => {
                let s = self.bump().span;
                self.refuse_arms(&n)?;
                let b = self.block()?;
                let span = e.span.to(self.prev_span());
                let handler = Box::new(Handler::Block(b));
                return Ok(Expr { kind: ExprKind::Catch { value: Box::new(e), bind: Some((n, s)), handler }, span });
            }
            _ => None,
        };
        let handler = match self.peek() {
            Tok::Kw(Kw::Return | Kw::Fail | Kw::Break | Kw::Continue) => Handler::Jump(self.stmt()?),
            Tok::Sym(Sym::LBrace) => Handler::Value(self.braced_handler(bind.is_some())?),
            _ => Handler::Value(self.expr_bp(0)?),
        };
        let span = e.span.to(self.prev_span());
        Ok(Expr { kind: ExprKind::Catch { value: Box::new(e), bind, handler: Box::new(handler) }, span })
    }

    /// At the `{` of a `catch name { … }` block: refuses one written as
    /// `match` arms (`NotFound(id) => …`), whose own errors would mislead.
    /// `Name => …` alone in the block is a lambda the block gives.
    fn refuse_arms(&mut self, name: &str) -> PResult<()> {
        let inner = self.level() + 1;
        let mut first = self.pos + 1;
        while self.toks[first].tok == Tok::Newline {
            first += 1;
        }
        let mut arrow = first;
        let mut variant = false;
        loop {
            match &self.toks[arrow].tok {
                Tok::Sym(Sym::FatArrow) if self.levels[arrow] == inner => break,
                Tok::Eof => return Ok(()),
                _ if self.levels[arrow] > inner => {}
                Tok::Ident(n) => variant |= n.starts_with(|c: char| c.is_ascii_uppercase()),
                Tok::Sym(Sym::Dot | Sym::Bar | Sym::LParen | Sym::RParen) => {}
                _ => return Ok(()),
            }
            arrow += 1;
        }
        let more = || {
            let mut i = arrow;
            while self.levels[i] >= inner && self.toks[i].tok != Tok::Eof {
                if self.toks[i].tok == Tok::Newline && self.levels[i] == inner && self.levels[i + 1] >= inner && self.toks[i + 1].tok != Tok::Newline {
                    return true;
                }
                i += 1;
            }
            false
        };
        if !variant || (arrow == first + 1 && !more()) {
            return Ok(());
        }
        let span = self.toks[first].span.to(self.toks[arrow - 1].span);
        let name = if name == "_" { "e" } else { name };
        self.error(span, "a `catch` block holds statements, not `match` arms", format!("match the error: `catch {name} => match {name} {{ … }}`"))
    }

    /// A `catch` handler value starting with `{`: a map literal
    /// (`catch {}`, `catch _ => {}`). A `{ … }` of statements there is a
    /// block handler written the wrong way, and the map parser's own
    /// errors would mislead.
    fn braced_handler(&mut self, after_arrow: bool) -> PResult<Expr> {
        let (start, diags) = (self.span(), self.diags.len());
        match self.expr_bp(0) {
            Ok(e) => Ok(e),
            Err(()) => {
                self.diags.truncate(diags);
                let msg = if after_arrow {
                    "a `catch` handler after `=>` is one expression, not a block"
                } else {
                    "`catch { … }` is a map value, not a block"
                };
                self.error(start, msg, "for statements, name the error and write the block without `=>`: `catch e { … }` (`catch _ { … }` if it isn't used)")
            }
        }
    }

    pub(super) fn infix(&self) -> Option<(BinOp, u8)> {
        let op = match self.peek() {
            Tok::Kw(Kw::Or) => (BinOp::Or, 1),
            Tok::Kw(Kw::And) => (BinOp::And, 2),
            // Membership shares comparison precedence; it lowers to contains.
            Tok::Kw(Kw::In) => (BinOp::Eq, 4),
            Tok::Kw(Kw::Not) if *self.peek_at(1) == Tok::Kw(Kw::In) => (BinOp::Eq, 4),
            Tok::Sym(Sym::EqEq) => (BinOp::Eq, 4),
            Tok::Sym(Sym::NotEq) => (BinOp::Ne, 4),
            Tok::Sym(Sym::Lt) => (BinOp::Lt, 4),
            Tok::Sym(Sym::Le) => (BinOp::Le, 4),
            Tok::Sym(Sym::Gt) => (BinOp::Gt, 4),
            Tok::Sym(Sym::Ge) => (BinOp::Ge, 4),
            Tok::Sym(Sym::Bar) => (BinOp::BitOr, 5),
            Tok::Sym(Sym::Caret) => (BinOp::BitXor, 6),
            Tok::Sym(Sym::Amp) => (BinOp::BitAnd, 7),
            Tok::Sym(Sym::Shl) => (BinOp::Shl, 8),
            Tok::Sym(Sym::Shr) => (BinOp::Shr, 8),
            Tok::Sym(Sym::Plus) => (BinOp::Add, 10),
            Tok::Sym(Sym::Minus) => (BinOp::Sub, 10),
            Tok::Sym(Sym::Star) => (BinOp::Mul, 11),
            Tok::Sym(Sym::Slash) => (BinOp::Div, 11),
            Tok::Sym(Sym::SlashSlash) => (BinOp::IntDiv, 11),
            Tok::Sym(Sym::Percent) => (BinOp::Mod, 11),
            _ => return None,
        };
        Some(op)
    }

    pub(super) fn expr_bp(&mut self, min_bp: u8) -> PResult<Expr> {
        self.nested(|p| p.expr_bp_inner(min_bp))
    }

    fn expr_bp_inner(&mut self, min_bp: u8) -> PResult<Expr> {
        let mut lhs = self.prefix()?;
        let mut chain = 0;
        loop {
            // ranges: non-associative, between shifts and `+`
            // `s[a..]` leaves the `..` to the slice.
            let open_end = *self.peek_at(1) == Tok::Sym(Sym::RBracket);
            if (self.is_sym(Sym::DotDot) || self.is_sym(Sym::DotDotEq)) && min_bp <= 9 && !open_end {
                chain += 1;
                if chain > 64 { return self.error(self.span(), "expression chain budget exceeded", "split the expression into bindings"); }
                let inclusive = self.bump().tok == Tok::Sym(Sym::DotDotEq);
                let end = self.expr_bp(10)?;
                let span = lhs.span.to(end.span);
                lhs = Expr { kind: ExprKind::Range { start: Box::new(lhs), end: Box::new(end), inclusive }, span };
                continue;
            }
            let Some((op, bp)) = self.infix() else { break };
            if bp < min_bp || (bp == min_bp && bp == 4) {
                if bp == 4 && min_bp == 4 + 1 {
                    let span = self.span();
                    return self.error(span, "comparisons can't be chained", "write `a < b and b < c`");
                }
                break;
            }
            chain += 1;
            if chain > 64 { return self.error(self.span(), "expression chain budget exceeded", "split the expression into bindings"); }
            let membership = self.is_kw(Kw::In) || self.is_kw(Kw::Not);
            let negated = membership && self.is_kw(Kw::Not);
            let op_span = self.bump().span;
            if negated { self.bump(); }
            self.skip_newlines(); // a trailing operator continues the expression
            let rhs = self.expr_bp(bp + 1)?;
            if bp == 4 && self.infix().is_some_and(|(_, b)| b == 4) {
                let span = self.span();
                return self.error(span, "comparisons can't be chained", "write `a < b and b < c`");
            }
            let span = lhs.span.to(rhs.span);
            lhs = if membership {
                // Like receiver.contains(needle), evaluate the receiver first.
                let contains = Expr { kind: ExprKind::Method { recv: Box::new(rhs), name: "contains".into(), name_span: op_span, targs: Vec::new(), args: vec![lhs], named: Box::new([]) }, span };
                if negated { Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(contains)), span } } else { contains }
            } else {
                Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span }
            };
        }
        Ok(lhs)
    }

    /// After `base[`: an index, or a slice (`s[a..b]`, `s[a..]`, `s[..b]`).
    fn index_or_slice(&mut self, base: Expr) -> PResult<Expr> {
        let (start, end) = if self.is_sym(Sym::DotDot) || self.is_sym(Sym::DotDotEq) {
            let dots = self.bump();
            if dots.tok == Tok::Sym(Sym::DotDotEq) {
                return self.error(dots.span, "a slice's end is exclusive: `s[..b]`", "to include byte b, write `s[..b + 1]`");
            }
            if self.is_sym(Sym::RBracket) {
                return self.error(dots.span, "`[..]` is the whole value", "use the value itself");
            }
            (None, Some(self.expr()?))
        } else {
            let idx = self.expr()?;
            if self.is_sym(Sym::Colon) {
                let span = self.span();
                return self.error(span, "slices use ranges: `s[1..3]`", "");
            }
            match idx.kind {
                ExprKind::Range { inclusive: true, .. } => {
                    return self.error(idx.span, "a slice's end is exclusive: `s[a..b]`", "to include byte b, write `s[a..b + 1]`");
                }
                ExprKind::Range { start, end, .. } => (Some(*start), Some(*end)),
                _ if self.is_sym(Sym::DotDot) => {
                    self.bump();
                    (Some(idx), None)
                }
                _ => {
                    let close = self.expect_sym(Sym::RBracket, "to close the index")?;
                    let span = base.span.to(close);
                    return Ok(Expr { kind: ExprKind::Index(Box::new(base), Box::new(idx)), span });
                }
            }
        };
        let close = self.expect_sym(Sym::RBracket, "to close the slice")?;
        let span = base.span.to(close);
        Ok(Expr { kind: ExprKind::Slice { base: Box::new(base), start: start.map(Box::new), end: end.map(Box::new) }, span })
    }

    pub(super) fn prefix(&mut self) -> PResult<Expr> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Kw(Kw::Not) => {
                self.bump();
                let e = self.expr_bp(3)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(e)), span })
            }
            Tok::Sym(Sym::Bang) => {
                self.bump();
                let _: PResult<()> = self.error(start, "`!` is not an operator in fastc", "use `not`");
                let e = self.expr_bp(3)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(e)), span })
            }
            Tok::Sym(Sym::Minus) => {
                self.bump();
                let e = self.expr_bp(12)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::Neg, Box::new(e)), span })
            }
            Tok::Sym(Sym::Tilde) => {
                self.bump();
                let e = self.expr_bp(12)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::BitNot, Box::new(e)), span })
            }
            _ => {
                let e = self.primary()?;
                self.postfix(e)
            }
        }
    }

    pub(super) fn postfix(&mut self, mut e: Expr) -> PResult<Expr> {
        let mut chain = 0;
        loop {
            if chain >= 64 && matches!(self.peek(), Tok::Sym(Sym::Question | Sym::Dot | Sym::LBracket | Sym::LParen)) {
                return self.error(self.span(), "postfix chain budget exceeded", "split the chain into bindings");
            }
            chain += 1;
            if matches!(self.peek(), Tok::Ident(w) if w == "with") && *self.peek_at(1) == Tok::Sym(Sym::LParen) {
                // `value with (field: v, …)` (ADR 0055).
                self.bump();
                let mut fields = Vec::new();
                for a in self.call_args()? {
                    match a.label {
                        Some((label, span)) if !a.spread => fields.push((label, span, a.value)),
                        _ => return self.error(a.value.span, "`with` takes the fields to change, by name", "like `p with (x: 1)`"),
                    }
                }
                if fields.is_empty() {
                    let span = self.prev_span();
                    return self.error(span, "`with` needs a field to change", "like `p with (x: 1)`");
                }
                let span = e.span.to(self.prev_span());
                e = Expr { kind: ExprKind::With { base: Box::new(e), fields }, span };
            } else if self.is_sym(Sym::Question) {
                let q = self.bump().span;
                let span = e.span.to(q);
                e = Expr { kind: ExprKind::Try(Box::new(e)), span };
            } else if self.is_sym(Sym::Dot) {
                self.bump();
                let (name, name_span) = match self.peek().clone() {
                    Tok::Int(i) => (i.to_string(), self.bump().span),
                    _ => self.ident("a field or method name")?,
                };
                let targs = self.type_args().unwrap_or_default();
                let module_ctor = name.starts_with(|c: char| c.is_ascii_uppercase()) && self.is_sym(Sym::LParen);
                if let (true, ExprKind::Name(module)) = (module_ctor, &e.kind) {
                    // `shapes.Circle(r: 1.0)`: a constructor reached through a
                    // module, with the labels a constructor takes.
                    let name = format!("{module}.{name}");
                    let args = self.call_args()?;
                    let span = e.span.to(self.prev_span());
                    e = Expr { kind: ExprKind::Call { name, name_span, targs, args }, span };
                } else if self.is_sym(Sym::LParen) {
                    let mut args = Vec::new();
                    let mut named = Vec::new();
                    for a in self.call_args()? {
                        match a.label {
                            _ if a.spread => return self.error(a.value.span, "`...` is for building records", "pass the arguments one by one"),
                            Some((label, span)) => named.push((label, span, a.value)),
                            None if !named.is_empty() => return self.error(a.value.span, "an argument by position can't follow a named one",
                                "put the arguments by position first"),
                            None => args.push(a.value),
                        }
                    }
                    let span = e.span.to(self.prev_span());
                    e = Expr { kind: ExprKind::Method { recv: Box::new(e), name, name_span, targs, args, named: named.into_boxed_slice() }, span };
                } else {
                    let span = e.span.to(name_span);
                    e = Expr { kind: ExprKind::Field { base: Box::new(e), name, name_span }, span };
                }
            } else if self.is_sym(Sym::LBracket) {
                self.bump();
                e = self.index_or_slice(e)?;
            } else if self.is_sym(Sym::LParen) && (!matches!(e.kind, ExprKind::Name(_)) || self.toks[self.pos - 1].tok == Tok::Sym(Sym::RParen)) {
                // The value of `ops["add"]`, `make(1)` or `(f)`, called.
                let args = self.call_args()?;
                let span = e.span.to(self.prev_span());
                e = Expr { kind: ExprKind::CallValue(Box::new(e), args), span };
            } else {
                return Ok(e);
            }
        }
    }

    /// `[T, U]` directly after a name and directly before `(`: explicit
    /// type arguments (ADR 0058). `fs[i](x)` calls an element (ADR 0133) and
    /// reads the same: the checker, knowing what `fs` is, tells them apart.
    /// When what's inside isn't types, nothing is consumed and it is read
    /// as indexing here.
    pub(super) fn type_args(&mut self) -> Option<Vec<TypeExpr>> {
        if !self.is_sym(Sym::LBracket) || self.span().start != self.prev_span().end {
            return None;
        }
        let mut depth = 0usize;
        let mut i = self.pos;
        loop {
            match &self.toks.get(i)?.tok {
                Tok::Sym(Sym::LBracket) => depth += 1,
                Tok::Sym(Sym::RBracket) => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Tok::Eof => return None,
                _ => {}
            }
            i += 1;
        }
        if self.toks.get(i + 1).map(|t| &t.tok) != Some(&Tok::Sym(Sym::LParen)) {
            return None;
        }
        let (pos, diags) = (self.pos, self.diags.len());
        self.bump();
        let mut targs = Vec::new();
        while let Ok(t) = self.type_or_union() {
            targs.push(t);
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        if self.pos == i && !targs.is_empty() && self.diags.len() == diags {
            self.bump();
            return Some(targs);
        }
        self.pos = pos;
        self.diags.truncate(diags);
        None
    }

    /// Call arguments, which may be labeled (`x: 1`) or spread (`...p`).
    pub(super) fn call_args(&mut self) -> PResult<Vec<Arg>> {
        self.expect_sym(Sym::LParen, "")?;
        let mut args = Vec::new();
        while !self.is_sym(Sym::RParen) {
            let spread = self.eat_sym(Sym::Ellipsis);
            let label = match (self.peek().clone(), self.peek_at(1)) {
                (Tok::Ident(n), Tok::Sym(Sym::Colon)) if !spread => {
                    let s = self.bump().span;
                    self.bump(); // :
                    Some((n, s))
                }
                _ => None,
            };
            let value = if matches!(self.peek(), Tok::Sym(Sym::Comma | Sym::RParen)) {
                if let Some((name, span)) = &label { Expr { kind: ExprKind::Name(name.clone()), span: *span } }
                else { self.expr()? }
            } else { self.expr()? };
            args.push(Arg { label, spread, value });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RParen, "to close the argument list")?;
        Ok(args)
    }

    pub(super) fn primary(&mut self) -> PResult<Expr> {
        let start = self.span();
        let tok = self.peek().clone();
        let kind = match tok {
            Tok::Int(v) => {
                self.bump();
                ExprKind::Int(v)
            }
            Tok::Float(v, exact) => {
                self.bump();
                ExprKind::Float(v, exact)
            }
            Tok::Byte(v) => {
                self.bump();
                ExprKind::Byte(v)
            }
            Tok::Kw(Kw::True) => {
                self.bump();
                ExprKind::Bool(true)
            }
            Tok::Kw(Kw::None) => {
                self.bump();
                ExprKind::None
            }
            Tok::Kw(Kw::False) => {
                self.bump();
                ExprKind::Bool(false)
            }
            Tok::Str(pieces) => {
                self.bump();
                ExprKind::Str(self.str_parts(pieces)?)
            }
            Tok::Sql(database, pieces) => {
                self.bump();
                ExprKind::Sql { database, parts: self.sql_parts(pieces)? }
            }
            Tok::Ident(name) if name == "transaction" && matches!(self.peek_at(1), Tok::Ident(_)) && self.head_level != Some(self.level()) => {
                return self.transaction(start);
            }
            Tok::Ident(name) => {
                self.bump();
                if self.lambda_arrow() {
                    return self.lambda(vec![(name, start)], Vec::new(), start);
                }
                if self.is_sym(Sym::Arrow) {
                    let span = self.span();
                    return self.error(span, "lambdas use `=>`, not `->`", format!("write `{name} => …`"));
                }
                let targs = self.type_args();
                if self.is_sym(Sym::LParen) {
                    let args = self.call_args()?;
                    ExprKind::Call { name, name_span: start, targs: targs.unwrap_or_default(), args }
                } else {
                    ExprKind::Name(name)
                }
            }
            Tok::Sym(Sym::LParen) => {
                self.bump();
                // `() => x`: a lambda without parameters.
                if self.is_sym(Sym::RParen) && matches!(self.peek_at(1), Tok::Sym(Sym::FatArrow)) && self.guard_level != Some(self.levels[self.pos + 1]) {
                    self.bump();
                    return self.lambda(Vec::new(), Vec::new(), start);
                }
                if self.is_sym(Sym::RParen) && matches!(self.peek_at(1), Tok::Sym(Sym::Arrow)) {
                    let span = self.toks[self.pos + 1].span;
                    return self.error(span, "lambdas use `=>`, not `->`", "write `() => …`");
                }
                // `(a: int, b: int) => …`: typed parameters (ADR 0116).
                if matches!(self.peek(), Tok::Ident(_)) && matches!(self.peek_at(1), Tok::Sym(Sym::Colon)) {
                    return self.typed_lambda(start);
                }
                let mut items = vec![self.expr()?];
                while self.eat_sym(Sym::Comma) && !self.is_sym(Sym::RParen) {
                    items.push(self.expr()?);
                }
                let end = self.expect_sym(Sym::RParen, "to close the parenthesis")?;
                if self.lambda_arrow() {
                    let mut params = Vec::new();
                    for it in items {
                        match it.kind {
                            ExprKind::Name(n) => params.push((n, it.span)),
                            _ => return self.error(it.span, "a lambda's parameters are names", "like `(a, b) => a + b`"),
                        }
                    }
                    return self.lambda(params, Vec::new(), start);
                }
                let kind = if items.len() == 1 { items.pop().unwrap().kind } else { ExprKind::Tuple(items) };
                return Ok(Expr { kind, span: start.to(end) });
            }
            Tok::Sym(Sym::LBracket) => {
                self.bump();
                let mut items = Vec::new();
                while !self.is_sym(Sym::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                self.expect_sym(Sym::RBracket, "to close the array")?;
                ExprKind::Array(items)
            }
            Tok::Sym(Sym::LBrace) => {
                self.bump();
                match self.map_entries() {
                    Ok(entries) => ExprKind::Map(entries),
                    Err(()) => {
                        // Skip to this literal's `}`, so it isn't taken
                        // for the end of the enclosing block.
                        let mut depth = 0;
                        loop {
                            match self.peek() {
                                Tok::Eof => break,
                                Tok::Sym(Sym::LBrace) => depth += 1,
                                Tok::Sym(Sym::RBrace) if depth == 0 => {
                                    self.bump();
                                    break;
                                }
                                Tok::Sym(Sym::RBrace) => depth -= 1,
                                _ => {}
                            }
                            self.bump();
                        }
                        return Err(());
                    }
                }
            }
            Tok::Kw(Kw::Match) => return self.match_expr(),
            Tok::Kw(Kw::If) => {
                self.bump();
                let cond = self.head_expr()?;
                if !self.eat_kw(Kw::Then) {
                    let span = self.span();
                    return self.error(span, "expected `then`: an `if` used as a value is written `if c then a else b`", "");
                }
                return self.if_expr_rest(start, cond);
            }
            t @ Tok::Kw(Kw::Return | Kw::Fail | Kw::Break | Kw::Continue) => {
                let found = Self::describe(&t);
                return self.error(
                    start,
                    format!("expected a value, found {found}"),
                    format!("{found} is a statement, not a value: put it on its own line, or write it directly as a `match` arm (`2 => continue`) or a `catch` handler (`x = f() catch _ => continue`)"),
                );
            }
            t => {
                let found = Self::describe(&t);
                return self.error(start, format!("expected a value, found {found}"), "");
            }
        };
        Ok(Expr { kind, span: start.to(self.prev_span()) })
    }

    /// A map literal's entries, after its `{`, through its `}`. Newlines
    /// inside don't end anything.
    fn map_entries(&mut self) -> PResult<Vec<(Expr, Expr)>> {
        let mut entries = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RBrace) {
                break;
            }
            let key = self.expr()?;
            self.expect_sym(Sym::Colon, "between the key and its value, as in `{\"a\": 1}`")?;
            self.skip_newlines();
            entries.push((key, self.expr()?));
            self.skip_newlines();
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RBrace, "to close the map")?;
        Ok(entries)
    }

    /// `(a: int, b: str) => body`, after its `(` (ADR 0116): every
    /// parameter has a type.
    fn typed_lambda(&mut self, start: Span) -> PResult<Expr> {
        let mut params = Vec::new();
        let mut types = Vec::new();
        loop {
            let (name, span) = self.ident("a parameter name")?;
            if !self.is_sym(Sym::Colon) {
                let at = self.span();
                return self.error(at, "expected `:` and a type: a lambda gives every parameter a type, or none",
                    "like `(a: int, b: int) => a + b`, or `(a, b) => a + b`");
            }
            self.bump();
            types.push(Some(self.type_expr()?));
            params.push((name, span));
            if !self.eat_sym(Sym::Comma) || self.is_sym(Sym::RParen) {
                break;
            }
        }
        self.expect_sym(Sym::RParen, "to close the lambda's parameters")?;
        if !self.lambda_arrow() {
            let at = self.span();
            return self.error(at, "expected `=>` and the lambda's body after its typed parameters", "like `(i: int) => i + 1`");
        }
        self.lambda(params, types, start)
    }

    /// The rest of a lambda, at its `=>`: one expression is its body.
    /// `types` is empty for a lambda whose parameters have none.
    fn lambda(&mut self, params: Vec<(String, Span)>, types: Vec<Option<TypeExpr>>, start: Span) -> PResult<Expr> {
        let types = if types.is_empty() { vec![None; params.len()] } else { types };
        self.bump(); // =>
        if self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "a lambda's body is one expression", "for more, write a named function and pass its name");
        }
        let body = self.expr()?;
        let span = start.to(body.span);
        Ok(Expr { kind: ExprKind::Lambda { params, types, body: Box::new(body) }, span })
    }

    /// A `sql` block's pieces: text kept, `$a.b` as a name and fields, and
    /// `$(expr)` parsed as an interpolation hole is.
    pub(super) fn sql_parts(&mut self, pieces: Vec<SqlPiece>) -> PResult<Vec<SqlPart>> {
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                SqlPiece::Text { text, offset } => {
                    let span = Span::new(offset, offset + text.len());
                    parts.push(SqlPart::Text(text, span));
                }
                SqlPiece::Path { names, offset } => {
                    let mut at = offset + 1;
                    let mut e = Expr { kind: ExprKind::Name(names[0].clone()), span: Span::new(offset, at + names[0].len()) };
                    at += names[0].len();
                    for name in &names[1..] {
                        let name_span = Span::new(at + 1, at + 1 + name.len());
                        at = name_span.end as usize;
                        e = Expr { kind: ExprKind::Field { base: Box::new(e), name: name.clone(), name_span }, span: Span::new(offset, at) };
                    }
                    parts.push(SqlPart::Value(e));
                }
                SqlPiece::Splice { src, offset } => {
                    let span = Span::new(offset - 2, offset + src.len() + 1);
                    let shape = "write a predicate's call: `@{matching(s, pattern)}`";
                    if src.trim().is_empty() {
                        return self.error(span, "empty `@{}` in a `sql` block", shape);
                    }
                    let parsed = self.str_parts(vec![StrPiece::Hole { src: src.clone(), offset }]);
                    let call = match parsed?.pop() {
                        Some(StrPart::Hole(e, None)) => *e,
                        _ => return self.error(span, "`@{…}` takes a predicate's call", shape),
                    };
                    match call.kind {
                        ExprKind::Call { name, name_span, targs, args } if targs.is_empty() => {
                            if let Some(a) = args.iter().find(|a| a.label.is_some() || a.spread) {
                                return self.error(a.value.span, "a predicate's arguments are positional", "pass each argument in order, without a name");
                            }
                            parts.push(SqlPart::Splice { name, name_span, args: args.into_iter().map(|a| a.value).collect(), span });
                        }
                        _ => return self.error(call.span, "`@{…}` takes a predicate's call", shape),
                    }
                }
                SqlPiece::Hole { src, offset } => {
                    if src.trim().is_empty() {
                        return self.error(Span::new(offset - 2, offset + src.len() + 1), "empty `$()` in a `sql` block", "put a Fastc expression inside, like `$(year - 1)`");
                    }
                    let parsed = self.str_parts(vec![StrPiece::Hole { src: src.clone(), offset }]);
                    match parsed?.pop() {
                        Some(StrPart::Hole(e, None)) => parts.push(SqlPart::Value(*e)),
                        _ => return self.error(Span::new(offset, offset + src.len()), "a `$(…)` value has no format", "format the value in SQL, or bind it as it is"),
                    }
                }
            }
        }
        Ok(parts)
    }

    pub(super) fn str_parts(&mut self, pieces: Vec<StrPiece>) -> PResult<Vec<StrPart>> {
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                StrPiece::Lit(s) => parts.push(StrPart::Lit(s)),
                StrPiece::Hole { src, offset } => {
                    let (expr_src, spec) = split_spec(&src);
                    let spec = match spec {
                        None => None,
                        Some(text) => match parse_spec(text) {
                            Some(s) if s.width.max(s.prec).is_some_and(|n| n > MAX_SPEC) => {
                                let at = offset + expr_src.len();
                                return self.error(
                                    Span::new(at, offset + src.len()),
                                    format!("a format width or precision is at most {MAX_SPEC}"),
                                    "pad or round the text in code for a longer result",
                                );
                            }
                            Some(s) => Some(s),
                            None => {
                                let at = offset + expr_src.len();
                                return self.error(
                                    Span::new(at, offset + src.len()),
                                    format!("invalid format spec `:{text}`"),
                                    "use [<>^ or 0][width][.precision], like `{x:>8}`, `{n:06}` or `{x:.2}`",
                                );
                            }
                        },
                    };
                    if expr_src.trim().is_empty() {
                        return self.error(Span::new(offset - 1, offset + src.len() + 1), "empty `{}` in string", "put an expression inside, or write `{{}}` for literal braces");
                    }
                    self.interpolation_bytes = self.interpolation_bytes.saturating_add(expr_src.len());
                    if self.interpolation_bytes > 8 * 1024 * 1024 {
                        return self.error(Span::new(offset, offset + expr_src.len()), "interpolation work budget exceeded", "split the interpolated expression");
                    }
                    let (mut toks, diags) = lex(expr_src, offset);
                    let lexical_failure = !diags.is_empty();
                    self.diags.extend(diags.into_iter().take(128usize.saturating_sub(self.diags.len())));
                    if lexical_failure { return Err(()); }
                    toks.retain(|t| t.tok != Tok::Newline);
                    let mut sub = Parser::new(toks, self.src.clone(), self.depth, self.interpolation_bytes);
                    let e = sub.expr();
                    if e.is_ok() && *sub.peek() != Tok::Eof {
                        let span = sub.span();
                        let _: PResult<()> = sub.error(span, "unexpected text in `{…}`", "");
                    }
                    let failed = !sub.diags.is_empty();
                    self.interpolation_bytes = sub.interpolation_bytes;
                    self.diags.extend(sub.diags.into_iter().take(128usize.saturating_sub(self.diags.len())));
                    match e {
                        Ok(e) if !failed => parts.push(StrPart::Hole(Box::new(e), spec)),
                        _ => return Err(()),
                    }
                }
            }
        }
        Ok(parts)
    }
}

/// Split `expr:spec` at the last top-level `:`.
fn split_spec(src: &str) -> (&str, Option<&str>) {
    let mut depth = 0i32;
    let mut split = None;
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            // A string literal, its own holes included, and a byte literal
            // are skipped whole: a `:` in them is not the spec's.
            b'"' => match crate::lexer::string_end(b, i) {
                Some(end) => i = end,
                None => break,
            },
            b'\'' => {
                if let Some(end) = crate::lexer::byte_literal_end(b, i) {
                    i = end;
                    continue;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b':' if depth == 0 => split = Some(i),
            _ => {}
        }
        i += 1;
    }
    match split {
        Some(i) => (&src[..i], Some(&src[i + 1..])),
        None => (src, None),
    }
}

/// The largest width or precision a format spec takes: the runtime's
/// `FcSpec` holds them in C `int`s, and a larger one is a mistake.
pub const MAX_SPEC: u32 = 65535;

/// A spec's width or precision digits; a number too large for `u32` reads
/// as `u32::MAX`, which the caller refuses as over `MAX_SPEC`.
fn spec_digits(d: &str) -> u32 {
    d.parse().unwrap_or(u32::MAX)
}

fn parse_spec(s: &str) -> Option<FmtSpec> {
    let mut chars = s.chars().peekable();
    let align = match chars.peek() {
        Some(c @ ('<' | '>' | '^')) => {
            let c = *c;
            chars.next();
            Some(c)
        }
        // `0` before the width fills with zeros after any sign; it is an
        // alignment of its own, so it can't follow one.
        Some('0') if s.as_bytes().get(1).is_some_and(u8::is_ascii_digit) => {
            chars.next();
            Some('0')
        }
        _ => None,
    };
    if align.is_some_and(|a| a != '0') && s.as_bytes().get(1) == Some(&b'0') && s.as_bytes().get(2).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut width = String::new();
    while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit()) {
        width.push(*c);
        chars.next();
    }
    let mut prec = None;
    if chars.peek() == Some(&'.') {
        chars.next();
        let mut p = String::new();
        while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit()) {
            p.push(*c);
            chars.next();
        }
        if p.is_empty() {
            return None;
        }
        prec = Some(spec_digits(&p));
    }
    if chars.next().is_some() {
        return None;
    }
    let width = if width.is_empty() { None } else { Some(spec_digits(&width)) };
    if align.is_some() && width.is_none() {
        return None;
    }
    Some(FmtSpec { align, width, prec })

}
