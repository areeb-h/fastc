//! `sql { … }` blocks (ADR 0083 sections 3 to 6): the block's text with
//! each `$` value replaced by the engine's numbered parameter, its values
//! evaluated once, left to right, and converted by the engine's binding
//! table, made into std.sqlite's `Sql`. What a block refuses is refused
//! here, when compiling: a statement the engine's table refuses, a second
//! statement, an engine's own parameter form, and a value of a type the
//! table doesn't bind.
use crate::builtins::Known;
use crate::hir::*;
use crate::*;
use fastc_data::scan::{self, Piece};
use fastc_data::DataType;
use fastc_syntax::ast::{Expr, ExprKind, SqlPart};

impl Checker<'_> {
    pub(crate) fn sql_block(&mut self, cx: &mut FnCx, database: &Option<String>, parts: &[SqlPart], span: Span) -> (HExprKind, Ty) {
        let Some(block) = self.known(Known::SqlBlock) else {
            for p in parts {
                if let SqlPart::Value(e) = p {
                    self.expr(cx, e, None);
                }
            }
            self.err(span, "a `sql` block needs std.sqlite", "import it: `import std.sqlite.{Db, open, one, all, run}`");
            return (HExprKind::Int(0), Ty::Error);
        };
        if let Some(name) = database {
            if name != "main" {
                self.err(span, format!("there is no database `{name}`: a program has one database, `main`, until `fastc.toml` names others"),
                    "write `sql { … }`; named databases (`[database.NAME]`) arrive with ADR 0083's DB3");
            }
        }
        let engine = fastc_data::engine("sqlite").expect("the SQLite engine");
        let pieces: Vec<Piece> = parts.iter().map(|p| match p {
            SqlPart::Text(t, s) => Piece::Text(t, s.start as usize),
            SqlPart::Value(_) => Piece::Value,
        }).collect();
        for problem in scan::check(engine, &pieces) {
            self.err(Span::new(problem.start, problem.end.max(problem.start + 1)), problem.message, problem.help);
        }
        let value_ty = self.sigs[self.known(Known::ParamInt).expect("std.sqlite's params")].ret.clone();
        let mut text = String::new();
        let mut binds = Vec::new();
        let mut params = Vec::new();
        let mut refusals = Vec::new();
        let mut failed = false;
        for p in parts {
            match p {
                SqlPart::Text(t, _) => text.push_str(t),
                SqlPart::Value(e) => {
                    let v = self.expr(cx, e, None);
                    if v.ty.has_error() {
                        failed = true;
                        continue;
                    }
                    let ty = v.ty.clone();
                    let local = self.declare(cx, "_sql_value", e.span, ty.clone(), LocalKind::Var, false);
                    cx.locals[local].used = true;
                    cx.scopes.last_mut().expect("a scope").retain(|&id| id != local);
                    binds.push((local, v));
                    let at = HExpr { kind: HExprKind::Local(local), ty: ty.clone() };
                    let name = shown(e);
                    match self.bound(cx, at, &name, &value_ty, e.span) {
                        Some((param, refusal)) => {
                            params.push(param);
                            refusals.extend(refusal);
                        }
                        None => failed = true,
                    }
                    text.push_str(&engine.parameter(params.len() as u32));
                }
            }
        }
        if failed {
            return (HExprKind::Int(0), Ty::Error);
        }
        let refused = match refusals.len() {
            0 => HExpr { kind: HExprKind::Str(String::new()), ty: Ty::Str },
            1 => refusals.pop().expect("one"),
            _ => self.known_call(Known::Refused, vec![HExpr { kind: HExprKind::Array(refusals), ty: Ty::Array(Box::new(Ty::Str)) }], Ty::Str),
        };
        let sql_ty = self.sigs[block].ret.clone();
        let args = vec![
            HExpr { kind: HExprKind::Str(text.trim().to_string()), ty: Ty::Str },
            HExpr { kind: HExprKind::Array(params), ty: Ty::Array(Box::new(value_ty)) },
            refused,
        ];
        let call = HExpr { kind: HExprKind::Call(block, args), ty: sql_ty.clone() };
        if binds.is_empty() {
            return (call.kind, sql_ty);
        }
        (HExprKind::Inline { binds, body: Box::new(call) }, sql_ty)
    }

    /// The `Value` a `$` value of type `at.ty` is bound as, and the check
    /// for a value the engine can't hold (a `u64` above 2^63-1, NaN), by
    /// SQLite's table (ADR 0083 section 6); none, reported, for a type it
    /// doesn't bind.
    fn bound(&mut self, cx: &mut FnCx, at: HExpr, name: &str, value_ty: &Ty, span: Span) -> Option<(HExpr, Option<HExpr>)> {
        let call = |c: &Self, k: Known, args: Vec<HExpr>, ty: &Ty| c.known_call(k, args, ty.clone());
        let label = HExpr { kind: HExprKind::Str(name.to_string()), ty: Ty::Str };
        Some(match at.ty.clone() {
            Ty::Int => (call(self, Known::ParamInt, vec![at], value_ty), None),
            Ty::Fixed(Fixed::U64) => {
                let check = call(self, Known::RefusedU64, vec![at.clone(), label], &Ty::Str);
                (call(self, Known::ParamU64, vec![at], value_ty), Some(check))
            }
            Ty::Fixed(_) => {
                let wide = HExpr { kind: HExprKind::Builtin(Builtin::IntTo, vec![at]), ty: Ty::Int };
                (call(self, Known::ParamInt, vec![wide], value_ty), None)
            }
            Ty::Float => {
                let check = call(self, Known::RefusedFloat, vec![at.clone(), label], &Ty::Str);
                (call(self, Known::ParamFloat, vec![at], value_ty), Some(check))
            }
            Ty::Bool => (call(self, Known::ParamBool, vec![at], value_ty), None),
            Ty::Str => (call(self, Known::ParamText, vec![at], value_ty), None),
            Ty::Array(x) if *x == Ty::Fixed(Fixed::Byte) => (call(self, Known::ParamBlob, vec![at], value_ty), None),
            Ty::Opt(inner) if !matches!(*inner, Ty::Opt(_)) && self.data_type(&inner).is_some_and(|d| self.binds(&d)) => {
                // `none` is NULL; a present value is bound as its type is.
                let x = self.declare(cx, "_sql_present", span, (*inner).clone(), LocalKind::Var, false);
                cx.locals[x].used = true;
                cx.scopes.last_mut().expect("a scope").retain(|&id| id != x);
                let present = HExpr { kind: HExprKind::Local(x), ty: (*inner).clone() };
                let (param, check) = self.bound(cx, present, name, value_ty, span)?;
                let null = call(self, Known::ParamNull, vec![], value_ty);
                let opt = |none: HExpr, some: HExpr, ty: Ty| HExpr {
                    kind: HExprKind::Match { scrut: Box::new(at.clone()), arms: vec![
                        HArm { pat: HPat::None, guard: None, body: HArmBody::Expr(none) },
                        HArm { pat: HPat::Some(Box::new(HPat::Bind(x))), guard: None, body: HArmBody::Expr(some) },
                    ] },
                    ty,
                };
                let check = check.map(|c| opt(HExpr { kind: HExprKind::Str(String::new()), ty: Ty::Str }, c, Ty::Str));
                (opt(null, param, value_ty.clone()), check)
            }
            other => {
                let message = match self.data_type(&other) {
                    Some(d) => match fastc_data::engine("sqlite").expect("SQLite").bind(&d) {
                        Err(r) => (format!("`{name}` is {}: {}", other.name(), r.message), r.help),
                        Ok(_) => (format!("`{name}` is {}, which SQLite doesn't bind", other.name()), String::new()),
                    },
                    None => (format!("`{name}` is {}, which a `sql` block doesn't bind", other.name()),
                        "bind a field, or `$(json.encode(x))` for a value stored as JSON text".into()),
                };
                self.err(span, message.0, message.1);
                return None;
            }
        })
    }

    /// Whether SQLite binds `d` as one value.
    fn binds(&self, d: &DataType) -> bool {
        fastc_data::engine("sqlite").expect("SQLite").bind(d).is_ok()
    }

    /// `t` as the engines see it, for their binding tables.
    fn data_type(&self, t: &Ty) -> Option<DataType> {
        Some(match t {
            Ty::Int => DataType::INT,
            Ty::Fixed(f) => DataType::Int { bits: f.bits() as u8, signed: f.signed() },
            Ty::Float => DataType::FLOAT,
            Ty::Bool => DataType::Bool,
            Ty::Str => DataType::Str,
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => DataType::Bytes,
            Ty::Array(x) => DataType::Array(Box::new(self.data_type(x)?)),
            Ty::Opt(x) => DataType::optional(self.data_type(x)?),
            Ty::Record(_) if self.is_known_type(t, crate::builtins::KnownType::Secret) => {
                let inner = match t { Ty::Record(r) => r.args.first().and_then(|a| self.data_type(a)).unwrap_or(DataType::Str), _ => DataType::Str };
                DataType::Secret(Box::new(inner))
            }
            Ty::Record(r) => DataType::Record { name: r.name.clone(), fields: Vec::new() },
            Ty::Sum(r) => DataType::Enum { name: r.name.clone(), labels: Vec::new() },
            _ => return None,
        })
    }

    /// A row type `one`, `maybe` and `all` can decode into: a record whose
    /// fields are each a column's type, or one such type (ADR 0083
    /// section 6). Reported at the call otherwise.
    pub(crate) fn check_row_type(&mut self, idx: usize, binding: &[Option<Ty>], span: Span) {
        if ![Known::SqlOne, Known::SqlMaybe, Known::SqlAll, Known::SqlRows].iter().any(|&k| self.is_known(idx, k)) {
            return;
        }
        let Some(Some(t)) = binding.first() else { return };
        let column = |t: &Ty| match t {
            Ty::Opt(x) => is_column(x),
            t => is_column(t),
        };
        let ok = match t {
            Ty::Record(r) if !self.is_known_type(t, crate::builtins::KnownType::Secret) => {
                let fields = self.types[r.id].variants[0].fields.clone();
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                match fields.iter().find(|(_, ft)| !column(&generic::subst(ft, &binding))) {
                    Some((name, ft)) => {
                        self.err(span, format!("field `{name}` of {} is {}, which no column holds", t.name(), ft.name()),
                            "a row's fields are int, the fixed integers, float, bool, str, [byte], or an optional of one");
                        return;
                    }
                    None => true,
                }
            }
            t => column(t),
        };
        if !ok && !t.has_error() {
            self.err(span, format!("a row can't be read as {}", t.name()),
                "read a record whose fields are columns, or a scalar from a one-column result");
        }
    }
}

/// A column's own types.
fn is_column(t: &Ty) -> bool {
    match t {
        Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Str => true,
        Ty::Array(x) => **x == Ty::Fixed(Fixed::Byte),
        _ => false,
    }
}

/// How a `$` value is named in messages and in `Range`: `genre`,
/// `book.title`, or `$(…)`.
fn shown(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Field { base, name, .. } => format!("{}.{name}", shown(base)),
        _ => "$(…)".into(),
    }
}
