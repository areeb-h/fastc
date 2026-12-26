//! Self-hosting reference dump for the parser (ADR 0072, SH2a to SH2c).
//! Not a public command.
//!
//! `parse_dump --harvest FILE…` prints each file whole, then every
//! function and test body, expression, type and pattern the Rust parser
//! finds in it, as fragments: a line `%% kind` (`file`, `block`, `expr`,
//! `type` or `pat`), then the fragment's source text. Files and fragments
//! whose text holds a line starting with `%% ` are left out.
//!
//! A `file` fragment prints `(File`, then one line per import, export,
//! function, type, extern block, test and view, in that order and in
//! source order within each, then `)`: the declarations as parsed,
//! before views become functions and default parameters' functions are
//! added.
//!
//! `parse_dump FILE` parses each fragment of FILE on its own and prints,
//! per fragment, `%% index kind`, one line with the tree as an
//! S-expression (`ERR` when parsing failed), then one line per
//! diagnostic, `(diag start end "message" "help")`, sorted by start.
//! `compiler/parse_dump.fc` prints the same for the parser written in
//! Fastc; `scripts/self-host-parser.sh` compares the two. `assert` is
//! printed as the Rust parser rewrites it (an `if` that panics).
//!
//! A node is `(Kind start end fields… children…)`. Text is quoted, with
//! `\ " newline tab return NUL` escaped as `\\ \" \n \t \r \0`. A float is
//! its source text without `_`. A missing part is `-`.

use fastc_syntax::ast::*;
use fastc_syntax::module_decl::{DefinitionKind, ImportSelection, ModuleDeclarations};
use fastc_syntax::parser::{parse_fragment, parse_module, Fragment};
use fastc_syntax::ui::ast::{Execution, UiBlock, UiItem, UiValue, ViewDecl};

fn q(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Dump<'a> {
    src: &'a str,
    out: String,
}

impl Dump<'_> {
    fn open(&mut self, kind: &str, span: fastc_syntax::Span) {
        self.out.push_str(&format!("({kind} {} {}", span.start, span.end));
    }
    fn sql_part(&mut self, p: &SqlPart) {
        match p {
            SqlPart::Text(t, sp) => self.out.push_str(&format!(" (Text {} {} {})", sp.start, sp.end, q(t))),
            SqlPart::Value(x) => { self.out.push(' '); self.expr(x); }
            SqlPart::Splice { name, name_span, args, span } => {
                self.out.push(' ');
                self.open("Splice", *span);
                self.name(name, *name_span);
                for a in args { self.out.push(' '); self.expr(a); }
                self.close();
            }
        }
    }
    fn word(&mut self, w: &str) {
        self.out.push(' ');
        self.out.push_str(w);
    }
    fn name(&mut self, n: &str, span: fastc_syntax::Span) {
        self.out.push_str(&format!(" ({} {} {})", q(n), span.start, span.end));
    }
    fn close(&mut self) {
        self.out.push(')');
    }

    fn ty(&mut self, t: &TypeExpr) {
        match t {
            TypeExpr::Name(n, s) => { self.open("TName", *s); self.word(&q(n)); }
            TypeExpr::Size(n, s) => { self.open("TSize", *s); self.word(&n.to_string()); }
            TypeExpr::Applied(n, args, s) => {
                self.open("TApplied", *s);
                self.word(&q(n));
                for a in args { self.out.push(' '); self.ty(a); }
            }
            TypeExpr::Array(t, s) => { self.open("TArray", *s); self.out.push(' '); self.ty(t); }
            TypeExpr::Opt(t, s) => { self.open("TOpt", *s); self.out.push(' '); self.ty(t); }
            TypeExpr::Tuple(items, s) => { self.open("TTuple", *s); for t in items { self.out.push(' '); self.ty(t); } }
            TypeExpr::Map(k, v, s) => { self.open("TMap", *s); self.out.push(' '); self.ty(k); self.out.push(' '); self.ty(v); }
            TypeExpr::Fn(params, ret, errs, s) => {
                self.open("TFn", *s);
                self.out.push_str(" (");
                for (i, p) in params.iter().enumerate() { if i > 0 { self.out.push(' '); } self.ty(p); }
                self.out.push_str(") ");
                match ret { Some(r) => self.ty(r), None => self.out.push('-') }
                self.out.push_str(" (");
                for (i, e) in errs.iter().enumerate() { if i > 0 { self.out.push(' '); } self.ty(e); }
                self.out.push(')');
            }
            TypeExpr::Union(items, s) => { self.open("TUnion", *s); for t in items { self.out.push(' '); self.ty(t); } }
        }
        self.close();
    }

    fn pat(&mut self, p: &Pat) {
        let s = p.span;
        match &p.kind {
            PatKind::Wild => self.open("PWild", s),
            PatKind::None => self.open("PNone", s),
            PatKind::Bind(n) => { self.open("PBind", s); self.word(&q(n)); }
            PatKind::Int(v) => { self.open("PInt", s); self.word(&v.to_string()); }
            PatKind::Byte(v) => { self.open("PByte", s); self.word(&v.to_string()); }
            PatKind::ByteRange { lo, hi, inclusive } => { self.open("PByteRange", s); self.word(&format!("{lo} {hi} {inclusive}")); }
            PatKind::Bool(b) => { self.open("PBool", s); self.word(&b.to_string()); }
            PatKind::Str(t) => { self.open("PStr", s); self.word(&q(t)); }
            PatKind::Range { lo, hi, inclusive } => { self.open("PRange", s); self.word(&format!("{lo} {hi} {inclusive}")); }
            PatKind::Variant { name, fields } => {
                self.open("PVariant", s);
                self.word(&q(name));
                for f in fields {
                    self.out.push_str(&format!(" (F {} {} {} ", q(&f.name), f.span.start, f.span.end));
                    match &f.pat { Some(p) => self.pat(p), None => self.out.push('-') }
                    self.out.push(')');
                }
            }
            PatKind::Or(alts) => { self.open("POr", s); for a in alts { self.out.push(' '); self.pat(a); } }
            PatKind::Tuple(items) => { self.open("PTuple", s); for a in items { self.out.push(' '); self.pat(a); } }
        }
        self.close();
    }

    fn opt_expr(&mut self, e: Option<&Expr>) {
        self.out.push(' ');
        match e { Some(e) => self.expr(e), None => self.out.push('-') }
    }

    fn args(&mut self, args: &[Arg]) {
        for a in args {
            self.out.push_str(" (Arg ");
            match &a.label { Some((l, sp)) => self.out.push_str(&format!("({} {} {})", q(l), sp.start, sp.end)), None => self.out.push('-') }
            self.word(&a.spread.to_string());
            self.out.push(' ');
            self.expr(&a.value);
            self.out.push(')');
        }
    }

    /// Explicit type arguments (ADR 0058), only when given.
    fn targs(&mut self, targs: &[TypeExpr]) {
        if targs.is_empty() {
            return;
        }
        self.out.push_str(" (TypeArgs");
        for t in targs {
            self.out.push(' ');
            self.ty(t);
        }
        self.out.push(')');
    }

    fn expr(&mut self, e: &Expr) {
        let s = e.span;
        match &e.kind {
            ExprKind::Int(v) => { self.open("Int", s); self.word(&v.to_string()); }
            ExprKind::Byte(v) => { self.open("Byte", s); self.word(&v.to_string()); }
            ExprKind::Float(..) => {
                self.open("Float", s);
                let text = self.src[s.start as usize..s.end as usize].replace('_', "");
                self.word(&text);
            }
            ExprKind::Bool(b) => { self.open("Bool", s); self.word(&b.to_string()); }
            ExprKind::Str(parts) => {
                self.open("Str", s);
                for p in parts {
                    match p {
                        StrPart::Lit(t) => self.out.push_str(&format!(" (Lit {})", q(t))),
                        StrPart::Hole(x, spec) => {
                            self.out.push_str(" (Hole ");
                            self.expr(x);
                            match spec {
                                None => self.out.push_str(" -"),
                                Some(f) => self.out.push_str(&format!(" (Spec {} {} {})",
                                    f.align.map_or("-".to_string(), |c| c.to_string()),
                                    f.width.map_or("-".to_string(), |w| w.to_string()),
                                    f.prec.map_or("-".to_string(), |p| p.to_string()))),
                            }
                            self.out.push(')');
                        }
                    }
                }
            }
            ExprKind::Sql { database, parts } => {
                self.open("Sql", s);
                self.word(&database.as_deref().map_or("-".to_string(), q));
                for p in parts { self.sql_part(p); }
            }
            ExprKind::Name(n) => { self.open("Name", s); self.word(&q(n)); }
            ExprKind::Array(items) => { self.open("Array", s); for x in items { self.out.push(' '); self.expr(x); } }
            ExprKind::CaseRow { rows, index } => { self.open("CaseRow", s); self.out.push_str(&format!(" {index}")); for x in rows { self.out.push(' '); self.expr(x); } }
            ExprKind::Map(entries) => {
                self.open("Map", s);
                for (k, v) in entries { self.out.push_str(" (Entry "); self.expr(k); self.out.push(' '); self.expr(v); self.out.push(')'); }
            }
            ExprKind::Tuple(items) => { self.open("Tuple", s); for x in items { self.out.push(' '); self.expr(x); } }
            ExprKind::Lambda { params, types, body } => {
                self.open("Lambda", s);
                self.out.push_str(" (Params");
                for ((n, sp), t) in params.iter().zip(types) {
                    self.name(n, *sp);
                    if let Some(t) = t { self.out.push(' '); self.ty(t); }
                }
                self.out.push_str(") ");
                self.expr(body);
            }
            ExprKind::Unary(op, x) => { self.open("Unary", s); self.word(&format!("{op:?}")); self.out.push(' '); self.expr(x); }
            ExprKind::Binary(op, a, b) => {
                self.open("Binary", s);
                self.word(&format!("{op:?}"));
                self.out.push(' ');
                self.expr(a);
                self.out.push(' ');
                self.expr(b);
            }
            ExprKind::Range { start, end, inclusive } => {
                self.open("Range", s);
                self.word(&inclusive.to_string());
                self.out.push(' ');
                self.expr(start);
                self.out.push(' ');
                self.expr(end);
            }
            ExprKind::Call { name, name_span, targs, args } => {
                self.open("Call", s);
                self.name(name, *name_span);
                self.targs(targs);
                self.args(args);
            }
            ExprKind::CallValue(f, args) => {
                self.open("CallValue", s);
                self.out.push(' ');
                self.expr(f);
                self.args(args);
            }
            ExprKind::Method { recv, name, name_span, targs, args, named } => {
                self.open("Method", s);
                self.name(name, *name_span);
                self.targs(targs);
                self.out.push(' ');
                self.expr(recv);
                self.out.push_str(" (Args");
                for a in args { self.out.push(' '); self.expr(a); }
                self.out.push_str(") (Named");
                for (l, sp, v) in named.iter() {
                    self.out.push_str(&format!(" ({} {} {} ", q(l), sp.start, sp.end));
                    self.expr(v);
                    self.out.push(')');
                }
                self.out.push(')');
            }
            ExprKind::Index(a, b) => { self.open("Index", s); self.out.push(' '); self.expr(a); self.out.push(' '); self.expr(b); }
            ExprKind::Slice { base, start, end } => {
                self.open("Slice", s);
                self.out.push(' ');
                self.expr(base);
                self.opt_expr(start.as_deref());
                self.opt_expr(end.as_deref());
            }
            ExprKind::Field { base, name, name_span } => {
                self.open("Field", s);
                self.name(name, *name_span);
                self.out.push(' ');
                self.expr(base);
            }
            ExprKind::With { base, fields } => {
                self.open("With", s);
                self.out.push(' ');
                self.expr(base);
                for (n, sp, v) in fields {
                    self.out.push_str(&format!(" ({} {} {} ", q(n), sp.start, sp.end));
                    self.expr(v);
                    self.out.push(')');
                }
            }
            ExprKind::IfElse(c, a, b) => {
                self.open("IfElse", s);
                for x in [c, a, b] { self.out.push(' '); self.expr(x); }
            }
            ExprKind::Match { scrut, arms } => {
                self.open("Match", s);
                self.out.push(' ');
                self.expr(scrut);
                for a in arms {
                    self.out.push_str(&format!(" (Arm {} {} ", a.span.start, a.span.end));
                    self.pat(&a.pat);
                    self.opt_expr(a.guard.as_ref());
                    self.out.push(' ');
                    match &a.body {
                        ArmBody::Expr(x) => self.expr(x),
                        ArmBody::Block(b) => self.block(b),
                    }
                    self.out.push(')');
                }
            }
            ExprKind::None => self.open("None", s),
            ExprKind::Try(x) => { self.open("Try", s); self.out.push(' '); self.expr(x); }
            ExprKind::Shown { value, must_fail } => {
                self.open("Shown", s);
                self.word(if *must_fail { "true" } else { "false" });
                self.out.push(' ');
                self.expr(value);
            }
            ExprKind::Catch { value, bind, handler } => {
                self.open("Catch", s);
                self.out.push(' ');
                self.expr(value);
                match bind { Some((n, sp)) => self.name(n, *sp), None => self.out.push_str(" -") }
                self.out.push(' ');
                match handler.as_ref() {
                    Handler::Value(x) => self.expr(x),
                    Handler::Jump(stmt) => self.stmt(stmt),
                    Handler::Block(b) => self.block(b),
                }
            }
            ExprKind::Transaction { mode, handle, name, name_span, limits, body } => {
                self.open("Transaction", s);
                self.word(match mode { TxMode::Write => "write", TxMode::Read => "read", TxMode::Serializable => "serializable", TxMode::Snapshot => "snapshot", TxMode::ReadSerializable => "read serializable" });
                self.out.push(' ');
                self.expr(handle);
                self.name(name, *name_span);
                if let Some(l) = limits.lock {
                    self.out.push_str(&format!(" lock_timeout={}", l.ms));
                }
                if let Some(l) = limits.statement {
                    self.out.push_str(&format!(" statement_timeout={}", l.ms));
                }
                self.out.push(' ');
                self.block(body);
            }
            ExprKind::Error => self.open("Error", s),
        }
        self.close();
    }

    fn block(&mut self, b: &Block) {
        self.open("Block", b.span);
        for st in &b.stmts { self.out.push(' '); self.stmt(st); }
        self.close();
    }

    fn stmt(&mut self, st: &Stmt) {
        let s = st.span;
        match &st.kind {
            StmtKind::Let { name, name_span, mutable, ty, value } => {
                self.open("Let", s);
                self.name(name, *name_span);
                self.word(if *mutable { "mut" } else { "let" });
                self.out.push(' ');
                match ty { Some(t) => self.ty(t), None => self.out.push('-') }
                self.out.push(' ');
                self.expr(value);
            }
            StmtKind::Set { name, name_span, value } => { self.open("Set", s); self.name(name, *name_span); self.out.push(' '); self.expr(value); }
            StmtKind::Assign { target, op, value } => {
                self.open("Assign", s);
                match op { Some(op) => self.word(&format!("{op:?}")), None => self.word("=") }
                self.out.push(' ');
                self.expr(target);
                self.out.push(' ');
                self.expr(value);
            }
            StmtKind::Destructure { pat, value, mutable } => {
                self.open("Destructure", s);
                if *mutable { self.out.push_str(" mut"); }
                self.out.push(' ');
                self.pat(pat);
                self.out.push(' ');
                self.expr(value);
            }
            StmtKind::TupleAssign { target, value } => { self.open("TupleAssign", s); self.out.push(' '); self.expr(target); self.out.push(' '); self.expr(value); }
            StmtKind::Expr(x) => { self.open("Do", s); self.out.push(' '); self.expr(x); }
            StmtKind::If { cond, then, els } => {
                self.open("If", s);
                self.out.push(' ');
                self.expr(cond);
                self.out.push(' ');
                self.block(then);
                self.out.push(' ');
                match els.as_deref() {
                    Some(Else::If(x)) => self.stmt(x),
                    Some(Else::Block(b)) => self.block(b),
                    None => self.out.push('-'),
                }
            }
            StmtKind::IfLet { name, name_span, value, then, els } => {
                self.open("IfLet", s);
                self.name(name, *name_span);
                self.out.push(' ');
                self.expr(value);
                self.out.push(' ');
                self.block(then);
                self.out.push(' ');
                match els { Some(b) => self.block(b), None => self.out.push('-') }
            }
            StmtKind::While { cond, body } => { self.open("While", s); self.out.push(' '); self.expr(cond); self.out.push(' '); self.block(body); }
            StmtKind::For { pat, iter, body } => {
                self.open("For", s);
                self.out.push(' ');
                self.pat(pat);
                self.out.push(' ');
                self.expr(iter);
                self.out.push(' ');
                self.block(body);
            }
            StmtKind::Region { name, name_span, body } => { self.open("Region", s); self.name(name, *name_span); self.out.push(' '); self.block(body); }
            StmtKind::Return(x) => { self.open("Return", s); self.opt_expr(x.as_ref()); }
            StmtKind::Fail(x) => { self.open("Fail", s); self.out.push(' '); self.expr(x); }
            StmtKind::Break => self.open("Break", s),
            StmtKind::Continue => self.open("Continue", s),
        }
        self.close();
    }
}

/// Every expression, type and pattern of a parsed file, as source spans.
struct Harvest<'a> {
    src: &'a str,
    out: String,
}

impl Harvest<'_> {
    fn put(&mut self, kind: &str, span: fastc_syntax::Span) {
        let text = &self.src[span.start as usize..span.end as usize];
        if text.is_empty() || text.contains("\n%% ") || text.starts_with("%% ") {
            return;
        }
        self.out.push_str(&format!("%% {kind}\n{text}\n"));
    }
    fn ty(&mut self, t: &TypeExpr) { self.put("type", t.span()); }
    fn params(&mut self, ps: &[Param]) { for p in ps { self.ty(&p.ty); } }
    fn expr(&mut self, e: &Expr) {
        self.put("expr", e.span);
        self.inner_blocks(e);
    }
    /// Statements inside a `match` arm's block, found anywhere in `e`.
    fn inner_blocks(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Match { scrut, arms } => {
                self.inner_blocks(scrut);
                for a in arms {
                    match &a.body {
                        ArmBody::Block(b) => self.block(b),
                        ArmBody::Expr(x) => self.inner_blocks(x),
                    }
                }
            }
            ExprKind::Array(xs) | ExprKind::Tuple(xs) | ExprKind::CaseRow { rows: xs, .. } => for x in xs { self.inner_blocks(x) },
            ExprKind::Call { args, .. } => for a in args { self.inner_blocks(&a.value) },
            ExprKind::CallValue(f, args) => { self.inner_blocks(f); for a in args { self.inner_blocks(&a.value) } }
            ExprKind::Method { recv, args, .. } => { self.inner_blocks(recv); for a in args { self.inner_blocks(a) } }
            ExprKind::Lambda { body, .. } | ExprKind::Unary(_, body) | ExprKind::Try(body) | ExprKind::Shown { value: body, .. } => self.inner_blocks(body),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => { self.inner_blocks(a); self.inner_blocks(b) }
            ExprKind::Catch { value, .. } => self.inner_blocks(value),
            ExprKind::Transaction { body, .. } => self.block(body),
            _ => {}
        }
    }
    fn block(&mut self, b: &Block) { for s in &b.stmts { self.stmt(s); } }
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Set { value, .. } => self.expr(value),
            StmtKind::Let { ty, value, .. } => { if let Some(t) = ty { self.ty(t); } self.expr(value); }
            StmtKind::Assign { target, value, .. } => { self.expr(target); self.expr(value); }
            StmtKind::Expr(e) | StmtKind::Fail(e) => self.expr(e),
            StmtKind::Return(e) => if let Some(e) = e { self.expr(e) },
            StmtKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                match els.as_deref() {
                    Some(Else::If(s)) => self.stmt(s),
                    Some(Else::Block(b)) => self.block(b),
                    None => {}
                }
            }
            StmtKind::While { cond, body } => { self.expr(cond); self.block(body); }
            StmtKind::For { pat, iter, body } => { self.put("pat", pat.span); self.expr(iter); self.block(body); }
            StmtKind::Destructure { value, .. } => self.expr(value),
            StmtKind::TupleAssign { target, value } => { self.expr(target); self.expr(value); }
            StmtKind::IfLet { value, then, els, .. } => {
                self.expr(value);
                self.block(then);
                if let Some(b) = els { self.block(b); }
            }
            StmtKind::Region { body, .. } => self.block(body),
            StmtKind::Break | StmtKind::Continue => {}
        }
    }
    fn program(&mut self, p: &Program) {
        for f in &p.fns {
            // Default parameters' hidden functions repeat their expressions.
            if fastc_syntax::defaults::is_default_function(&f.name) { continue; }
            self.params(&f.params);
            if let Some(t) = &f.ret { self.ty(t); }
            if let Some(fails) = &f.fails { for t in &fails.errs { self.ty(t); } }
            match &f.body {
                FnBody::Block(b) => { self.put("block", b.span); self.block(b) }
                FnBody::Expr(e) => self.expr(e),
                FnBody::Builtin(_) => {}
            }
        }
        for t in &p.types {
            match &t.body {
                TypeBody::Record(fields) => self.params(fields),
                TypeBody::Sum(variants) => for v in variants { self.params(&v.fields) },
                TypeBody::Interface(fns) => for f in fns {
                    self.params(&f.params);
                    if let Some(t) = &f.ret { self.ty(t); }
                },
            }
        }
        for t in &p.tests { self.put("block", t.body.span); self.block(&t.body); }
        for k in &p.consts {
            if let Some(t) = &k.ty { self.ty(t); }
            self.expr(&k.value);
        }
    }
}

/// Whole files (SH2c): one declaration per line.
impl Dump<'_> {
    fn sp(&mut self, s: Option<fastc_syntax::Span>) {
        match s {
            Some(s) => self.out.push_str(&format!(" (at {} {})", s.start, s.end)),
            None => self.out.push_str(" -"),
        }
    }
    fn opt_ty(&mut self, t: Option<&TypeExpr>) {
        self.out.push(' ');
        match t { Some(t) => self.ty(t), None => self.out.push('-') }
    }
    fn tparams(&mut self, ps: &[TypeParam]) {
        self.out.push_str(" (TParams");
        for p in ps {
            self.out.push_str(" (TParam");
            self.name(&p.name, p.span);
            for (b, s) in &p.bounds { self.name(b, *s); }
            self.out.push(')');
        }
        self.out.push(')');
    }
    fn param(&mut self, p: &Param) {
        self.out.push_str(" (FParam");
        self.name(&p.name, p.span);
        self.sp(p.borrow);
        self.sp(p.mutable);
        self.opt_ty(Some(&p.ty));
        self.opt_expr(p.default.as_ref());
        self.out.push(')');
    }
    fn params_list(&mut self, ps: &[Param]) {
        self.out.push_str(" (Params");
        for p in ps { self.param(p); }
        self.out.push(')');
    }
    fn fails(&mut self, f: Option<&Fails>) {
        match f {
            None => self.out.push_str(" -"),
            Some(f) => {
                self.out.push(' ');
                self.open("Fails", f.span);
                for t in &f.errs { self.out.push(' '); self.ty(t); }
                self.close();
            }
        }
    }
    fn func(&mut self, f: &FnDecl) {
        self.open("Fn", f.span);
        self.word(&format!("{} {}", f.synchronous, f.asynchronous));
        self.name(&f.name, f.name_span);
        self.tparams(&f.generics);
        self.params_list(&f.params);
        self.opt_ty(f.ret.as_ref());
        self.fails(f.fails.as_ref());
        match f.builtin {
            None => self.out.push_str(" -"),
            Some(BuiltinMark::Known(s)) => self.out.push_str(&format!(" (Known {} {})", s.start, s.end)),
            Some(BuiltinMark::Compiler(s)) => self.out.push_str(&format!(" (Compiler {} {})", s.start, s.end)),
        }
        self.out.push(' ');
        match &f.body {
            FnBody::Block(b) => self.block(b),
            FnBody::Expr(e) => self.expr(e),
            FnBody::Builtin(s) => { self.open("Builtin", *s); self.close(); }
        }
        self.close();
    }
    fn type_decl(&mut self, t: &TypeDecl) {
        self.open("Type", t.span);
        self.name(&t.name, t.name_span);
        self.tparams(&t.generics);
        self.sp(t.builtin);
        self.out.push(' ');
        match &t.body {
            TypeBody::Record(fields) => {
                self.out.push_str("(Record");
                for f in fields { self.param(f); }
                self.out.push(')');
            }
            TypeBody::Sum(variants) => {
                self.out.push_str("(Sum");
                for v in variants {
                    self.out.push_str(" (Variant");
                    self.name(&v.name, v.span);
                    for f in &v.fields { self.param(f); }
                    self.out.push(')');
                }
                self.out.push(')');
            }
            TypeBody::Interface(fns) => {
                self.out.push_str("(Interface");
                for f in fns {
                    self.out.push(' ');
                    self.open("IFn", f.span);
                    self.word(&q(&f.name));
                    self.params_list(&f.params);
                    self.opt_ty(f.ret.as_ref());
                    self.fails(f.fails.as_ref());
                    self.close();
                }
                self.out.push(')');
            }
        }
        let a = &t.access;
        self.out.push_str(" (Access");
        self.sp(a.sealed);
        self.sp(a.opaque);
        self.sp(a.literal);
        match &a.without {
            None => self.out.push_str(" -"),
            Some((names, s)) => {
                self.out.push(' ');
                self.open("Without", *s);
                for (n, s) in names { self.name(n, *s); }
                self.close();
            }
        }
        match &a.layout {
            None => self.out.push_str(" -"),
            Some((k, s)) => self.out.push_str(&format!(" (Layout {} {} {})", if *k == Layout::C { "c" } else { "packed" }, s.start, s.end)),
        }
        match &a.table {
            None => self.out.push_str(" -"),
            Some((n, s)) => {
                self.out.push_str(" (Table");
                self.name(n, *s);
                self.out.push(')');
            }
        }
        self.out.push_str(") (Json");
        for o in &t.json {
            self.out.push_str(" (JOpt");
            self.name(&o.name, o.span);
            match &o.value {
                JsonValue::None => self.out.push_str(" -"),
                JsonValue::Word(w, s) => { self.out.push_str(" (Word"); self.name(w, *s); self.out.push(')'); }
                JsonValue::Names(ns) => { self.out.push_str(" (Names"); for (n, s) in ns { self.name(n, *s); } self.out.push(')'); }
                JsonValue::Renames(rs) => {
                    self.out.push_str(" (Renames");
                    for (n, s, k) in rs { self.out.push_str(" (Rename"); self.name(n, *s); self.word(&q(k)); self.out.push(')'); }
                    self.out.push(')');
                }
                JsonValue::Rules(rs) => {
                    self.out.push_str(" (Rules");
                    for (n, s, r, rs) in rs { self.out.push_str(" (Rule"); self.name(n, *s); self.name(r, *rs); self.out.push(')'); }
                    self.out.push(')');
                }
            }
            self.out.push(')');
        }
        self.out.push(')');
        self.close();
    }
    fn extern_block(&mut self, b: &ExternBlock) {
        self.open("Extern", b.span);
        self.name(&b.header, b.header_span);
        self.out.push_str(" (Links");
        for (l, s) in &b.links { self.name(l, *s); }
        self.out.push_str(") (Handles");
        for h in &b.handles {
            self.out.push(' ');
            self.open("Handle", h.span);
            self.name(&h.name, h.name_span);
            match &h.repr {
                HandleRepr::Ptr(c, s) => { self.out.push_str(" (Ptr"); self.name(c, *s); self.out.push(')'); }
                HandleRepr::Int(t) => { self.out.push_str(" (IntRepr "); self.ty(t); self.out.push(')'); }
            }
            self.name(&h.drop, h.drop_span);
            self.close();
        }
        self.out.push_str(") (Consts");
        for c in &b.consts {
            self.out.push(' ');
            self.open("Const", c.span);
            self.name(&c.name, c.name_span);
            self.opt_ty(Some(&c.ty));
            self.close();
        }
        self.out.push_str(") (EFns");
        for f in &b.fns {
            self.out.push(' ');
            self.open("EFn", f.span);
            self.name(&f.name, f.name_span);
            for p in &f.params {
                self.out.push_str(" (EParam");
                self.name(&p.name, p.span);
                self.word(match p.mode { ParamMode::In => "in", ParamMode::Mut => "mut", ParamMode::Out => "out" });
                self.opt_ty(Some(&p.ty));
                self.out.push(')');
            }
            self.opt_ty(f.ret.as_ref());
            self.close();
        }
        self.out.push(')');
        self.close();
    }
    fn test(&mut self, t: &TestDecl) {
        self.open("Test", t.span);
        self.name(&t.name, t.name_span);
        if t.params.is_empty() { self.out.push_str(" -") } else { self.params_list(&t.params) }
        match &t.panics { Some(p) => self.word(&q(p)), None => self.word("-") }
        self.out.push(' ');
        match &t.cases {
            Some(c) => {
                self.open("Cases", c.span);
                self.out.push(' ');
                self.pat(&c.pat);
                for e in &c.items { self.out.push(' '); self.expr(e); }
                self.close();
            }
            None => self.out.push('-'),
        }
        self.out.push(' ');
        self.block(&t.body);
        self.close();
    }
    fn view(&mut self, v: &ViewDecl) {
        self.open("View", v.span);
        self.name(&v.name, v.name_span);
        match &v.declared {
            None => self.out.push_str(" -"),
            Some((e, s)) => self.out.push_str(&format!(" ({} {} {})", if *e == Execution::Client { "client" } else { "server" }, s.start, s.end)),
        }
        self.params_list(&v.params);
        self.out.push(' ');
        self.ui_block(&v.body);
        self.close();
    }
    fn ui_block(&mut self, b: &UiBlock) {
        self.open("UiBlock", b.span);
        for i in &b.items { self.out.push(' '); self.ui_item(i); }
        self.close();
    }
    fn opt_ui_block(&mut self, b: Option<&UiBlock>) {
        self.out.push(' ');
        match b { Some(b) => self.ui_block(b), None => self.out.push('-') }
    }
    fn ui_item(&mut self, i: &UiItem) {
        match i {
            UiItem::State { name, name_span, ty, init, span } => {
                self.open("State", *span);
                self.name(name, *name_span);
                self.opt_ty(ty.as_ref());
                self.opt_expr(Some(init));
            }
            UiItem::Derive { name, name_span, value, span } => {
                self.open("Derive", *span);
                self.name(name, *name_span);
                self.opt_expr(Some(value));
            }
            UiItem::Node(n) => {
                self.open("UiNode", n.span);
                self.name(&n.name, n.name_span);
                match &n.args {
                    None => self.out.push_str(" -"),
                    Some(args) => {
                        self.out.push_str(" (Args");
                        for a in args {
                            self.out.push(' ');
                            self.open("UiArg", a.span);
                            match &a.path {
                                None => self.out.push_str(" -"),
                                Some(path) => { self.out.push_str(" (Path"); for (n, s) in path { self.name(n, *s); } self.out.push(')'); }
                            }
                            self.out.push(' ');
                            match &a.value {
                                UiValue::Expr(e) => self.expr(e),
                                UiValue::Handler(b) => { self.out.push_str("(Handler "); self.block(b); self.out.push(')'); }
                                UiValue::Bind(n, s) => { self.out.push_str("(Bind"); self.name(n, *s); self.out.push(')'); }
                            }
                            self.close();
                        }
                        self.out.push(')');
                    }
                }
                self.opt_ui_block(n.block.as_ref());
            }
            UiItem::Expr(e) => { self.out.push_str("(UiExpr "); self.expr(e); self.out.push(')'); return; }
            UiItem::If { cond, then, els, span } => {
                self.open("UiIf", *span);
                self.opt_expr(Some(cond));
                self.opt_ui_block(Some(then));
                self.opt_ui_block(els.as_ref());
            }
            UiItem::For { name, name_span, iter, key, body, empty, span } => {
                self.open("UiFor", *span);
                self.name(name, *name_span);
                self.opt_expr(Some(iter));
                self.opt_expr(Some(key));
                self.opt_ui_block(Some(body));
                self.opt_ui_block(empty.as_ref());
            }
            UiItem::Match { scrut, arms, span } => {
                self.open("UiMatch", *span);
                self.opt_expr(Some(scrut));
                for a in arms {
                    self.out.push(' ');
                    self.open("UiArm", a.span);
                    self.out.push(' ');
                    self.pat(&a.pat);
                    self.opt_expr(a.guard.as_ref());
                    self.opt_ui_block(Some(&a.body));
                    self.close();
                }
            }
        }
        self.close();
    }
    fn file(&mut self, prog: &Program, modules: &ModuleDeclarations) {
        self.out.push_str("(File");
        for d in &modules.imports {
            self.out.push('\n');
            self.open("Import", d.span);
            self.word(&q(&d.path.qualified()));
            match &d.selection {
                ImportSelection::Module => self.out.push_str(" -"),
                ImportSelection::Names(ns) => for n in ns {
                    self.name(&n.name, n.span);
                    if let Some((a, s)) = &n.alias { self.out.push_str(" as"); self.name(a, *s); }
                },
            }
            if let Some((a, s)) = &d.alias { self.out.push_str(" as"); self.name(a, *s); }
            self.close();
        }
        for d in &modules.exports {
            self.out.push('\n');
            self.open("Export", d.span);
            self.word(match d.kind { DefinitionKind::Function => "fn", DefinitionKind::Type => "type", DefinitionKind::Constant => "const" });
            self.word(&q(&d.name));
            self.close();
        }
        for f in &prog.fns { self.out.push('\n'); self.func(f); }
        for t in &prog.types { self.out.push('\n'); self.type_decl(t); }
        for b in &prog.externs { self.out.push('\n'); self.extern_block(b); }
        for t in &prog.tests { self.out.push('\n'); self.test(t); }
        for v in &prog.views { self.out.push('\n'); self.view(v); }
        if let Some(d) = &prog.database {
            self.out.push('\n');
            self.open("Database", d.span);
            self.name(&d.name, d.name_span);
            self.close();
        }
        for d in &prog.predicates {
            self.out.push('\n');
            self.open("Predicate", d.span);
            self.name(&d.name, d.name_span);
            self.params_list(&d.params);
            for p in &d.body { self.sql_part(p); }
            self.close();
        }
        for k in &prog.consts {
            self.out.push('\n');
            self.open("ConstDecl", k.span);
            self.name(&k.name, k.name_span);
            self.opt_ty(k.ty.as_ref());
            self.out.push(' ');
            self.expr(&k.value);
            self.close();
        }
        self.out.push_str("\n)");
    }
}

/// The fragments of a fragment file: (kind, text).
/// Counts heap allocations for `--bench`, to compare with the Fastc
/// side's FC_RESOURCE_METRICS counters.
struct Counting;
static ALLOCATIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LIVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PEAK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        use std::sync::atomic::Ordering::Relaxed;
        ALLOCATIONS.fetch_add(1, Relaxed);
        let live = LIVE.fetch_add(l.size() as u64, Relaxed) + l.size() as u64;
        PEAK.fetch_max(live, Relaxed);
        unsafe { std::alloc::System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        LIVE.fetch_sub(l.size() as u64, std::sync::atomic::Ordering::Relaxed);
        unsafe { std::alloc::System.dealloc(p, l) }
    }
}
#[global_allocator]
static GLOBAL: Counting = Counting;

fn fragments(file: &str) -> Vec<(&str, &str)> {
    let Some(body) = file.strip_prefix("%% ") else { return Vec::new() };
    let chunks: Vec<&str> = body.split("\n%% ").collect();
    let last = chunks.len() - 1;
    chunks.into_iter().enumerate().map(|(i, chunk)| {
        let (kind, text) = chunk.split_once('\n').unwrap_or((chunk, ""));
        let text = if i == last { text.strip_suffix('\n').unwrap_or(text) } else { text };
        (kind, text)
    }).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--harvest") {
        let mut out = String::new();
        for path in &args[1..] {
            let Ok(src) = std::fs::read_to_string(path) else { continue };
            // The whole file first, diagnostics or not (SH2c).
            if !src.starts_with("%% ") && !src.contains("\n%% ") {
                out.push_str("%% file\n");
                out.push_str(&src);
                if !src.ends_with('\n') { out.push('\n'); }
            }
            let (prog, _, diags) = parse_module(&src);
            if !diags.is_empty() { continue; }
            let mut h = Harvest { src: &src, out: String::new() };
            h.program(&prog);
            out.push_str(&h.out);
        }
        print!("{out}");
        return;
    }
    if args.first().map(String::as_str) == Some("--bench") {
        // Parsing alone, as compiler/parse_bench.fc does: every fragment of
        // FILE, N passes, no dump; prints the fragments that parsed.
        let passes: usize = args.get(1).and_then(|n| n.parse().ok()).expect("usage: parse_dump --bench N FILE");
        let file = std::fs::read_to_string(&args[2]).expect("fragments must be UTF-8");
        let frags = fragments(&file);
        let mut parsed = 0usize;
        for _ in 0..passes {
            for (kind, text) in &frags {
                parsed += usize::from(parse_fragment(text, kind).0.is_some());
            }
        }
        println!("{parsed}");
        use std::sync::atomic::Ordering::Relaxed;
        eprintln!("rust_resources {{\"allocations\":{},\"peak_live_bytes\":{}}}", ALLOCATIONS.load(Relaxed), PEAK.load(Relaxed));
        return;
    }
    let path = args.first().expect("usage: parse_dump FILE | --harvest FILE… | --bench N FILE");
    let file = std::fs::read_to_string(path).expect("fragments must be UTF-8");
    let mut out = String::new();
    for (i, (kind, text)) in fragments(&file).into_iter().enumerate() {
        out.push_str(&format!("%% {i} {kind}\n"));
        let (parsed, diags) = parse_fragment(text, kind);
        let mut d = Dump { src: text, out: String::new() };
        match &parsed {
            None => d.out.push_str("ERR"),
            Some(Fragment::Expr(e)) => d.expr(e),
            Some(Fragment::Type(t)) => d.ty(t),
            Some(Fragment::Pat(p)) => d.pat(p),
            Some(Fragment::Block(b)) => d.block(b),
            Some(Fragment::File(prog, modules)) => d.file(prog, modules),
        }
        out.push_str(&d.out);
        out.push('\n');
        for g in &diags {
            out.push_str(&format!("(diag {} {} {} {})\n", g.span.start, g.span.end, q(&g.message), q(g.help.as_deref().unwrap_or(""))));
        }
    }
    print!("{out}");
}
