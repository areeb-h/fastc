//! The checked program as text: one form for a type, an expression or a
//! statement, equal for equal ones. What a specialized copy or a function
//! value is made from is compared by it (`specialize::bind`), its label in
//! the generated C is that text's hash, and the self-hosted checker's
//! parity dumps print it (ADR 0097). compiler/check/text.fc writes the
//! same text, so a change here changes that file in the same batch.

use std::fmt::Write;

use crate::hir::*;

/// A type, structural and by type number, so that a port storing types
/// differently prints the same text for the same type.
pub(crate) fn ty(t: &Ty) -> String {
    let list = |ts: &[Ty]| ts.iter().map(ty).collect::<Vec<_>>().join(",");
    match t {
        Ty::Int => "int".into(),
        Ty::Fixed(f) => f.name().into(),
        Ty::Float => "float".into(),
        Ty::Decimal(d) => d.name(),
        Ty::Bool => "bool".into(),
        Ty::Str => "str".into(),
        Ty::Unit => "unit".into(),
        Ty::Array(t) => format!("[{}]", ty(t)),
        Ty::Map(k, v) => format!("{{{}:{}}}", ty(k), ty(v)),
        Ty::Record(r) => format!("R{}{}<{}>", r.id, if r.drop { "d" } else { "" }, list(&r.args)),
        Ty::Sum(r) => format!("S{}{}<{}>", r.id, if r.drop { "d" } else { "" }, list(&r.args)),
        Ty::Opt(t) => format!("{}?", ty(t)),
        Ty::Tuple(ts) => format!("({})", list(ts)),
        Ty::Errs(ts) => format!("errs({})", list(ts)),
        Ty::Fail(ok, es) => format!("fail({};{})", ty(ok), list(es)),
        Ty::Handle(r) => format!("H{}", r.id),
        Ty::Block(t) => format!("block[{}]", ty(t)),
        Ty::Fn(ps, r) => format!("fn({})->{}", list(ps), ty(r)),
        Ty::Param(p) => param(p),
        Ty::Error => "!".into(),
    }
}

pub(crate) fn param(p: &TyParam) -> String {
    let ifaces = p.ifaces.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    format!("${}{}:{}:{}", p.index, p.name, p.bounds, ifaces)
}

/// How a call names its function: by number, or from `base` on by the
/// text in `keys`.
#[derive(Default)]
pub(crate) struct Calls {
    pub base: usize,
    pub keys: Vec<String>,
}

/// What a lambda made independent of its function is compared by: its text,
/// with each of its locals' type and whether it can change.
pub(crate) fn lambda_key(l: &HLambda, locals: &[Local]) -> String {
    let mut w = Writer { out: String::new(), calls: &Calls::default(), inline: true };
    w.lambda(l);
    for l in locals {
        let _ = write!(w.out, " {}{}{}", ty(&l.ty), if l.mutable { " mut" } else { "" }, if l.by_ref { " ref" } else { "" });
    }
    w.out
}

/// A checked function: its name as given, line, parameters, locals and
/// typed body.
pub(crate) fn fn_lines(out: &mut String, name: &str, h: &HFn, calls: &Calls) {
    let _ = writeln!(out, "fn {name} line {} params {}", h.line, h.params.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(","));
    for (id, l) in h.locals.iter().enumerate() {
        let kind = match l.kind {
            LocalKind::Param => "param",
            LocalKind::Var => "var",
            LocalKind::LoopVar => "loop",
            LocalKind::Pattern => "pattern",
            LocalKind::Caught => "caught",
        };
        let flags = format!("{}{}{}", if l.mutable { " mut" } else { "" }, if l.borrow.is_some() { " borrow" } else { "" }, if l.by_ref { " ref" } else { "" });
        let _ = writeln!(out, "  local {id} {} {} {kind}{flags}", l.name, ty(&l.ty));
    }
    let mut w = Writer { out: std::mem::take(out), calls, inline: false };
    w.block(&h.body, 1);
    *out = w.out;
}

struct Writer<'a> {
    out: String,
    calls: &'a Calls,
    /// Inside an expression, where a line ends with `; `.
    inline: bool,
}

/// Writes formatted text to a `Writer`, which can't fail.
macro_rules! put {
    ($w:expr, $($arg:tt)*) => { { let _ = write!($w.out, $($arg)*); } };
}

impl Writer<'_> {
    fn end(&mut self) {
        self.out.push_str(if self.inline { "; " } else { "\n" });
    }

    fn pad(&mut self, depth: usize) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }

    fn block(&mut self, b: &HBlock, depth: usize) {
        self.pad(depth);
        put!(self, "block end {}", b.end_line);
        self.end();
        for s in &b.stmts {
            self.stmt(s, depth + 1);
        }
    }

    /// `what`, writing lines, on one line inside an expression.
    fn inlined(&mut self, what: impl FnOnce(&mut Self)) {
        let before = std::mem::replace(&mut self.inline, true);
        what(self);
        self.inline = before;
        self.out.truncate(self.out.len() - 2);
    }

    fn els(&mut self, els: &Option<HBlock>, depth: usize) {
        if let Some(e) = els {
            self.pad(depth);
            self.out.push_str("else");
            self.end();
            self.block(e, depth + 1);
        }
    }

    fn stmt(&mut self, s: &HStmt, depth: usize) {
        self.pad(depth);
        put!(self, "{} ", s.line);
        match &s.kind {
            HStmtKind::Let { local, value } => { put!(self, "let {local} "); self.expr(value); }
            HStmtKind::Assign { local, value } => { put!(self, "assign {local} "); self.expr(value); }
            HStmtKind::Compound { local, op, value } => { put!(self, "compound {local} {op:?} "); self.expr(value); }
            HStmtKind::PlaceSet { place, value } => { self.out.push_str("set "); self.place(place); self.out.push(' '); self.expr(value); }
            HStmtKind::PlaceCompound { place, op, value } => { self.out.push_str("compound-at "); self.place(place); put!(self, " {op:?} "); self.expr(value); }
            HStmtKind::Expr(e) => { self.out.push_str("expr "); self.expr(e); }
            HStmtKind::If { cond, then, els } => {
                self.out.push_str("if ");
                self.expr(cond);
                self.end();
                self.block(then, depth + 1);
                return self.els(els, depth);
            }
            HStmtKind::While { cond, body } => {
                self.out.push_str("while ");
                self.expr(cond);
                self.end();
                return self.block(body, depth + 1);
            }
            HStmtKind::ForRange { var, start, end, inclusive, body } => {
                put!(self, "for-range {} ", opt_local(*var));
                self.expr(start);
                self.out.push(' ');
                self.expr(end);
                put!(self, " {inclusive}");
                self.end();
                return self.block(body, depth + 1);
            }
            HStmtKind::ForArray { var, arr, body } => {
                put!(self, "for-array {} ", opt_local(*var));
                self.expr(arr);
                self.end();
                return self.block(body, depth + 1);
            }
            HStmtKind::Return(None) => self.out.push_str("return -"),
            HStmtKind::Return(Some(v)) => { self.out.push_str("return "); self.expr(v); }
            HStmtKind::Raise(v) => { self.out.push_str("raise "); self.expr(v); }
            HStmtKind::IfLet { local, value, then, els } => {
                put!(self, "if-let {local} ");
                self.expr(value);
                self.end();
                self.block(then, depth + 1);
                return self.els(els, depth);
            }
            HStmtKind::Seq(stmts) => {
                self.out.push_str("seq");
                self.end();
                for s in stmts {
                    self.stmt(s, depth + 1);
                }
                return;
            }
            HStmtKind::Break => self.out.push_str("break"),
            HStmtKind::Continue => self.out.push_str("continue"),
            HStmtKind::Region { name, body, .. } => {
                put!(self, "region {name}");
                self.end();
                return self.block(body, depth + 1);
            }
        }
        self.end();
    }

    fn place(&mut self, p: &Place) {
        put!(self, "{}", p.local);
        for step in &p.path {
            match step {
                Step::Field(f) => put!(self, ".{f}"),
                Step::Index { index, from_end } => { put!(self, "[{}", if *from_end { "-" } else { "" }); self.expr(index); self.out.push(']'); }
                Step::Key(k) => { self.out.push('{'); self.expr(k); self.out.push('}'); }
            }
        }
    }

    /// The expressions, a space before each.
    fn rest<'e>(&mut self, es: impl IntoIterator<Item = &'e HExpr>) {
        for e in es {
            self.out.push(' ');
            self.expr(e);
        }
    }

    fn fields(&mut self, fs: &[(usize, HExpr)]) {
        for (i, e) in fs {
            put!(self, " {i}=");
            self.expr(e);
        }
    }

    /// An expression as `(kind parts… : type)`.
    fn expr(&mut self, e: &HExpr) {
        self.out.push('(');
        match &e.kind {
            HExprKind::Int(v) => put!(self, "int {v}"),
            HExprKind::Decimal(v) => put!(self, "decimal {v}"),
            HExprKind::Float(v) => put!(self, "float {}", v.to_bits()),
            HExprKind::Bool(b) => put!(self, "bool {b}"),
            HExprKind::Str(s) => put!(self, "str \"{}\"", esc_str(s)),
            HExprKind::ApiDoc(_) => self.out.push_str("api-doc"),
            HExprKind::Interp(pieces) => { self.out.push_str("interp"); self.pieces(pieces); }
            HExprKind::Local(id) => put!(self, "local {id}"),
            HExprKind::Array(xs) => { self.out.push_str("array"); self.rest(xs); }
            HExprKind::Map(kvs) => {
                self.out.push_str("map");
                for (k, v) in kvs {
                    self.rest([k]);
                    self.out.push('=');
                    self.expr(v);
                }
            }
            HExprKind::Tuple(xs) => { self.out.push_str("tuple"); self.rest(xs); }
            HExprKind::IntNeg(x) => { self.out.push_str("int-neg"); self.rest([&**x]); }
            HExprKind::FloatNeg(x) => { self.out.push_str("float-neg"); self.rest([&**x]); }
            HExprKind::BitNot(x) => { self.out.push_str("bit-not"); self.rest([&**x]); }
            HExprKind::Not(x) => { self.out.push_str("not"); self.rest([&**x]); }
            HExprKind::Arith(op, a, b) => { put!(self, "{op:?}"); self.rest([&**a, b]); }
            HExprKind::Cmp(op, a, b) => { put!(self, "{op:?}"); self.rest([&**a, b]); }
            HExprKind::And(a, b) => { self.out.push_str("and"); self.rest([&**a, b]); }
            HExprKind::Or(a, b) => { self.out.push_str("or"); self.rest([&**a, b]); }
            HExprKind::Call(f, args) => {
                match f.checked_sub(self.calls.base).and_then(|i| self.calls.keys.get(i)) {
                    Some(key) => put!(self, "call inst {key}"),
                    None => put!(self, "call {f}"),
                }
                self.rest(args);
            }
            HExprKind::ExternCall(idx, args) => { put!(self, "extern-call {idx}"); self.rest(args); }
            HExprKind::Builtin(b, args) => { put!(self, "{b:?}"); self.rest(args); }
            HExprKind::Record { spread, fields } => {
                self.out.push_str("record");
                if let Some(s) = spread {
                    self.out.push_str(" ...");
                    self.expr(s);
                }
                self.fields(fields);
            }
            HExprKind::Variant { tag, fields } => { put!(self, "variant {tag}"); self.fields(fields); }
            HExprKind::Match { scrut, arms } => {
                self.out.push_str("match");
                self.rest([&**scrut]);
                arms.iter().for_each(|a| self.arm(a));
            }
            HExprKind::None => self.out.push_str("none"),
            HExprKind::Some(x) => { self.out.push_str("some"); self.rest([&**x]); }
            HExprKind::Field(x, f) => { put!(self, "field {f}"); self.rest([&**x]); }
            HExprKind::Index { arr, index, from_end } => { self.out.push_str(if *from_end { "index-end" } else { "index" }); self.rest([&**arr, index]); }
            HExprKind::Key { map, key } => { self.out.push_str("key"); self.rest([&**map, key]); }
            HExprKind::IfElse(c, a, b) => { self.out.push_str("if"); self.rest([&**c, a, b]); }
            HExprKind::Push(p, x) => { self.out.push_str("push "); self.place(p); self.rest([&**x]); }
            HExprKind::Append(p, x) => { self.out.push_str("append "); self.place(p); self.rest([&**x]); }
            HExprKind::Pop(p) => { self.out.push_str("pop "); self.place(p); }
            HExprKind::Truncate(p, x) => { self.out.push_str("truncate "); self.place(p); self.rest([&**x]); }
            HExprKind::Sort(p, r) => { self.out.push_str("sort "); self.place(p); self.rest(r.iter().flat_map(|r| r.iter())); }
            HExprKind::Remove(p, x) => { self.out.push_str("remove "); self.place(p); self.rest([&**x]); }
            HExprKind::WriteBytes { place, order, at, value } => {
                put!(self, "write-bytes {order:?} ");
                self.place(place);
                self.rest(at.as_deref());
                self.rest([&**value]);
            }
            HExprKind::Inline { binds, body, at } => {
                self.out.push_str("inline");
                self.at(*at);
                for (l, v) in binds {
                    put!(self, " {l}=");
                    self.expr(v);
                }
                self.rest([&**body]);
            }
            HExprKind::Each { op, arr, init, lambda } => {
                put!(self, "each {op:?}");
                self.rest([&**arr]);
                self.rest(init.as_deref());
                self.out.push(' ');
                self.lambda(lambda);
            }
            HExprKind::MakeFn(l, site) => { self.out.push_str("make-fn"); self.site(site); self.out.push(' '); self.lambda(l); }
            HExprKind::Lambda(l) => { self.out.push_str("lambda "); self.lambda(l); }
            HExprKind::CallParam(f, args) => { put!(self, "call-param {f}"); self.rest(args); }
            HExprKind::CallFn(f, args) => { self.out.push_str("call-fn"); self.rest([&**f]); self.rest(args); }
            HExprKind::Try(x) => { self.out.push_str("try"); self.rest([&**x]); }
            HExprKind::Catch { value, bind, handler } => {
                put!(self, "catch {} ", opt_local(*bind));
                self.expr(value);
                match &**handler {
                    HHandler::Value(e) => { self.out.push_str(" value "); self.expr(e); }
                    HHandler::Jump(s) => { self.out.push_str(" jump {"); self.inlined(|w| w.stmt(s, 0)); self.out.push('}'); }
                    HHandler::Block(b, v) => { self.out.push(' '); self.valued(b, v.as_deref()); }
                }
            }
            HExprKind::Fallible { body, value, site } => {
                self.out.push_str("fallible");
                self.site(site);
                self.out.push(' ');
                self.valued(body, value.as_deref());
            }
            HExprKind::LogWrite(w) => {
                put!(self, "log-write {} \"{}\" \"{}\" \"{}\" [", w.level, esc_str(&w.event), esc_str(&w.module), esc_str(&w.at));
                self.pieces(&w.message);
                self.out.push_str(" ]");
                for (k, v) in &w.fields {
                    put!(self, " {k}=");
                    self.expr(v);
                }
            }
        }
        put!(self, " : {})", ty(&e.ty));
    }

    /// Where a lambda's body is written, for one that is written.
    fn at(&mut self, at: At) {
        if at.line > 0 {
            put!(self, "@{}:{}", at.line, at.home);
        }
    }

    fn site(&mut self, site: &FnSite) {
        put!(self, "@{}:{}:{}", site.module, site.span.start, site.span.end);
    }

    /// A lambda: its parameters' locals, then its body.
    fn lambda(&mut self, l: &HLambda) {
        put!(self, "fn({})", l.params.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "));
        self.at(l.at);
        self.rest([&l.body]);
    }

    fn pieces(&mut self, pieces: &[HPiece]) {
        for p in pieces {
            match p {
                HPiece::Lit(s) => put!(self, " \"{}\"", esc_str(s)),
                HPiece::Hole(e, spec) => {
                    self.out.push_str(" {");
                    self.expr(e);
                    if let Some(s) = spec {
                        put!(self, ":{}{}{}", s.align.map_or(String::new(), |c| c.to_string()), s.width.map_or(String::new(), |w| w.to_string()), s.prec.map_or(String::new(), |p| format!(".{p}")));
                    }
                    self.out.push('}');
                }
            }
        }
    }

    /// Statements, then a value evaluated in their scope.
    fn valued(&mut self, b: &HBlock, value: Option<&HExpr>) {
        self.out.push('{');
        self.inlined(|w| w.block(b, 0));
        if let Some(v) = value {
            self.out.push_str(" => ");
            self.expr(v);
        }
        self.out.push('}');
    }

    fn arm(&mut self, a: &HArm) {
        self.out.push_str(" [");
        self.pat(&a.pat);
        if let Some(g) = &a.guard {
            self.out.push_str(" if ");
            self.expr(g);
        }
        self.out.push_str(" -> ");
        match &a.body {
            HArmBody::Expr(e) => self.expr(e),
            HArmBody::Block(b) => self.valued(b, None),
            HArmBody::Valued(b, e) => self.valued(b, Some(e)),
        }
        self.out.push(']');
    }

    fn pat(&mut self, p: &HPat) {
        match p {
            HPat::Wild => self.out.push('_'),
            HPat::Bind(id) => put!(self, "bind {id}"),
            HPat::Int(v) => put!(self, "{v}"),
            HPat::Range { lo, hi, inclusive } => put!(self, "{lo}{}{hi}", if *inclusive { "..=" } else { ".." }),
            HPat::Bool(b) => put!(self, "{b}"),
            HPat::Str(s) => put!(self, "\"{}\"", esc_str(s)),
            HPat::Variant { tag, fields } => {
                put!(self, "variant {tag}(");
                for (i, p) in fields {
                    put!(self, " {i}=");
                    self.pat(p);
                }
                self.out.push(')');
            }
            HPat::Or(ps) => {
                self.out.push_str("or(");
                for p in ps {
                    self.out.push(' ');
                    self.pat(p);
                }
                self.out.push(')');
            }
            HPat::None => self.out.push_str("none"),
            HPat::Some(p) => { self.out.push_str("some "); self.pat(p); }
            HPat::Member(i, p) => { put!(self, "member {i} "); self.pat(p); }
        }
    }
}

fn opt_local(l: Option<LocalId>) -> String {
    l.map_or("-".to_string(), |l| l.to_string())
}

pub(crate) fn esc_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('"', "\\\"").replace('\t', "\\t").replace('\r', "\\r")
}
