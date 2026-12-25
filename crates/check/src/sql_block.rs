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
use fastc_data::engine::{Described, Engine};
use fastc_data::ir::{self as data_ir, Level};
use fastc_data::levels::{self, ColumnFacts};
use fastc_data::project::Database;
use fastc_data::scan::{self, Piece};
use fastc_data::{shape, DataType};
use crate::predicate::Built;
use fastc_syntax::ast::{Expr, ExprKind, SqlPart, StrPart};

/// What `sql` blocks told the checker (ADR 0083 DB3).
/// A block's statement number and, once described, its result columns.
type SiteFacts = (usize, Option<Vec<ColumnFacts>>);

#[derive(Default)]
pub(crate) struct SqlState {
    /// Each block's statement, once per block however many rounds check
    /// it, in the order first met.
    pub statements: Vec<fastc_data::Statement>,
    /// A block's statement and result facts, by its file and start.
    pub(crate) by_site: HashMap<(usize, u32), SiteFacts>,
    /// Statements numbered so far, per database.
    numbered: HashMap<String, u32>,
    /// Each module's `database NAME` declaration.
    pub(crate) defaults: HashMap<usize, String>,
    /// Each module's predicates, by module and name (ADR 0083 section 9).
    pub(crate) predicates: HashMap<(usize, String), crate::predicate::Predicate>,
    /// The predicates whose bodies are being checked, innermost last.
    pub(crate) splicing: Vec<String>,
    /// Modules of dependency packages, which never take the
    /// application's only database (DB0, section 2.4).
    pub(crate) packages: std::collections::HashSet<usize>,
    /// Each `table` record, by type (ADR 0083 section 10).
    pub(crate) tables: HashMap<usize, crate::table::TableRecord>,
    /// Key operations whose last value, the key, is written first in the
    /// source but bound last (`update`): evaluated first all the same.
    pub(crate) key_first: std::collections::HashSet<(usize, u32)>,
    /// The type a key operation's value must have, and what it is, by
    /// the value's module and span.
    pub(crate) value_types: HashMap<(usize, u32, u32), (Ty, String)>,
}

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
        let databases = fastc_data::project::get();
        let db = match database {
            Some(name) => match databases.named(name) {
                Some(d) => Some(d),
                None => {
                    let help = if databases.declared {
                        format!("the databases in fastc.toml are {}", quoted(&databases.names()))
                    } else {
                        "name others in fastc.toml's `[database.NAME]` (ADR 0083 section 2)".into()
                    };
                    let message = if databases.declared {
                        format!("there is no database `{name}`")
                    } else {
                        format!("there is no database `{name}`: a program has one database, `main`, until `fastc.toml` names others")
                    };
                    self.err(span, message, help);
                    None
                }
            },
            None => match (self.sql.defaults.get(&self.current_module), databases.list.as_slice()) {
                (Some(name), _) => databases.named(name),
                (None, _) if self.sql.packages.contains(&self.current_module) => {
                    self.err(span, "a package's block names its database",
                        "write `sql NAME { … }` or `database NAME` in the module: a package never takes the application's database");
                    None
                }
                (None, [only]) => Some(only),
                _ => {
                    self.err(span, "this block's database isn't named, and the project has several",
                        format!("write `sql NAME {{ … }}`, or `database NAME` at the top of the module, one of {}", quoted(&databases.names())));
                    None
                }
            },
        };
        let engine = databases.engine_of(db.map(|d| d.name.as_str()));
        let pieces: Vec<Piece> = parts.iter().map(|p| match p {
            SqlPart::Text(t, s) => Piece::Text(t, s.start as usize),
            SqlPart::Value(_) | SqlPart::Splice { .. } => Piece::Value,
        }).collect();
        let problems = scan::check(engine, &pieces);
        let scanned = problems.is_empty();
        for problem in problems {
            self.err(Span::new(problem.start, problem.end.max(problem.start + 1)), problem.message, problem.help);
        }
        let value_ty = self.sigs[self.known(Known::ParamInt).expect("std.sqlite's params")].ret.clone();
        let mut b = Built { database: db.map(|d| d.name.clone()), ..Built::default() };
        self.sql_parts(cx, parts, &mut b, &value_ty, None);
        let Built { text, mut binds, params, mut refusals, values, failed, spliced, .. } = b;
        if self.sql.key_first.contains(&(self.current_module, span.start)) {
            if let Some(key) = binds.pop() {
                binds.insert(0, key);
            }
        }
        if failed {
            return (HExprKind::Int(0), Ty::Error);
        }
        let Some(db) = db else { return (HExprKind::Int(0), Ty::Error) };
        if scanned && values.len() == params.len() {
            self.describe_block(db, text.trim(), &values, span, &spliced, (cx.transaction_kind(), cx.transaction_limits(), cx.transaction_depth()));
        }
        let refused = match refusals.len() {
            0 => HExpr { kind: HExprKind::Str(String::new().into()), ty: Ty::Str },
            1 => refusals.pop().expect("one"),
            _ => self.known_call(Known::Refused, vec![HExpr { kind: HExprKind::Array(refusals), ty: Ty::Array(Box::new(Ty::Str)) }], Ty::Str),
        };
        let sql_ty = self.sigs[block].ret.clone();
        let args = vec![
            HExpr { kind: HExprKind::Str(text.trim().to_string().into()), ty: Ty::Str },
            HExpr { kind: HExprKind::Array(params), ty: Ty::Array(Box::new(value_ty)) },
            refused,
            HExpr { kind: HExprKind::Int(databases.index(&db.name).unwrap_or(0) as i64), ty: Ty::Int },
        ];
        let call = HExpr { kind: HExprKind::Call(block, args), ty: sql_ty.clone() };
        if binds.is_empty() {
            return (call.kind, sql_ty);
        }
        (HExprKind::Inline { binds, body: Box::new(call), at: At::NONE }, sql_ty)
    }

    /// One `$` value: evaluated once, into a local, and bound as the next
    /// numbered parameter, whose number it gives.
    pub(crate) fn sql_value(&mut self, cx: &mut FnCx, e: &Expr, b: &mut Built, value_ty: &Ty) -> Option<usize> {
        let v = match self.sql.value_types.get(&(self.current_module, e.span.start, e.span.end)).cloned() {
            Some((want, what)) => self.arg_for(cx, e, &want, || what.clone()),
            None => self.expr(cx, e, None),
        };
        if v.ty.has_error() {
            b.failed = true;
            return None;
        }
        let ty = v.ty.clone();
        let local = self.declare(cx, "_sql_value", e.span, ty.clone(), LocalKind::Var, false);
        cx.locals[local].used = true;
        cx.scopes.last_mut().expect("a scope").retain(|&id| id != local);
        b.binds.push((local, v));
        let at = HExpr { kind: HExprKind::Local(local), ty: ty.clone() };
        let name = shown(e);
        if let Some(d) = self.data_type(&ty) {
            b.values.push((d, e.span, name.clone()));
        }
        let engine = fastc_data::project::get().engine_of(b.database.as_deref());
        match self.bound(cx, engine, at, (&name, e.span), value_ty) {
            Some((param, refusal)) => {
                b.params.push(param);
                b.refusals.extend(refusal);
                Some(b.params.len())
            }
            None => {
                b.failed = true;
                None
            }
        }
    }

    /// The `Value` a `$` value of type `at.ty` is bound as, and the check
    /// for a value the engine can't hold (a `u64` above 2^63-1, NaN), by
    /// the engine's table (ADR 0083 section 6); none, reported, for a type
    /// it doesn't bind.
    fn bound(&mut self, cx: &mut FnCx, engine: &'static dyn Engine, at: HExpr, (name, span): (&str, Span), value_ty: &Ty)
        -> Option<(HExpr, Option<HExpr>)> {
        let call = |c: &Self, k: Known, args: Vec<HExpr>, ty: &Ty| c.known_call(k, args, ty.clone());
        let label = HExpr { kind: HExprKind::Str(name.to_string().into()), ty: Ty::Str };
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
            // ADR 0100 section 6: its 16 bytes on SQLite, its canonical
            // text on PostgreSQL (PG1's text format).
            Ty::Record(_) if self.is_known_type(&at.ty, crate::builtins::KnownType::Uuid) => {
                let (convert, param, ty) = match engine.kind() {
                    fastc_data::engine::EngineKind::Sqlite => (Known::UuidParamBytes, Known::ParamBlob, Ty::Array(Box::new(Ty::Fixed(Fixed::Byte)))),
                    _ => (Known::UuidParamText, Known::ParamText, Ty::Str),
                };
                let value = call(self, convert, vec![at], &ty);
                (call(self, param, vec![value], value_ty), None)
            }
            Ty::Opt(inner) if !matches!(*inner, Ty::Opt(_)) && self.data_type(&inner).is_some_and(|d| engine.bind(&d).is_ok()) => {
                // `none` is NULL; a present value is bound as its type is.
                let x = self.declare(cx, "_sql_present", span, (*inner).clone(), LocalKind::Var, false);
                cx.locals[x].used = true;
                cx.scopes.last_mut().expect("a scope").retain(|&id| id != x);
                let present = HExpr { kind: HExprKind::Local(x), ty: (*inner).clone() };
                let (param, check) = self.bound(cx, engine, present, (name, span), value_ty)?;
                let null = call(self, Known::ParamNull, vec![], value_ty);
                let opt = |none: HExpr, some: HExpr, ty: Ty| HExpr {
                    kind: HExprKind::Match { scrut: Box::new(at.clone()), arms: vec![
                        HArm { pat: HPat::None, guard: None, body: HArmBody::Expr(none) },
                        HArm { pat: HPat::Some(Box::new(HPat::Bind(x))), guard: None, body: HArmBody::Expr(some) },
                    ] },
                    ty,
                };
                let check = check.map(|c| opt(HExpr { kind: HExprKind::Str(String::new().into()), ty: Ty::Str }, c, Ty::Str));
                (opt(null, param, value_ty.clone()), check)
            }
            other => {
                let message = match self.data_type(&other) {
                    Some(d) => match engine.bind(&d) {
                        Err(r) => (format!("`{name}` is {}: {}", other.name(), r.message), r.help),
                        Ok(_) => (format!("`{name}` is {}, which {} doesn't bind", other.name(), engine.title()), String::new()),
                    },
                    None => (format!("`{name}` is {}, which a `sql` block doesn't bind", other.name()),
                        "bind a field, or `$(json.encode(x))` for a value stored as JSON text".into()),
                };
                self.err(span, message.0, message.1);
                return None;
            }
        })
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
            Ty::Record(_) if self.is_known_type(t, crate::builtins::KnownType::Uuid) => DataType::Uuid,
            Ty::Record(_) if self.is_known_type(t, crate::builtins::KnownType::Secret) => {
                let inner = match t { Ty::Record(r) => r.args.first().and_then(|a| self.data_type(a)).unwrap_or(DataType::Str), _ => DataType::Str };
                DataType::Secret(Box::new(inner))
            }
            Ty::Record(r) => DataType::Record { name: r.name.clone(), fields: Vec::new() },
            Ty::Sum(r) => DataType::Enum { name: r.name.clone(), labels: Vec::new() },
            _ => return None,
        })
    }

    /// Describes a block's statement on its database's schema database
    /// (ADR 0083 section 7): refuses what the engine refuses, a name the
    /// schema doesn't have, and a value that can never go into its
    /// column; records the statement and its result columns' facts.
    fn describe_block(&mut self, db: &Database, text: &str, values: &[(DataType, Span, String)], span: Span, spliced: &[(String, usize)], block: (Option<fastc_data::engine::TransactionKind>, (Option<u32>, Option<u32>), u32)) {
        // The block the statement is written in, and its limits as written.
        let (transaction, limits, savepoint) = block;
        let mark = self.diags.len();
        let site = (self.current_module, span.start);
        let known = self.sql.by_site.contains_key(&site);
        let toks = shape::tokens(text, &db.engine.quoting());
        let shape = shape::analyse(&toks);
        if transaction.is_some_and(|t| t.read_only()) && matches!(shape.kind, Some(shape::Kind::Insert | shape::Kind::Update | shape::Kind::Delete)) {
            self.err(span, "this statement changes the database, inside a `read` transaction block",
                "write it in a `transaction` block, or outside this one (transaction.read_only)");
        }
        // Row locks (ADR 0084 Revision 2): PostgreSQL's, held to the end
        // of a write transaction, so only inside one.
        if let Some(lock) = shape.locks.first() {
            let clause = format!("`FOR {}`", lock.strength);
            if db.engine.kind() == fastc_data::engine::EngineKind::Sqlite {
                self.err(span, format!("{clause} locks rows, which SQLite doesn't have: a write `transaction` block already holds the database's one write lock"),
                    "leave the locking clause out (sql.row_lock)");
            } else if transaction.is_none() {
                self.err(span, format!("{clause} outside a `transaction` block would release its lock as soon as the statement ends"),
                    "run it in a `transaction` block on this connection, where the lock lasts until the block ends (sql.row_lock)");
            } else if transaction.is_some_and(|t| t.read_only()) {
                self.err(span, format!("{clause} in a `read` block: PostgreSQL refuses row locks in a read-only transaction"),
                    "lock rows in a `transaction` block that may write (sql.row_lock)");
            }
        }
        let (mut facts, mut writes) = (None, None);
        let checked = match db.describe(text) {
            Described::Ok(desc) => {
                writes = Some(!desc.read_only);
                for (slot, table, column) in &shape.pairings {
                    let (Some(t), Some((value, at, name))) = (table, values.get(*slot as usize - 1)) else { continue };
                    if let Some((declared, _, strict)) = db.column(t, column) {
                        if let Some(why) = levels::bound_incompatible(&declared, strict, value) {
                            self.err(*at, format!("`{name}` meets column `{t}.{column}`, but {why}"),
                                "bind a value of the column's type (sql.bound_type)");
                        }
                    }
                }
                facts = Some(levels::columns(db, &desc, &shape));
                if db.schema.is_some() { "described against the schema its migrations make".to_string() } else { "parsed: no schema".to_string() }
            }
            Described::SyntaxError { message, .. } => {
                let with = match db.engine.library_version() {
                    Some(v) => format!("{} {v}", db.engine.title()),
                    None => db.engine.title().to_string(),
                };
                self.err(span, format!("{} refuses this statement: {message}", db.engine.title()),
                    format!("fix the SQL; the compiler checks it with {with} (sql.syntax)"));
                "refused".to_string()
            }
            Described::Unresolved { name, message } if db.schema.is_some() => {
                self.err(span, format!("{message}: the migrations of database `{}` make no `{name}`", db.name),
                    "check the name, or add a migration that makes it (sql.unknown_column)");
                "refused".to_string()
            }
            Described::Unresolved { name, .. } => format!("no schema: checked up to the first name it couldn't resolve (`{name}`)"),
            Described::NotAvailable => "not described".to_string(),
        };
        if !spliced.is_empty() {
            // Columns resolve where a predicate is spliced, so its text may
            // be what the engine refused (ADR 0083 section 9).
            let names: Vec<String> = spliced.iter().map(|(n, line)| format!("`{n}` (line {line})")).collect();
            let note = format!("the statement includes predicate{} {}", if names.len() == 1 { "" } else { "s" }, names.join(", "));
            for d in &mut self.diags[mark..] {
                d.help = Some(match d.help.take() { Some(h) => format!("{h}; {note}"), None => note.clone() });
            }
        }
        if known {
            return;
        }
        let used = db.engine.features(text);
        if let Some(floor) = db.floor {
            for (feature, version) in used.iter().filter(|(_, v)| *v > floor) {
                self.err(span, format!("this statement uses {feature}, which needs {} {}, but fastc.toml's sqlite_minimum for `{}` is {}",
                    db.engine.title(), shape::version_text(*version), db.name, shape::version_text(floor)),
                    "raise sqlite_minimum, or write the statement without it (sql.engine_version)");
            }
        }
        let features = used.into_iter().map(|(f, v)| (f, shape::version_text(v))).collect();
        let number = self.sql.numbered.entry(db.name.clone()).or_insert(0);
        *number += 1;
        let result = facts.as_ref().map(|f| f.iter().map(|c| {
            let (level, not_null) = (unknown_or(&c.class), match &c.not_null { Ok(()) => Level::Proven, Err(r) => Level::Unknown { reason: r.clone() } });
            data_ir::ResultColumn { name: c.name.clone(), field: None, target: None, level, not_null }
        }).collect()).unwrap_or_default();
        // What the engine says the statement does, else what its words say.
        let effect = match writes {
            Some(false) => data_ir::Effect::Read,
            Some(true) => data_ir::Effect::Write,
            None if matches!(shape.kind, Some(shape::Kind::Select)) => data_ir::Effect::Read,
            None if matches!(shape.kind, Some(shape::Kind::Insert | shape::Kind::Update | shape::Kind::Delete)) => data_ir::Effect::Write,
            None => data_ir::Effect::Unknown,
        };
        let statement = fastc_data::Statement {
            database: db.name.clone(),
            engine: db.engine.kind(),
            number: *number,
            text: text.to_string(),
            features,
            checked,
            parameters: values.iter().enumerate().map(|(i, (t, at, _))| data_ir::Parameter {
                slot: i as u32 + 1,
                fastc: t.clone(),
                engine: db.engine.bind(t).map(|(e, _)| e).unwrap_or(fastc_data::engine::EngineType(String::new())),
                source: data_ir::Site { file: self.current_module as u32, start: at.start, end: at.end },
            }).collect(),
            result,
            cardinality: None,
            effect,
            transaction,
            savepoint,
            locks: shape.locks.clone(),
            lock_timeout_ms: limits.0,
            statement_timeout_ms: limits.1,
            ownership: data_ir::Ownership::Value,
            contract: Default::default(),
            site: data_ir::Site { file: self.current_module as u32, start: span.start, end: span.end },
        };
        self.sql.statements.push(statement);
        self.sql.by_site.insert(site, (self.sql.statements.len() - 1, facts));
    }

    /// At a run call given a block directly: the result's columns against
    /// the row type, when the block was described (ADR 0083 sections 6
    /// and 7): duplicate, extra and missing columns, and a column that can
    /// never fit its field, are refused when compiling.
    fn check_result(&mut self, idx: usize, row: &Ty, block: Span) {
        let site = (self.current_module, block.start);
        let Some((at, facts)) = self.sql.by_site.get(&site).cloned() else { return };
        let cardinality = [(Known::SqlOne, data_ir::Cardinality::One), (Known::SqlMaybe, data_ir::Cardinality::Maybe),
            (Known::SqlAll, data_ir::Cardinality::All), (Known::SqlRows, data_ir::Cardinality::Rows)]
            .into_iter().find(|(k, _)| self.is_known(idx, *k)).map(|(_, c)| c);
        self.sql.statements[at].cardinality = cardinality;
        self.sql.statements[at].ownership = data_ir::Ownership::Direct;
        let Some(facts) = facts else { return };
        let fields: Vec<(Option<String>, Ty)> = match row {
            Ty::Record(r) if self.is_row_record(row) => {
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                self.types[r.id].variants[0].fields.iter().map(|(n, t)| (Some(n.clone()), generic::subst(t, &binding))).collect()
            }
            t => vec![(None, t.clone())],
        };
        let mut result = Vec::new();
        if let [(None, t)] = fields.as_slice() {
            if facts.len() != 1 {
                self.err(block, format!("the statement gives {} columns, and a scalar reads one", facts.len()),
                    format!("select one column, or read a record with fields {}", quoted(&facts.iter().map(|c| c.name.as_str()).collect::<Vec<_>>())));
                return;
            }
            result.push(self.fit_column(&facts[0], None, t, block));
        } else {
            for (i, c) in facts.iter().enumerate() {
                if facts[..i].iter().any(|d| d.name == c.name) {
                    self.err(block, format!("the result has two columns named `{}`", c.name),
                        format!("rename one with AS: `… AS {}_2` (sql.duplicate_column)", c.name));
                    return;
                }
            }
            for c in &facts {
                if !fields.iter().any(|(n, _)| n.as_deref() == Some(c.name.as_str())) {
                    self.err(block, format!("column `{}` has no field in {}", c.name, row.name()),
                        "add a field of that name, or leave the column out of the query (sql.extra_column)");
                    return;
                }
            }
            for (n, _) in &fields {
                if !facts.iter().any(|c| Some(c.name.as_str()) == n.as_deref()) {
                    self.err(block, format!("field `{}` of {} has no column in the result", n.as_deref().unwrap_or(""), row.name()),
                        "select a column of that name, with AS if needed; a default doesn't stand in for it (sql.missing_column)");
                    return;
                }
            }
            for c in &facts {
                let (n, t) = fields.iter().find(|(n, _)| n.as_deref() == Some(c.name.as_str())).cloned().expect("matched above");
                result.push(self.fit_column(c, n, &t, block));
            }
        }
        self.sql.statements[at].result = result;
    }

    /// One column against its target, refused when it can never fit.
    fn fit_column(&mut self, c: &ColumnFacts, field: Option<String>, t: &Ty, block: Span) -> data_ir::ResultColumn {
        let target = self.data_type(t);
        let (level, not_null) = match &target {
            Some(d) => levels::fits(c, d),
            None => (unknown_or(&c.class), Level::Unknown { reason: "not a column type".into() }),
        };
        if let Level::Incompatible { reason } = &level {
            let into = field.as_ref().map_or(format!("a {}", t.name()), |f| format!("field `{f}` ({})", t.name()));
            self.err(block, format!("column `{}` can never be read into {into}: {reason}", c.name),
                "change the field's type, or CAST the column in the query (sql.incompatible)");
        }
        data_ir::ResultColumn { name: c.name.clone(), field, target, level, not_null }
    }

    /// A row type `one`, `maybe` and `all` can decode into: a record whose
    /// fields are each a column's type, or one such type (ADR 0083
    /// section 6). Reported at the call otherwise.
    /// At a call of std.sqlite's `open`: a `database:` written as text
    /// must name one of the program's databases, and with several one
    /// must be named (ADR 0083 section 2).
    /// A module's `database NAME` must name one of the program's
    /// databases; its blocks that name none use it.
    pub(crate) fn database_default(&mut self, module: usize, decl: &Option<ast::DatabaseDecl>) {
        let Some(d) = decl else { return };
        let databases = fastc_data::project::get();
        if databases.named(&d.name).is_none() {
            let saved = std::mem::replace(&mut self.current_module, module);
            self.err(d.name_span, format!("there is no database `{}`", d.name), if databases.declared {
                format!("the databases in fastc.toml are {}", quoted(&databases.names()))
            } else {
                "a program without fastc.toml has one database, `main`; name others in fastc.toml's `[database.NAME]`".into()
            });
            self.current_module = saved;
            return;
        }
        self.sql.defaults.insert(module, d.name.clone());
    }

    /// `open`'s or `connect`'s database (`idx` is which): written as
    /// text naming one of the program's databases, of the engine whose
    /// module the call is (ADR 0083 Revision 4, ADR 0084 PG1).
    pub(crate) fn check_open_database(&mut self, idx: usize, database: Option<&Expr>, span: Span) {
        let databases = fastc_data::project::get();
        let module = self.known_std.get(&idx).copied().unwrap_or("sqlite");
        let call = if module == "postgres" { "connect" } else { "open" };
        let named = match database {
            Some(e) => {
                let name = match &e.kind {
                    ExprKind::Str(parts) => match parts.as_slice() {
                        [StrPart::Lit(name)] => Some(name),
                        _ => None,
                    },
                    _ => None,
                };
                let Some(name) = name else {
                    self.err(e.span, format!("`{call}`'s database is written as text, so the compiler can check it"),
                        format!("write one of {}: `database: \"{}\"`", quoted(&databases.names()), databases.names()[0]));
                    return;
                };
                let Some(d) = databases.named(name) else {
                    self.err(e.span, format!("there is no database `{name}`"),
                        format!("the program's databases are {}", quoted(&databases.names())));
                    return;
                };
                (d, e.span)
            }
            None if databases.list.len() > 1 => {
                let path = if call == "connect" { "url" } else { "path" };
                self.err(span, format!("this `{call}` doesn't say which database it opens, and the project has several"),
                    format!("write `{call}({path}, database: \"NAME\")`, one of {}", quoted(&databases.names())));
                return;
            }
            None => (&databases.list[0], span),
        };
        let (d, at) = named;
        let engine = d.engine.name();
        if engine == module {
            return;
        }
        let how = if engine == "postgres" { "std.postgres's `connect(url)`" } else { "std.sqlite's `open(path)`" };
        if databases.declared {
            self.err(at, format!("database `{}` is a {} database, which `{call}` doesn't open", d.name, d.engine.title()),
                format!("open it with {how}, or set its engine in fastc.toml: `[database.{}] engine = \"{module}\"`", d.name));
        } else {
            self.err(at, format!("`{call}` opens a {} database, and the program's one database, `main`, is SQLite's: no fastc.toml declares it", if module == "postgres" { "PostgreSQL" } else { "SQLite" }),
                format!("declare it in fastc.toml: `[database.main] engine = \"{module}\"`"));
        }
    }

    pub(crate) fn check_row_type(&mut self, idx: usize, binding: &[Option<Ty>], span: Span, block: Option<Span>) {
        if let (true, Some(b)) = (self.is_known(idx, Known::SqlRun), block) {
            if let Some(&(at, _)) = self.sql.by_site.get(&(self.current_module, b.start)) {
                self.sql.statements[at].cardinality = Some(data_ir::Cardinality::Count);
                self.sql.statements[at].ownership = data_ir::Ownership::Direct;
            }
            return;
        }
        if ![Known::SqlOne, Known::SqlMaybe, Known::SqlAll, Known::SqlRows].iter().any(|&k| self.is_known(idx, k)) {
            return;
        }
        let Some(Some(t)) = binding.first() else { return };
        if let (Some(b), false) = (block, t.has_error()) {
            let t = t.clone();
            self.check_result(idx, &t, b);
        }
        let column = |t: &Ty| match t {
            Ty::Opt(x) => self.is_column(x),
            t => self.is_column(t),
        };
        let ok = match t {
            Ty::Record(r) if self.is_row_record(t) => {
                let fields = self.types[r.id].variants[0].fields.clone();
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                match fields.iter().find(|(_, ft)| !column(&generic::subst(ft, &binding))) {
                    Some((name, ft)) => {
                        self.err(span, format!("field `{name}` of {} is {}, which no column holds", t.name(), ft.name()),
                            "a row's fields are int, the fixed integers, float, bool, str, [byte], Uuid, or an optional of one");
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

impl Checker<'_> {
    /// A column's own types: std.uuid's `Uuid` too (ADR 0100 section 6).
    pub(crate) fn is_column(&self, t: &Ty) -> bool {
        match t {
            Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Str => true,
            Ty::Array(x) => **x == Ty::Fixed(Fixed::Byte),
            Ty::Record(_) => self.is_known_type(t, crate::builtins::KnownType::Uuid),
            _ => false,
        }
    }

    /// Whether a row type `t` is read as a record of columns: not a
    /// `Secret`, and not a `Uuid`, which is one column.
    pub(crate) fn is_row_record(&self, t: &Ty) -> bool {
        matches!(t, Ty::Record(_)) && !self.is_known_type(t, crate::builtins::KnownType::Secret)
            && !self.is_known_type(t, crate::builtins::KnownType::Uuid)
    }
}

/// How a `$` value is named in messages and in `Range`: `genre`,
/// `book.title`, or `$(…)`.
pub(crate) fn shown(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Field { base, name, .. } => format!("{}.{name}", shown(base)),
        _ => "$(…)".into(),
    }
}

/// A class level, as the statement's own (no target yet).
fn unknown_or(class: &Result<levels::Class, String>) -> Level {
    match class {
        Ok(_) => Level::Proven,
        Err(r) => Level::Unknown { reason: r.clone() },
    }
}

/// `` `a`, `b` and `c` ``.
pub(crate) fn quoted(names: &[&str]) -> String {
    let q: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match q.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What the program needs at run time about each database (ADR 0083
/// sections 2, 7 and 12): its minimum, raised by every statement that
/// runs on it, its migrations and its schema fingerprint.
pub(crate) fn database_facts(statements: &[fastc_data::Statement]) -> Vec<data_ir::DatabaseFacts> {
    fastc_data::project::get().list.iter().map(|db| {
        let mut minimum = db.minimum;
        let mut reason = db.features.iter().filter(|f| f.1 == db.minimum).map(|f| (f.0.clone(), f.2.clone())).next();
        if reason.is_none() && db.floor == Some(db.minimum) {
            reason = Some(("sqlite_minimum".into(), "fastc.toml".into()));
        }
        for s in statements.iter().filter(|s| s.database == db.name) {
            for (feature, version) in &s.features {
                let v = shape::version_number(version).unwrap_or(0);
                if v > minimum {
                    minimum = v;
                    reason = Some((feature.clone(), format!("{} #{}", db.name, s.number)));
                }
            }
        }
        data_ir::DatabaseFacts {
            name: db.name.clone(),
            engine: db.engine.kind(),
            minimum,
            minimum_reason: reason,
            exclusive: db.exclusive,
            migrations: db.migrations.iter().map(|m| data_ir::MigrationFacts {
                version: i64::from(m.version), name: m.name.clone(), sha256: m.sha256.clone(), text: m.text.clone(),
            }).collect(),
            fingerprint: db.fingerprint.clone(),
            fingerprint_sql: db.fingerprint_sql.clone(),
        }
    }).collect()
}

