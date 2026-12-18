//! `table` records and their key operations (ADR 0083 section 10, DB6).
//!
//! `type Book(…) table books` binds a record to a table of its module's
//! database. The checker verifies it against the table the migrations
//! make: every field a column, the key one column that can't be `NULL`.
//! Each key operation (`get`, `require`, `insert`, `update`, `delete`) is
//! a statement the compiler writes, listed by `fastc explain sql`, and run
//! through the same `sql` block, binding and decoding paths as one the
//! program writes: `get` and `require` are `maybe` and `one` of a `SELECT`
//! naming the record's fields, `insert` is `one` of an `INSERT … RETURNING`
//! the key, and `update` and `delete` say whether a row had the key.
use crate::args::{Args, Named};
use crate::builtins::Known;
use crate::hir::*;
use crate::*;
use fastc_data::engine::TableDescription;
use fastc_data::ir::{Cardinality, Effect, KeyOperation};
use fastc_data::levels;
use fastc_syntax::ast::{Expr, ExprKind, SqlPart};

/// The methods of a database handle that take a `table` record.
pub(crate) const KEY_OPERATIONS: [&str; 5] = ["get", "require", "insert", "update", "delete"];

/// A record bound to a table, once verified.
#[derive(Clone)]
pub(crate) struct TableRecord {
    pub database: String,
    pub table: String,
    /// The key's column, which is also the record's field.
    pub key: String,
    pub key_ty: Ty,
    /// The record's fields, in order, each a column of the table.
    pub fields: Vec<(String, Ty)>,
    pub description: TableDescription,
}

/// A table name or column written into generated SQL, always quoted.
fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl Checker<'_> {
    /// Type `id`'s `table NAME`, checked against the schema of its
    /// module's database (ADR 0083 section 10).
    pub(crate) fn declare_table(&mut self, id: usize, t: &ast::TypeDecl, module: usize) {
        let Some((table, span)) = &t.access.table else { return };
        let span = *span;
        let ast::TypeBody::Record(params) = &t.body else {
            self.err(span, "only a record is a `table` row", "a row is a record whose fields are its columns");
            return;
        };
        if !t.generics.is_empty() {
            self.err(span, "a generic record isn't a `table` row", "give the record its fields' types");
            return;
        }
        let databases = fastc_data::project::get();
        let db = match (self.sql.defaults.get(&module), databases.list.as_slice()) {
            (Some(name), _) => databases.named(name),
            (None, _) if self.sql.packages.contains(&module) => {
                self.err(span, "a package's `table` record names its database",
                    "write `database NAME` in the module: a package never takes the application's database (sql.database)");
                return;
            }
            (None, [only]) => Some(only),
            _ => {
                self.err(span, format!("`{}`'s database isn't named, and the project has several", t.name),
                    format!("write `database NAME` at the top of the module, one of {} (sql.database)",
                        crate::sql_block::quoted(&databases.names())));
                return;
            }
        };
        let Some(db) = db else { return };
        if db.engine.name() == "postgres" {
            // PostgreSQL's schema comes from its catalogue, read at build
            // time from a development database (ADR 0084, PG2 and PG5).
            self.err(span, format!("`table {table}` is on database `{}`, a PostgreSQL database, and `table` records are SQLite's for now", db.name),
                "write the statements as `sql { … }` blocks run with std.postgres's `one`, `maybe`, `all` and `run` (ADR 0084 PG5 brings `table` records to PostgreSQL)");
            return;
        }
        if db.schema.is_none() {
            self.err(span, format!("`table {table}` needs database `{}`'s schema, and it has no migrations", db.name),
                format!("name its migrations in fastc.toml, `[database.{}]` with `migrations = \"migrations/{}\"`, so the compiler knows the table's key and columns (sql.table)", db.name, db.name));
            return;
        }
        let Some(description) = db.table(table) else {
            self.err(span, format!("the migrations of database `{}` make no table `{table}`", db.name),
                "check the name, or add a migration that makes it; a view isn't a `table` record's table (sql.table)");
            return;
        };
        let key = description.key();
        let key = match key.as_slice() {
            [] => {
                self.err(span, format!("table `{table}` has no primary key, so a record has no key to get, update or delete by"),
                    "declare one in a migration: `id INTEGER PRIMARY KEY` (sql.table)");
                return;
            }
            [one] => (*one).clone(),
            many => {
                let names: Vec<&str> = many.iter().map(|c| c.name.as_str()).collect();
                self.err(span, format!("table `{table}`'s primary key has {} columns, {}, and a `table` record's key is one column", many.len(), crate::sql_block::quoted(&names)),
                    "read and write it with `sql { … }` blocks; a composite key is a later slice (sql.table)");
                return;
            }
        };
        if !key.not_null {
            self.err(span, format!("table `{table}`'s primary key `{}` may be NULL", key.name),
                "in SQLite only an INTEGER PRIMARY KEY, or the key of a STRICT or WITHOUT ROWID table, can't be: make the table STRICT, or the key INTEGER PRIMARY KEY (sql.table)");
            return;
        }
        let fields = self.types[id].variants.first().map(|v| v.fields.clone()).unwrap_or_default();
        let mut ok = true;
        for ((name, ty), p) in fields.iter().zip(params) {
            let Some(column) = description.column(name) else {
                self.err(p.span, format!("field `{name}` of {} has no column in table `{table}`", t.name),
                    format!("a `table` record's fields are columns of its table; the columns are {} (sql.table)",
                        crate::sql_block::quoted(&description.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>())));
                ok = false;
                continue;
            };
            let inner = match ty { Ty::Opt(x) => (**x).clone(), t => t.clone() };
            let Some(d) = self.column_data_type(&inner) else {
                self.err(p.span, format!("field `{name}` of {} is {}, which no column holds", t.name, ty.name()),
                    "a row's fields are int, the fixed integers, float, bool, str, [byte], Uuid, or an optional of one");
                ok = false;
                continue;
            };
            // A `Uuid` is written as its 16 bytes (ADR 0100 section 6),
            // so its column must keep them to compare as keys.
            if d == fastc_data::DataType::Uuid {
                if let Some(why) = levels::uuid_field_refused(&column.declared.0) {
                    self.err(p.span, format!("field `{name}` of {} meets column `{table}.{name}`, but {why}", t.name),
                        "declare the column BLOB; text a database already holds is read with a `sql { … }` block into a `Uuid` (sql.incompatible)");
                    ok = false;
                    continue;
                }
            }
            // Reading: a column whose type the engine enforces must decode
            // into the field; writing: the field's values must go in.
            let read = description.enforced.then(|| levels::strict_class(&column.declared.0)).flatten().and_then(|class| {
                let facts = levels::ColumnFacts { name: name.clone(), class: Ok(class), not_null: Ok(()) };
                match levels::fits(&facts, &d).0 {
                    fastc_data::ir::Level::Incompatible { reason } => Some(reason),
                    _ => None,
                }
            });
            if let Some(why) = read.or_else(|| levels::bound_incompatible(&column.declared.0, description.enforced, &d)) {
                self.err(p.span, format!("field `{name}` of {} meets column `{table}.{name}`, but {why}", t.name),
                    "give the field the column's type (sql.incompatible)");
                ok = false;
            }
        }
        let Some((_, key_ty)) = fields.iter().find(|(n, _)| *n == key.name).cloned() else {
            self.err(span, format!("{} has no field for table `{table}`'s key `{}`", t.name, key.name),
                format!("add the key as a field: `{}: …` (sql.table)", key.name));
            return;
        };
        if !ok {
            return;
        }
        self.sql.tables.insert(id, TableRecord {
            database: db.name.clone(), table: table.clone(), key: key.name.clone(), key_ty, fields, description,
        });
    }

    /// `t` as the engines see it, if it is a column's type.
    fn column_data_type(&self, t: &Ty) -> Option<fastc_data::DataType> {
        use fastc_data::DataType;
        Some(match t {
            Ty::Int => DataType::INT,
            Ty::Fixed(f) => DataType::Int { bits: f.bits() as u8, signed: f.signed() },
            Ty::Float => DataType::FLOAT,
            Ty::Bool => DataType::Bool,
            Ty::Str => DataType::Str,
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => DataType::Bytes,
            Ty::Record(_) if self.is_known_type(t, crate::builtins::KnownType::Uuid) => DataType::Uuid,
            _ => return None,
        })
    }

    /// `db.get[Book](id)` and the other key operations on a database
    /// handle `r`; None when `r` isn't one, to check the call as any other.
    pub(crate) fn key_operation(&mut self, cx: &mut FnCx, r: &HExpr, method: (&str, &[ast::TypeExpr]),
        args: (&[Expr], &[Named]), span: Span, expected: Option<&Ty>) -> Option<(HExprKind, Ty)> {
        let ((name, written), (args, named)) = (method, args);
        let one = self.known(Known::SqlOne)?;
        if self.sigs[one].params.first().map(|(_, t)| t) != Some(&r.ty) {
            return None;
        }
        let err = (HExprKind::Int(0), Ty::Error);
        let skip = |c: &mut Self, cx: &mut FnCx| {
            for a in args {
                c.expr(cx, a, None);
            }
            for a in named {
                c.expr(cx, a.value, None);
            }
        };
        let (targs, at) = self.explicit_targs(written)?;
        let record = match targs.as_slice() {
            [Ty::Record(rr)] => self.sql.tables.get(&rr.id).cloned().map(|t| (t, targs[0].clone())),
            _ => None,
        };
        let Some((table, row)) = record else {
            if !targs.iter().any(Ty::has_error) {
                let shown = targs.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ");
                self.err(at, format!("`.{name}[{shown}]` takes a `table` record, and {shown} isn't one"),
                    format!("bind a record to its table: `type {shown}(…) table NAME` (sql.table)"));
            }
            skip(self, cx);
            return Some(err);
        };
        let op = match name {
            "get" => KeyOperation::Get,
            "require" => KeyOperation::Require,
            "insert" => KeyOperation::Insert,
            "update" => KeyOperation::Update,
            _ => KeyOperation::Delete,
        };
        let Some(parts) = self.key_statement(op, &table, &row, args, named, span) else {
            // Each value is still checked, as the field or key it would be.
            for a in args {
                let want = table.key_ty.clone();
                self.arg_for(cx, a, &want, || format!("the key `{}` of table `{}`", table.key, table.table));
            }
            for a in named {
                match table.fields.iter().find(|(f, _)| f == a.label).map(|(_, t)| t.clone()) {
                    Some(want) => {
                        self.arg_for(cx, a.value, &want, || format!("field `{}` of {}", a.label, row.name()));
                    }
                    None => {
                        self.expr(cx, a.value, None);
                    }
                }
            }
            return Some(err);
        };
        let site = (self.current_module, span.start);
        if op == KeyOperation::Update {
            self.sql.key_first.insert(site);
        }
        let block = Expr { kind: ExprKind::Sql { database: Some(table.database.clone()), parts }, span };
        let (runner, targ) = match op {
            KeyOperation::Get => (Known::SqlMaybe, Some(row.clone())),
            KeyOperation::Require => (Known::SqlOne, Some(row.clone())),
            KeyOperation::Insert => (Known::SqlOne, Some(table.key_ty.clone())),
            KeyOperation::Update | KeyOperation::Delete => (Known::SqlKeyChanged, None),
        };
        let idx = self.known(runner)?;
        let given = Args { positional: vec![&block], named: Vec::new(), expected: expected.cloned(), targs: targ.map(|t| (vec![t], at)), first: false };
        let result = self.call_resolved(cx, idx, name, Some(r.clone()), &given, span);
        if let Some(&(i, _)) = self.sql.by_site.get(&site) {
            self.sql.statements[i].cardinality = Some(Cardinality::Key(op));
            self.sql.statements[i].ownership = fastc_data::ir::Ownership::Direct;
            self.sql.statements[i].effect = if matches!(op, KeyOperation::Get | KeyOperation::Require) { Effect::Read } else { Effect::Write };
        }
        Some(result)
    }

    /// The statement a key operation runs, as a block's parts; None, with
    /// the reason reported, when the call can't make one.
    fn key_statement(&mut self, op: KeyOperation, t: &TableRecord, row: &Ty, args: &[Expr], named: &[Named], span: Span) -> Option<Vec<SqlPart>> {
        let call = format!("{}[{}]", match op {
            KeyOperation::Get => "get", KeyOperation::Require => "require", KeyOperation::Insert => "insert",
            KeyOperation::Update => "update", KeyOperation::Delete => "delete",
        }, row.name());
        let text = |s: String| SqlPart::Text(s, span);
        let key_ty = t.key_ty.clone();
        let key_arg = |c: &mut Self, needs_fields: bool| -> Option<Expr> {
            match args {
                [k] => {
                    c.sql.value_types.insert((c.current_module, k.span.start, k.span.end), (key_ty.clone(), format!("the key `{}` of table `{}`", t.key, t.table)));
                    Some(k.clone())
                }
                _ => {
                    let rest = if needs_fields { ", then the fields it sets by name" } else { "" };
                    c.err(span, format!("`{call}` takes the key, `{}`, by position{rest}", t.key),
                        format!("write `.{call}({}{})`", t.key, if needs_fields { ", field: value" } else { "" }));
                    None
                }
            }
        };
        let fields_list = t.fields.iter().map(|(n, _)| ident(n)).collect::<Vec<_>>().join(", ");
        match op {
            KeyOperation::Get | KeyOperation::Require | KeyOperation::Delete => {
                if let Some(n) = named.first() {
                    self.err(n.span, format!("`{call}` takes only the key"), format!("write `.{call}({})`", t.key));
                    return None;
                }
                let key = key_arg(self, false)?;
                let head = if op == KeyOperation::Delete {
                    format!("DELETE FROM {} WHERE {} = ", ident(&t.table), ident(&t.key))
                } else {
                    format!("SELECT {fields_list} FROM {} WHERE {} = ", ident(&t.table), ident(&t.key))
                };
                Some(vec![text(head), SqlPart::Value(key), text(String::new())])
            }
            KeyOperation::Update => {
                let key = key_arg(self, true)?;
                if named.is_empty() {
                    self.err(span, format!("`{call}` sets no field"),
                        format!("name the fields it sets: `.{call}({}, field: value)`; an update changes only the fields named (sql.empty_update)", t.key));
                    return None;
                }
                let names = self.key_fields(t, row, named, &call, true)?;
                let mut parts = vec![text(format!("UPDATE {} SET ", ident(&t.table)))];
                for (i, (n, value)) in names.into_iter().enumerate() {
                    let comma = if i == 0 { "" } else { ", " };
                    match parts.last_mut() {
                        Some(SqlPart::Text(s, _)) => s.push_str(&format!("{comma}{} = ", ident(&n))),
                        _ => parts.push(text(format!("{comma}{} = ", ident(&n)))),
                    }
                    parts.push(SqlPart::Value(value));
                    parts.push(text(String::new()));
                }
                if let Some(SqlPart::Text(s, _)) = parts.last_mut() {
                    s.push_str(&format!(" WHERE {} = ", ident(&t.key)));
                }
                parts.push(SqlPart::Value(key));
                parts.push(text(String::new()));
                Some(parts)
            }
            KeyOperation::Insert => {
                if let Some(a) = args.first() {
                    self.err(a.span, format!("`{call}` takes its fields by name"),
                        format!("write `.{call}({})`", t.fields.iter().filter(|(n, _)| t.description.column(n).is_some_and(|c| !c.generated && !c.assigned)).map(|(n, _)| format!("{n}:")).collect::<Vec<_>>().join(", ")));
                    return None;
                }
                let names = self.key_fields(t, row, named, &call, false)?;
                let given: Vec<&str> = names.iter().map(|(n, _)| n.as_str()).collect();
                let missing: Vec<&str> = t.description.columns.iter()
                    .filter(|c| !c.generated && !c.assigned && !c.default && !given.contains(&c.name.as_str()))
                    .filter(|c| c.not_null || t.fields.iter().any(|(n, _)| *n == c.name))
                    .map(|c| c.name.as_str()).collect();
                if !missing.is_empty() {
                    let absent: Vec<&str> = missing.iter().copied().filter(|m| !t.fields.iter().any(|(n, _)| n == m)).collect();
                    let help = if absent.is_empty() {
                        format!("add {}; only generated columns, the rowid key and columns with a DEFAULT may be left out (sql.missing_column)",
                            missing.iter().map(|m| format!("`{m}:`")).collect::<Vec<_>>().join(", "))
                    } else {
                        format!("{} NOT NULL without a DEFAULT and {} has no field for {}: add the field{}, or give the column a DEFAULT (sql.missing_column)",
                            if absent.len() == 1 { "it is" } else { "they are" }, row.name(), if absent.len() == 1 { "it" } else { "them" },
                            if absent.len() == 1 { "" } else { "s" })
                    };
                    self.err(span, format!("`{call}` doesn't give {}", crate::sql_block::quoted(&missing)), help);
                    return None;
                }
                let mut parts = Vec::new();
                if names.is_empty() {
                    parts.push(text(format!("INSERT INTO {} DEFAULT VALUES RETURNING {}", ident(&t.table), ident(&t.key))));
                    return Some(parts);
                }
                let columns = names.iter().map(|(n, _)| ident(n)).collect::<Vec<_>>().join(", ");
                parts.push(text(format!("INSERT INTO {} ({columns}) VALUES (", ident(&t.table))));
                let count = names.len();
                for (i, (_, value)) in names.into_iter().enumerate() {
                    parts.push(SqlPart::Value(value));
                    parts.push(text(if i + 1 == count { format!(") RETURNING {}", ident(&t.key)) } else { ", ".into() }));
                }
                Some(parts)
            }
        }
    }

    /// The fields an `insert` or `update` names, each a field of the
    /// record that may be written there, with its value; reported and
    /// None otherwise.
    fn key_fields(&mut self, t: &TableRecord, row: &Ty, named: &[Named], call: &str, update: bool) -> Option<Vec<(String, Expr)>> {
        let mut out: Vec<(String, Expr)> = Vec::new();
        let mut ok = true;
        for n in named {
            let Some((_, ty)) = t.fields.iter().find(|(f, _)| f == n.label) else {
                self.err(n.span, format!("{} has no field `{}`", row.name(), n.label),
                    format!("the fields are {}", crate::sql_block::quoted(&t.fields.iter().map(|(f, _)| f.as_str()).collect::<Vec<_>>())));
                ok = false;
                continue;
            };
            if out.iter().any(|(f, _)| f == n.label) {
                self.err(n.span, format!("`{call}` names `{}` twice", n.label), "name each field once");
                ok = false;
                continue;
            }
            let column = t.description.column(n.label).expect("verified when declared");
            if column.generated {
                self.err(n.span, format!("`{}` is a generated column of table `{}`, which the database computes", n.label, t.table),
                    format!("leave it out of `{call}` (sql.generated_column)"));
                ok = false;
                continue;
            }
            if update && n.label == t.key {
                self.err(n.span, format!("`{call}` can't change the key `{}`", n.label),
                    "the key says which row is updated; change it with a `sql { UPDATE … }` block if you mean to (sql.key_column)");
                ok = false;
                continue;
            }
            self.sql.value_types.insert((self.current_module, n.value.span.start, n.value.span.end),
                (ty.clone(), format!("field `{}` of {}", n.label, row.name())));
            out.push((n.label.to_string(), n.value.clone()));
        }
        ok.then_some(out)
    }
}

/// The `table` records, by type, for `fastc symbols`.
pub(crate) fn table_facts(tables: &HashMap<usize, TableRecord>) -> Vec<HTable> {
    let mut out: Vec<HTable> = tables.iter().map(|(&ty, t)| HTable { ty, database: t.database.clone(), table: t.table.clone(), key: t.key.clone() }).collect();
    out.sort_by_key(|t| t.ty);
    out
}
