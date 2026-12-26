//! `match`: patterns, arm types, and the exhaustiveness and reachability
//! checks.
//!
//! Both checks ask one question (Maranget, "Warnings for pattern
//! matching"): is a pattern *useful* after some rows, i.e. does it match a
//! value none of them match? An arm is unreachable if its pattern isn't
//! useful after the arms above it; a `match` is exhaustive if `_` isn't
//! useful after all of them. Guarded arms are skipped as rows, since their
//! guard may fail.

use super::*;
use fastc_syntax::ast::{ArmBody, Pat, PatKind, StmtKind};

/// One entry of a record or variant pattern, as `record_entries` gives
/// it.
pub(crate) enum Entry<'p> {
    /// A pattern for the field: `field: pattern`, with the field's name,
    /// or one in the field's place.
    Pat(&'p Pat, Option<&'p str>),
    /// `field:`, which binds the field to its own name.
    Name(&'p str, Span),
}

/// Whether a block arm leaves on every path, with `return`, `fail`,
/// `break` or `continue`, so it gives no value.
pub(crate) fn leaves(b: &ast::Block) -> bool {
    block_leaves(&b.stmts)
}

/// A block arm's value: its last line, when that is an expression.
pub(crate) fn block_value(b: &ast::Block) -> Option<&Expr> {
    match b.stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Expr(e)) => Some(e),
        _ => None,
    }
}

impl Checker<'_> {
    pub(crate) fn match_expr(&mut self, cx: &mut FnCx, scrut: &Expr, arms: &[ast::Arm], expected: Option<&Ty>, span: Span) -> (HExprKind, Ty) {
        // Read before checking the scrutinee, which may be a `match` of
        // its own and clear it.
        let in_statement = cx.statement_at == Some(span);
        cx.statement_at = None;
        let s = self.expr(cx, scrut, None);
        let sty = s.ty.clone();
        if sty == Ty::Unit {
            self.err(scrut.span, "this returns nothing, so there is nothing to match", "");
        }
        // Every arm gives a value of one type. A `{ block }` arm gives its
        // last line (ADR 0075). The match is a statement instead, its values
        // unused, when it is written as one, when nothing is expected of it,
        // when a block arm ends without a value and doesn't leave, or when
        // no arm gives a value.
        let blocks: Vec<&ast::Block> = arms.iter().filter_map(|a| match &a.body { ArmBody::Block(b) => Some(b), ArmBody::Expr(_) => None }).collect();
        // A match whose arms all leave gives no value either: it stays a
        // statement, as a `catch` handler ending in one needs.
        let gives = arms.iter().any(|a| match &a.body {
            ArmBody::Expr(_) => true,
            ArmBody::Block(b) => !leaves(b) && block_value(b).is_some(),
        });
        let valued = !blocks.is_empty() && !in_statement && expected != Some(&Ty::Unit) && gives
            && blocks.iter().all(|b| leaves(b) || block_value(b).is_some());
        let statement = !blocks.is_empty() && !valued;
        let mut ty: Option<Ty> = match expected {
            _ if statement => Some(Ty::Unit),
            // Arms giving a T or `none` make a `T?`.
            Some(t @ Ty::Opt(_)) => Some(t.clone()),
            _ => None,
        };
        let mut rows: Vec<HPat> = Vec::new();
        let mut harms = Vec::new();
        // A pattern with an error says nothing reliable about coverage.
        let mut sound = !sty.has_error();
        // While every row is an int or string literal, a range, or `|` of
        // those, an arm of them is reachable exactly when one of its
        // alternatives holds a value no row has. `Covered` answers that
        // without walking the rows, so a long list of literal arms checks
        // in near-linear time.
        let mut literals: Option<Covered> = Some(Covered::default());
        for arm in arms {
            cx.scopes.push(Vec::new());
            let before = self.diags.len();
            let pat = self.pattern(cx, &arm.pat, &sty);
            sound &= self.diags.len() == before;
            let reachable = || match (&literals, literal_ctors(&pat)) {
                (Some(seen), Some(cs)) => cs.iter().any(|c| !seen.covers(c)),
                _ => self.useful(&rows, &pat, &sty),
            };
            if sound && !reachable() {
                self.err(arm.pat.span, "this arm can never match", "the arms above already match everything it would; remove it or move it up");
            }
            let guard = arm.guard.as_ref().map(|g| self.cond(cx, g));
            let body = match &arm.body {
                ArmBody::Block(b) if statement || leaves(b) => HArmBody::Block(self.block(cx, b)),
                ArmBody::Block(b) => {
                    // The statements, then the last line as the arm's value,
                    // in the block's scope.
                    cx.scopes.push(Vec::new());
                    let n = b.stmts.len() - 1;
                    let stmts = b.stmts[..n].iter().filter_map(|s| self.stmt(cx, s)).collect();
                    let e = block_value(b).expect("a valued block ends with an expression");
                    let v = self.arm_value(cx, e, expected, &mut ty);
                    self.pop_scope(cx);
                    let end_line = self.line(Span::new(b.span.end as usize - 1, b.span.end as usize));
                    HArmBody::Valued(HBlock { stmts, end_line }, Box::new(v))
                }
                ArmBody::Expr(e) if statement => HArmBody::Expr(self.expr(cx, e, None)),
                ArmBody::Expr(e) => HArmBody::Expr(self.arm_value(cx, e, expected, &mut ty)),
            };
            self.pop_scope(cx);
            if guard.is_none() {
                match (literals.as_mut(), literal_ctors(&pat)) {
                    (Some(seen), Some(cs)) => cs.into_iter().for_each(|c| seen.add(c)),
                    _ => literals = None,
                }
                rows.push(pat.clone());
            }
            harms.push(HArm { pat, guard, body });
        }
        if sound && self.useful(&rows, &HPat::Wild, &sty) {
            let (msg, help) = self.missing(&rows, &sty);
            self.err(span, msg, help);
        }
        (HExprKind::Match { scrut: Box::new(s), arms: harms }, ty.unwrap_or(Ty::Error))
    }

    /// An arm's value: of the type the arms before it gave, or of the
    /// expected type, or setting the type for the arms after it.
    fn arm_value(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>, ty: &mut Option<Ty>) -> HExpr {
        let want = ty.clone().or_else(|| expected.cloned());
        let v = self.expr(cx, e, want.as_ref());
        match ty.clone() {
            Some(t) => self.fit(v, &t, e.span, || "every arm of a `match` gives one type".into()),
            None => {
                if !v.ty.has_error() {
                    *ty = Some(v.ty.clone());
                }
                v
            }
        }
    }

    // ------------------------------------------------------------ patterns

    fn pattern(&mut self, cx: &mut FnCx, p: &Pat, ty: &Ty) -> HPat {
        match (&p.kind, ty) {
            (PatKind::Wild | PatKind::Or(_), _) => {}
            (PatKind::None, Ty::Opt(_)) => return HPat::None,
            // Any other pattern on a `T?` matches a present value.
            (_, Ty::Opt(inner)) => return HPat::Some(Box::new(self.pattern(cx, p, inner))),
            (PatKind::Variant { name, fields }, Ty::Errs(members)) => {
                let k = members.iter().position(|m| matches!(m, Ty::Record(r) | Ty::Sum(r) if self.pattern_ctor(name, Some(r.id)).is_some_and(|(id, _)| id == r.id)));
                let Some(k) = k else {
                    let help = format!("the errors here are {}", ty.name());
                    self.err(p.span, format!("`{name}` isn't one of these errors"), help);
                    self.declare_as_error(cx, p);
                    return HPat::Wild;
                };
                let member = members[k].clone();
                return HPat::Member(k, Box::new(self.variant_pattern(cx, p, name, fields, &member)));
            }
            _ => {}
        }
        match &p.kind {
            PatKind::None => {
                if !ty.has_error() {
                    self.err(p.span, format!("`none` can't match {}", ty.name()), "only a `T?` can be `none`");
                }
                HPat::Wild
            }
            PatKind::Wild => HPat::Wild,
            PatKind::Bind(name) => self.bind(cx, name, p.span, ty),
            PatKind::Int(v) => {
                self.int_pattern_ty(p, ty, &[*v], "a number");
                HPat::Int(*v)
            }
            PatKind::Byte(v) => {
                self.pattern_ty(p, ty, &Ty::Fixed(Fixed::Byte), "a byte");
                HPat::Int(i64::from(*v))
            }
            PatKind::ByteRange { lo, hi, inclusive } => {
                self.pattern_ty(p, ty, &Ty::Fixed(Fixed::Byte), "a range of bytes");
                if lo > hi || (lo == hi && !inclusive) {
                    let op = if *inclusive { "..=" } else { ".." };
                    let show = |b: u8| if b.is_ascii_graphic() || b == b' ' { format!("'{}'", b as char) } else { format!("'\\x{b:02x}'") };
                    self.err(p.span, format!("`{}{op}{}` matches nothing", show(*lo), show(*hi)), "a range goes from low to high; `a..b` stops before `b`");
                }
                HPat::Range { lo: i64::from(*lo), hi: i64::from(*hi), inclusive: *inclusive }
            }
            PatKind::Range { lo, hi, inclusive } => {
                self.int_pattern_ty(p, ty, &[*lo, *hi - i64::from(!*inclusive)], "a range");
                if lo > hi || (lo == hi && !inclusive) {
                    let op = if *inclusive { "..=" } else { ".." };
                    self.err(p.span, format!("`{lo}{op}{hi}` matches nothing"), "a range goes from low to high; `a..b` stops before `b`");
                }
                HPat::Range { lo: *lo, hi: *hi, inclusive: *inclusive }
            }
            PatKind::Bool(b) => {
                self.pattern_ty(p, ty, &Ty::Bool, "a bool");
                HPat::Bool(*b)
            }
            PatKind::Str(s) => {
                self.pattern_ty(p, ty, &Ty::Str, "a string");
                HPat::Str(s.clone())
            }
            PatKind::Or(alts) => {
                if let Some(at) = alts.iter().find_map(binds_name) {
                    self.err(at, "a `|` pattern can't name values", "split it into one arm per alternative");
                    self.declare_as_error(cx, p);
                    return HPat::Wild;
                }
                HPat::Or(alts.iter().map(|a| self.pattern(cx, a, ty)).collect())
            }
            PatKind::Variant { name, fields } => self.variant_pattern(cx, p, name, fields, ty),
            PatKind::Tuple(items) => match ty {
                Ty::Tuple(ts) if ts.len() == items.len() => {
                    let fields = items.iter().zip(ts.clone()).enumerate().map(|(i, (sub, t))| (i, self.pattern(cx, sub, &t))).collect();
                    HPat::Variant { tag: 0, fields }
                }
                _ => {
                    if !ty.has_error() {
                        self.err(p.span, format!("a tuple of {} can't match {}", items.len(), ty.name()), "");
                    }
                    self.declare_as_error(cx, p);
                    HPat::Wild
                }
            },
        }
    }

    /// A name in a pattern: matches anything and names it.
    fn bind(&mut self, cx: &mut FnCx, name: &str, span: Span, ty: &Ty) -> HPat {
        if self.lookup(cx, name).is_some() {
            self.err(
                span,
                format!("`{name}` is already declared"),
                format!("a name in a pattern makes a new variable; to compare with `{name}`, use a guard: `v if v == {name} => …`"),
            );
            return HPat::Wild;
        }
        HPat::Bind(self.declare(cx, name, span, ty.clone(), LocalKind::Pattern, false))
    }

    /// An integer pattern: matches any integer type its values fit.
    fn int_pattern_ty(&mut self, p: &Pat, found: &Ty, values: &[i64], what: &str) {
        match found {
            Ty::Fixed(f) => {
                if let Some(v) = values.iter().find(|&&v| !f.holds(v as i128)) {
                    self.err(p.span, format!("{v} doesn't fit in a {}", f.name()), "");
                }
            }
            _ => self.pattern_ty(p, found, &Ty::Int, what),
        }
    }

    fn pattern_ty(&mut self, p: &Pat, found: &Ty, want: &Ty, what: &str) {
        if found != want && !found.has_error() {
            self.err(p.span, format!("{what} can't match {}", found.name()), "");
        }
    }

    /// The constructor a pattern names: one in scope, else a variant of
    /// the matched type `own` (ADR 0116), as when that type's module is
    /// imported whole and its variants aren't in scope.
    /// `module.Variant` names one its module exports, whatever is in
    /// scope here.
    pub(crate) fn pattern_ctor(&self, name: &str, own: Option<usize>) -> Option<(usize, usize)> {
        if let Some((alias, ctor)) = name.split_once('.') {
            return self.modules.get(alias)?.ctors.get(ctor).copied();
        }
        self.ctors.get(name).copied().or_else(|| {
            let id = own?;
            self.types[id].variants.iter().position(|v| v.name == name).map(|tag| (id, tag))
        })
    }

    fn variant_pattern(&mut self, cx: &mut FnCx, p: &Pat, name: &str, fields: &[ast::FieldPat], ty: &Ty) -> HPat {
        let checked = self.record_entries(cx, p, name, fields, ty, |c, cx, _, fty, entry| match entry {
            Entry::Pat(sp, named) => {
                let sub = c.pattern(cx, sp, fty);
                if let (Some(field), HPat::Bind(id)) = (named, &sub) {
                    cx.locals[*id].field = Some(field.to_string());
                }
                sub
            }
            Entry::Name(field, span) => {
                let sub = c.bind(cx, field, span, fty);
                if let HPat::Bind(id) = &sub {
                    cx.locals[*id].field = Some(field.to_string());
                }
                sub
            }
        });
        match checked {
            Some((tag, fields)) => HPat::Variant { tag, fields },
            None => HPat::Wild,
        }
    }

    /// Resolves the variant or record pattern `p` (`name(fields)`) against
    /// `ty` and gives each entry, in written order, to `each` with its
    /// field's index and type: in `match` (ADR 0055 section 1) and in the
    /// patterns of `for` and `=` (`unpack.rs`). `None` when the pattern as
    /// a whole is refused, its names declared as errors; an entry naming
    /// a missing field, or one listed twice, is reported and skipped.
    pub(crate) fn record_entries<'p, R>(
        &mut self,
        cx: &mut FnCx,
        p: &Pat,
        name: &str,
        fields: &'p [ast::FieldPat],
        ty: &Ty,
        mut each: impl FnMut(&mut Self, &mut FnCx, usize, &Ty, Entry<'p>) -> R,
    ) -> Option<(usize, Vec<(usize, R)>)> {
        let own = match ty {
            Ty::Record(r) | Ty::Sum(r) => Some(r.id),
            _ => None,
        };
        let Some((id, tag)) = self.pattern_ctor(name, own) else {
            if let Some((alias, ctor)) = name.split_once('.') {
                let (message, help) = if !self.modules.contains_key(alias) {
                    (format!("`{alias}` is not an imported module"), format!("import it first: `import {alias}`, or write `{ctor}`"))
                } else if let Some(r) = self.renamed_variant(ctor, own) {
                    r
                } else {
                    let near = own.and_then(|id| near_match(ctor, self.types[id].variants.iter().map(|v| v.name.as_str())))
                        .map(|m| format!("did you mean `{alias}.{m}`?"));
                    let help = near.unwrap_or_else(|| self.not_exported_help(alias, ctor));
                    let help = if help.is_empty() { own.filter(|&id| self.types[id].sum).map(|id| format!("{} is one of {}", ty.name(), self.variant_list(id))).unwrap_or_default() } else { help };
                    (format!("module `{alias}` exports no variant or record `{ctor}`"), help)
                };
                self.err(p.span, message, help);
                self.declare_as_error(cx, p);
                return None;
            }
            if let Some((message, help)) = self.renamed_variant(name, own) {
                self.err(p.span, message, help);
                self.declare_as_error(cx, p);
                return None;
            }
            let constant = self.const_index.contains_key(name).then(|| format!("`{name}` is a constant: compare with a guard, `x if x == {name} => …`"));
            let help = constant.or_else(|| own
                .and_then(|id| near_match(name, self.types[id].variants.iter().map(|v| v.name.as_str())))
                .map(|m| format!("did you mean `{m}`?")))
                .or_else(|| own.filter(|&id| self.types[id].sum).map(|id| format!("{} is one of {}", ty.name(), self.variant_list(id))))
                .unwrap_or_default();
            self.err(p.span, format!("`{name}` is not a variant or a record"), help);
            self.declare_as_error(cx, p);
            return None;
        };
        if own != Some(id) {
            if !ty.has_error() {
                let what = if self.types[id].sum { format!("a variant of {}", self.types[id].name) } else { "a record".to_string() };
                self.err(p.span, format!("`{name}` is {what}, but this is {}", ty.name()), "");
            }
            self.declare_as_error(cx, p);
            return None;
        }
        if !fields.is_empty() && fields.iter().all(|f| matches!(&f.pat, Some(Pat { kind: PatKind::Wild, .. }))) && self.opaque_here(id) {
            // `Bad(_)` reads no field, but `Bad` alone says so.
            self.err(p.span, format!("{name} is opaque, so its fields are matched only in its own module"), format!("match the type alone: `{name}`"));
            self.declare_as_error(cx, p);
            return None;
        }
        if !fields.is_empty() && self.refuse_look(id, "its fields are matched", p.span) {
            self.declare_as_error(cx, p);
            return None;
        }
        let mut var = self.types[id].variants[tag].clone();
        if let Ty::Record(r) | Ty::Sum(r) = ty {
            var.fields = self.fields_at(r, tag);
        }
        // An entry without a field name makes the pattern positional (ADR 0055).
        if fields.iter().any(|f| f.name.is_empty()) {
            return self.positional_entries(cx, p, name, &var.fields, fields, each).map(|out| (tag, out));
        }
        let mut out: Vec<(usize, R)> = Vec::new();
        for f in fields {
            let Some(fi) = var.fields.iter().position(|(n, _)| *n == f.name) else {
                let help = near_match(&f.name, var.fields.iter().map(|(n, _)| n.as_str()))
                    .map(|m| format!("did you mean `{m}`?"))
                    .unwrap_or_else(|| if var.fields.is_empty() { format!("write `{name}`") } else { format!("{name} has {}", self.field_list(id, tag)) });
                self.err(f.span, format!("{name} has no field `{}`", f.name), help);
                continue;
            };
            if out.iter().any(|(i, _)| *i == fi) {
                self.err(f.span, format!("field `{}` is listed twice", f.name), "remove one of them");
                continue;
            }
            let fty = var.fields[fi].1.clone();
            let entry = match &f.pat {
                Some(sp) => Entry::Pat(sp, Some(&f.name)),
                None => Entry::Name(&f.name, f.span),
            };
            out.push((fi, each(self, cx, fi, &fty, entry)));
        }
        Some((tag, out))
    }

    /// `Int(id)`, `Pair(_, Some(x))`: each entry matches the field in its place.
    fn positional_entries<'p, R>(
        &mut self,
        cx: &mut FnCx,
        p: &Pat,
        name: &str,
        vfields: &[(String, Ty)],
        fields: &'p [ast::FieldPat],
        mut each: impl FnMut(&mut Self, &mut FnCx, usize, &Ty, Entry<'p>) -> R,
    ) -> Option<Vec<(usize, R)>> {
        if let Some(f) = fields.iter().find(|f| !f.name.is_empty()) {
            self.err(f.span, "fields by name and by position can't be mixed", format!("name every field, or none: `{name}(…)`"));
            self.declare_as_error(cx, p);
            return None;
        }
        if fields.len() != vfields.len() {
            let has = match vfields.len() {
                1 => "1 field".to_string(),
                n => format!("{n} fields"),
            };
            let example = vfields.first().map_or(String::new(), |(f, _)| format!(": `{name}({f}:)`"));
            self.err(p.span, format!("`{name}` has {has}, and a pattern by position lists each one"),
                format!("write `_` for a field you ignore, or name the ones you want{example}"));
            self.declare_as_error(cx, p);
            return None;
        }
        let mut out = Vec::new();
        for (i, (f, (_, fty))) in fields.iter().zip(vfields).enumerate() {
            let Some(sp) = &f.pat else { continue };
            // A name that is another field's would read as that field.
            if let PatKind::Bind(n) = &sp.kind {
                if let Some(j) = vfields.iter().position(|(v, _)| v == n).filter(|&j| j != i) {
                    self.err(sp.span, format!("`{n}` is `{name}`'s {} field, not its {}", ordinal(j), ordinal(i)),
                        format!("name the fields you want: `{name}({n}:)`"));
                }
            }
            out.push((i, each(self, cx, i, fty, Entry::Pat(sp, None))));
        }
        Some(out)
    }

    /// After an error in a pattern, still declare the names it binds, so
    /// their uses don't report "not defined" too.
    pub(crate) fn declare_as_error(&mut self, cx: &mut FnCx, p: &Pat) {
        let mut names = Vec::new();
        bound_names(p, &mut names);
        for (name, span) in names {
            if !cx.scopes.last().unwrap().iter().any(|&id| cx.locals[id].name == name) {
                let id = self.declare(cx, &name, span, Ty::Error, LocalKind::Pattern, false);
                cx.locals[id].used = true;
            }
        }
    }

    // ------------------------------------------------------------ usefulness

    /// Does `p` match some value of type `ty` that no row matches?
    fn useful(&self, rows: &[HPat], p: &HPat, ty: &Ty) -> bool {
        let rows: Vec<Vec<HPat>> = rows.iter().map(|r| vec![r.clone()]).collect();
        self.useful_vec(&rows, std::slice::from_ref(p), std::slice::from_ref(ty))
    }

    fn useful_vec(&self, rows: &[Vec<HPat>], q: &[HPat], tys: &[Ty]) -> bool {
        let Some(head) = q.first() else { return rows.is_empty() };
        match head {
            HPat::Or(alts) => alts.iter().any(|a| {
                let mut q2 = vec![a.clone()];
                q2.extend_from_slice(&q[1..]);
                self.useful_vec(rows, &q2, tys)
            }),
            HPat::Wild | HPat::Bind(_) => {
                let seen = head_ctors(rows);
                match self.all_ctors(&tys[0]) {
                    Some(all) if all.iter().all(|c| seen.contains(c)) => {
                        all.iter().any(|c| self.useful_vec(&self.specialize(rows, c, &tys[0]), &self.spec_row(q, c, &tys[0]).unwrap(), &self.spec_tys(tys, c)))
                    }
                    _ => {
                        let rest: Vec<Vec<HPat>> = rows.iter().flat_map(|r| expand_or(r)).filter(|r| is_wild(&r[0])).map(|r| r[1..].to_vec()).collect();
                        self.useful_vec(&rest, &q[1..], &tys[1..])
                    }
                }
            }
            _ => {
                let c = ctor_of(head).expect("a constructor pattern");
                pieces(rows, c).iter().any(|c| self.useful_vec(&self.specialize(rows, c, &tys[0]), &self.spec_row(q, c, &tys[0]).unwrap(), &self.spec_tys(tys, c)))
            }
        }
    }

    /// The rows that can match constructor `c`, with `c`'s fields as new columns.
    fn specialize(&self, rows: &[Vec<HPat>], c: &Ctor, ty: &Ty) -> Vec<Vec<HPat>> {
        rows.iter().flat_map(|r| expand_or(r)).filter_map(|r| self.spec_row(&r, c, ty)).collect()
    }

    fn spec_row(&self, r: &[HPat], c: &Ctor, ty: &Ty) -> Option<Vec<HPat>> {
        let arity = self.arity(c, ty);
        let mut out = match &r[0] {
            HPat::Wild | HPat::Bind(_) => vec![HPat::Wild; arity],
            HPat::Variant { tag, fields } if *c == Ctor::Tag(*tag) => {
                let mut cols = vec![HPat::Wild; arity];
                for (i, p) in fields {
                    cols[*i] = p.clone();
                }
                cols
            }
            HPat::Some(p) if *c == Ctor::Some => vec![(**p).clone()],
            HPat::Member(k, p) if *c == Ctor::Member(*k) => vec![(**p).clone()],
            other if ctor_of(other).is_some_and(|o| o.covers(c)) => Vec::new(),
            _ => return None,
        };
        out.extend_from_slice(&r[1..]);
        Some(out)
    }

    fn spec_tys(&self, tys: &[Ty], c: &Ctor) -> Vec<Ty> {
        let mut out = match (c, &tys[0]) {
            (Ctor::Tag(t), Ty::Record(r) | Ty::Sum(r)) => self.fields_at(r, *t).into_iter().map(|(_, t)| t).collect(),
            (Ctor::Tag(0), Ty::Tuple(ts)) => ts.clone(),
            (Ctor::Some, Ty::Opt(inner)) => vec![(**inner).clone()],
            (Ctor::Member(k), Ty::Errs(members)) => vec![members[*k].clone()],
            _ => Vec::new(),
        };
        out.extend_from_slice(&tys[1..]);
        out
    }

    fn arity(&self, c: &Ctor, ty: &Ty) -> usize {
        match (c, ty) {
            (Ctor::Tag(t), Ty::Record(r) | Ty::Sum(r)) => self.types[r.id].variants[*t].fields.len(),
            (Ctor::Tag(0), Ty::Tuple(ts)) => ts.len(),
            (Ctor::Some, _) | (Ctor::Member(_), _) => 1,
            _ => 0,
        }
    }

    /// Every constructor of a type with finitely many; `None` for ints and strings.
    fn all_ctors(&self, ty: &Ty) -> Option<Vec<Ctor>> {
        match ty {
            Ty::Bool => Some(vec![Ctor::Bool(false), Ctor::Bool(true)]),
            Ty::Record(r) | Ty::Sum(r) => Some((0..self.types[r.id].variants.len()).map(Ctor::Tag).collect()),
            Ty::Opt(_) => Some(vec![Ctor::None, Ctor::Some]),
            Ty::Tuple(_) => Some(vec![Ctor::Tag(0)]),
            Ty::Errs(members) => Some((0..members.len()).map(Ctor::Member).collect()),
            _ => None,
        }
    }

    /// The error for a `match` that misses values, naming what to add.
    fn missing(&self, rows: &[HPat], ty: &Ty) -> (String, String) {
        let probe = |c: Ctor| -> HPat {
            match c {
                Ctor::Tag(tag) => HPat::Variant { tag, fields: Vec::new() },
                Ctor::Bool(b) => HPat::Bool(b),
                Ctor::None => HPat::None,
                Ctor::Some => HPat::Some(Box::new(HPat::Wild)),
                Ctor::Member(k) => HPat::Member(k, Box::new(HPat::Wild)),
                _ => HPat::Wild,
            }
        };
        let Some(all) = self.all_ctors(ty) else {
            return (format!("this `match` doesn't handle every {}", ty.name()), "add `_ => …` as the last arm for the rest".into());
        };
        let seen = head_ctors(&rows.iter().map(|r| vec![r.clone()]).collect::<Vec<_>>());
        let mut absent = Vec::new();
        let mut partial = Vec::new();
        for c in all {
            if self.useful(rows, &probe(c.clone()), ty) {
                let text = self.ctor_text(&c, ty);
                if seen.contains(&c) {
                    partial.push(text);
                } else {
                    absent.push(text);
                }
            }
        }
        let list = |xs: &[String]| xs.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ");
        if !absent.is_empty() {
            let arms = absent.iter().map(|a| format!("`{a} => …`")).collect::<Vec<_>>().join(", ");
            (format!("this `match` doesn't handle {}", list(&absent)), format!("add {arms}, or `_ => …` for the rest"))
        } else {
            (format!("this `match` doesn't handle every {}", list(&partial)), "add an arm for the remaining cases, or `_ => …`".into())
        }
    }

    /// How a constructor is written, with its fields as a hint: `Rect(w, h)`.
    fn ctor_text(&self, c: &Ctor, ty: &Ty) -> String {
        match (c, ty) {
            (Ctor::Tag(t), Ty::Record(r) | Ty::Sum(r)) => {
                let v = &self.types[r.id].variants[*t];
                if v.fields.is_empty() {
                    v.name.clone()
                } else {
                    format!("{}({})", v.name, v.fields.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "))
                }
            }
            (Ctor::Tag(0), Ty::Tuple(ts)) => format!("({})", vec!["_"; ts.len()].join(", ")),
            (Ctor::Bool(b), _) => b.to_string(),
            (Ctor::None, _) => "none".into(),
            (Ctor::Some, _) => "value".into(),
            (Ctor::Member(k), Ty::Errs(members)) => match &members[*k] {
                m @ (Ty::Record(r) | Ty::Sum(r)) => {
                    (0..self.types[r.id].variants.len()).map(|t| self.ctor_text(&Ctor::Tag(t), m)).collect::<Vec<_>>().join(" | ")
                }
                _ => "_".into(),
            },
            _ => "_".into(),
        }
    }
}

/// The head of a pattern, for comparing patterns column by column.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Ctor {
    Tag(usize),
    Bool(bool),
    Str(String),
    /// The numbers from the first to the last, both included; a number is
    /// a range of one.
    Range(i64, i64),
    /// An absent `T?`.
    None,
    /// A present `T?`; its one column is the value.
    Some,
    /// Member `k` of an error union; its one column is the error.
    Member(usize),
}

impl Ctor {
    /// Does this hold every value `c` does? `c` is no wider than the
    /// constructors it is compared with (`pieces`), unless both are ranges.
    fn covers(&self, c: &Ctor) -> bool {
        match (self, c) {
            (Ctor::Range(lo, hi), Ctor::Range(a, b)) => lo <= a && b <= hi,
            _ => self == c,
        }
    }
}

/// `c` cut where a row's number or range starts or stops, so each row
/// matches all of a piece or none of it. Only a range has several.
fn pieces(rows: &[Vec<HPat>], c: Ctor) -> Vec<Ctor> {
    let Ctor::Range(lo, hi) = c else { return vec![c] };
    let mut starts = std::collections::BTreeSet::from([lo]);
    for row in head_ctors(rows) {
        let Ctor::Range(a, b) = row else { continue };
        if lo < a && a <= hi {
            starts.insert(a);
        }
        if lo <= b && b < hi {
            starts.insert(b + 1);
        }
    }
    let starts: Vec<i64> = starts.into_iter().collect();
    starts.iter().enumerate().map(|(i, &a)| Ctor::Range(a, starts.get(i + 1).map_or(hi, |n| n - 1))).collect()
}

/// The values literal arms match: the strings, and the numbers as ranges
/// that neither overlap nor touch, each start with its end.
#[derive(Default)]
struct Covered {
    strs: HashSet<Ctor>,
    ranges: std::collections::BTreeMap<i64, i64>,
}

impl Covered {
    fn covers(&self, c: &Ctor) -> bool {
        match c {
            Ctor::Range(lo, hi) => self.ranges.range(..=lo).next_back().is_some_and(|(_, end)| hi <= end),
            _ => self.strs.contains(c),
        }
    }

    fn add(&mut self, c: Ctor) {
        let Ctor::Range(mut lo, mut hi) = c else {
            self.strs.insert(c);
            return;
        };
        // Joined with every range it overlaps or touches.
        while let Some((&a, &b)) = self.ranges.range(..=hi.saturating_add(1)).next_back().filter(|(_, &b)| b >= lo.saturating_sub(1)) {
            self.ranges.remove(&a);
            (lo, hi) = (lo.min(a), hi.max(b));
        }
        self.ranges.insert(lo, hi);
    }
}

fn ctor_of(p: &HPat) -> Option<Ctor> {
    Some(match p {
        HPat::Variant { tag, .. } => Ctor::Tag(*tag),
        HPat::Bool(b) => Ctor::Bool(*b),
        HPat::Int(v) => Ctor::Range(*v, *v),
        HPat::Str(s) => Ctor::Str(s.clone()),
        HPat::Range { lo, hi, inclusive } => Ctor::Range(*lo, if *inclusive { *hi } else { hi.saturating_sub(1) }),
        HPat::None => Ctor::None,
        HPat::Some(_) => Ctor::Some,
        HPat::Member(k, _) => Ctor::Member(*k),
        HPat::Wild | HPat::Bind(_) | HPat::Or(_) => return None,
    })
}

/// The constructors of an int or string literal or range pattern, or of
/// `|` of those: one per alternative.
fn literal_ctors(p: &HPat) -> Option<Vec<Ctor>> {
    match p {
        HPat::Int(_) | HPat::Str(_) | HPat::Range { .. } => Some(vec![ctor_of(p)?]),
        HPat::Or(alts) => {
            let mut out = Vec::new();
            for a in alts {
                out.extend(literal_ctors(a)?);
            }
            Some(out)
        }
        _ => None,
    }
}

fn is_wild(p: &HPat) -> bool {
    matches!(p, HPat::Wild | HPat::Bind(_))
}

/// A row whose head is `a | b` becomes one row per alternative.
fn expand_or(r: &[HPat]) -> Vec<Vec<HPat>> {
    match &r[0] {
        HPat::Or(alts) => alts
            .iter()
            .flat_map(|a| {
                let mut row = vec![a.clone()];
                row.extend_from_slice(&r[1..]);
                expand_or(&row)
            })
            .collect(),
        _ => vec![r.to_vec()],
    }
}

fn head_ctors(rows: &[Vec<HPat>]) -> Vec<Ctor> {
    rows.iter().flat_map(|r| expand_or(r)).filter_map(|r| ctor_of(&r[0])).collect()
}

/// Every name a pattern binds, with where.
pub(crate) fn bound_names(p: &Pat, out: &mut Vec<(String, Span)>) {
    match &p.kind {
        PatKind::Bind(n) => out.push((n.clone(), p.span)),
        PatKind::Or(alts) | PatKind::Tuple(alts) => alts.iter().for_each(|a| bound_names(a, out)),
        PatKind::Variant { fields, .. } => {
            for f in fields {
                match &f.pat {
                    None => out.push((f.name.clone(), f.span)),
                    Some(sub) => bound_names(sub, out),
                }
            }
        }
        _ => {}
    }
}

/// Where a pattern names a value, if it does.
fn binds_name(p: &Pat) -> Option<Span> {
    match &p.kind {
        PatKind::Bind(_) => Some(p.span),
        PatKind::Or(alts) | PatKind::Tuple(alts) => alts.iter().find_map(binds_name),
        PatKind::Variant { fields, .. } => fields.iter().find_map(|f| match &f.pat {
            None => Some(f.span),
            Some(sub) => binds_name(sub),
        }),
        _ => None,
    }
}

/// "first", "second", …, for field positions in messages.
fn ordinal(i: usize) -> String {
    const WORDS: [&str; 8] = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"];
    WORDS.get(i).map_or_else(|| format!("{}th", i + 1), |w| w.to_string())
}
