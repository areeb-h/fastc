//! Names reached through an imported module (ADR 0041): `shapes.area(s)`,
//! `shapes.Shape`, `shapes.Circle(r: 1.0)` and `shapes.Dot`.

use super::*;

/// What `alias.name` must be where it is written, for the help when the
/// module exports no such name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    Type,
    Function,
    Constructor,
    Any,
}

/// A std variant that was renamed: its module and type, the old name, the
/// new one, the new form, an example and what changed besides the name.
struct Renamed {
    module: &'static str,
    ty: &'static str,
    old: &'static str,
    new: &'static str,
    form: &'static str,
    example: &'static str,
    note: &'static str,
}

/// Variants std renamed, so code written against the old name is told
/// the new one instead of only that the name is unknown.
const RENAMED_VARIANTS: [Renamed; 1] = [Renamed {
    module: "std.sql",
    ty: "SqlError",
    old: "Other",
    new: "Engine",
    form: "Engine(code: str, message: str)",
    example: "Engine(code: c, message: m)",
    note: "`code` is now the engine's own code as text (SQLite's number, PostgreSQL's SQLSTATE)",
}];

impl Checker<'_> {
    /// The error and help for `name` when it is a std variant's old name:
    /// of type `id` when that is known, else of any std type loaded here
    /// that has the new variant.
    pub(crate) fn renamed_variant(&self, name: &str, id: Option<usize>) -> Option<(String, String)> {
        let std_type = |id: usize, r: &Renamed| {
            let t = &self.types[id];
            t.name == r.ty
                && t.variants.iter().any(|v| v.name == r.new)
                && self.type_modules.get(id).is_some_and(|&m| self.std_modules.get(m).copied().unwrap_or(false))
        };
        let r = RENAMED_VARIANTS.iter().find(|r| r.old == name && match id {
            Some(id) => std_type(id, r),
            None => (0..self.types.len()).any(|id| std_type(id, r)),
        })?;
        let (module, ty, old, form, example, note) = (r.module, r.ty, r.old, r.form, r.example, r.note);
        Some((format!("`{old}` was renamed: {module}'s {ty} has `{form}`"), format!("write `{example}`; {note}")))
    }

    /// The type a name means here: a type in scope, or `module.Type`.
    pub(crate) fn type_id_of(&self, name: &str) -> Option<usize> {
        match name.split_once('.') {
            Some((alias, ty)) => self.modules.get(alias)?.types.get(ty).copied(),
            None => self.type_ids.get(name).copied(),
        }
    }

    /// The error for `module.Type` naming no exported type.
    pub(crate) fn qualified_type_error(&mut self, name: &str, span: Span) {
        let (alias, ty) = name.split_once('.').expect("a qualified name");
        if !self.modules.contains_key(alias) {
            self.err(span, format!("`{alias}` is not an imported module"), format!("import it first: `import {alias}`"));
            return;
        }
        let help = self.not_exported_help(alias, ty, Wanted::Type);
        self.err(span, format!("module `{alias}` has no exported type `{ty}`"), help);
    }

    /// `module.Ctor(…)`: a constructor of a type the module exports.
    pub(crate) fn qualified_construct(&mut self, cx: &mut FnCx, name: &str, name_span: Span, args: &[ast::Arg], span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let (alias, ctor) = name.split_once('.').expect("a qualified name");
        let found = self.modules.get(alias).map(|scope| scope.ctors.get(ctor).copied());
        match found {
            // `m.Dot(…)` is told to drop the parentheses as written, since
            // a bare `Dot` may not be in scope.
            Some(Some((id, tag))) if self.types[id].sum && self.types[id].variants[tag].fields.is_empty() => {
                for a in args {
                    self.expr(cx, &a.value, None);
                }
                self.err(span, format!("`{name}` has no fields"), format!("write `{name}` without parentheses"));
                (HExprKind::Int(0), Ty::Error)
            }
            Some(Some((id, tag))) => self.construct(cx, id, tag, args, span, expected),
            missing => {
                for a in args {
                    self.expr(cx, &a.value, None);
                }
                if missing.is_none() {
                    self.err(name_span, format!("`{alias}` is not an imported module"), format!("import it first: `import {alias}`"));
                } else {
                    let help = self.not_exported_help(alias, ctor, Wanted::Constructor);
                    self.err(name_span, format!("module `{alias}` has no exported constructor `{ctor}`"), help);
                }
                (HExprKind::Int(0), Ty::Error)
            }
        }
    }

    /// `module.x` used as a value: a variant without fields, like `shapes.Dot`.
    /// None when `alias` isn't an imported module (or is shadowed by a local).
    pub(crate) fn qualified_value(&mut self, cx: &FnCx, alias: &str, name: &str, span: Span, expected: Option<&Ty>) -> Option<(HExprKind, Ty)> {
        if self.lookup(cx, alias).is_some() {
            return None;
        }
        let scope = self.modules.get(alias)?;
        if let Some(&g) = scope.consts.get(name) {
            let v = self.const_expr(g);
            return Some((v.kind, v.ty));
        }
        let err = (HExprKind::Int(0), Ty::Error);
        if let Some(&(id, tag)) = scope.ctors.get(name) {
            let var = &self.types[id].variants[tag];
            if self.types[id].sum && var.fields.is_empty() {
                let binding = self.expected_args(id, expected);
                return Some(match self.constructed_ty(id, name, &binding, span) {
                    Some((ty, _)) => (HExprKind::Variant { tag, fields: Vec::new() }, ty),
                    None => err,
                });
            }
            let example = var.fields.iter().map(|(n, _)| format!("{n}: …")).collect::<Vec<_>>().join(", ");
            self.err(span, format!("`{alias}.{name}` needs its fields"), format!("write `{alias}.{name}({example})`"));
            return Some(err);
        }
        if scope.fns.contains_key(name) {
            self.err(span, format!("`{alias}.{name}` can't be a function value yet"), format!("call it, or wrap it in a lambda: `x => {alias}.{name}(x)`"));
            return Some(err);
        }
        let help = self.not_exported_help(alias, name, Wanted::Any);
        self.err(span, format!("module `{alias}` exports no `{name}`"), help);
        Some(err)
    }

    /// Help for `alias.name` when the module doesn't export `name` as what
    /// is `wanted` there: why, or the nearest exported name of that kind.
    pub(crate) fn not_exported_help(&self, alias: &str, name: &str, wanted: Wanted) -> String {
        let Some(scope) = self.modules.get(alias) else { return String::new() };
        if scope.private.iter().any(|p| p == name) {
            return format!("`{name}` is in {} but isn't exported: write `export` before it in {}", scope.path, scope.file);
        }
        // C's `log` is the natural logarithm, and so is std.math's `ln`
        // (ADR 0115); the nearest name, `log2`, would be wrong.
        if scope.path == "std.math" && name == "log" {
            return format!("the natural logarithm is `{alias}.ln`; `{alias}.log2` and `{alias}.log10` take bases 2 and 10");
        }
        if wanted == Wanted::Type {
            if scope.fns.contains_key(name) {
                return format!("`{alias}.{name}` is a function, not a type");
            }
            if let Some(&(id, _)) = scope.ctors.get(name) {
                return format!("`{alias}.{name}` is a case of `{}`; use that type", self.type_names[id]);
            }
        }
        let names: Vec<&str> = match wanted {
            Wanted::Type => scope.types.keys().map(|s| s.as_str()).collect(),
            Wanted::Function => scope.fns.keys().map(|s| s.as_str()).collect(),
            Wanted::Constructor => scope.ctors.keys().map(|s| s.as_str()).collect(),
            Wanted::Any => scope.fns.keys().chain(scope.types.keys()).chain(scope.ctors.keys()).chain(scope.consts.keys()).map(|s| s.as_str()).collect(),
        };
        near_match(name, names).map(|m| format!("did you mean `{alias}.{m}`?")).unwrap_or_default()
    }

    /// Help for a constructor that isn't in scope but an imported module exports.
    pub(crate) fn ctor_elsewhere_help(&self, name: &str) -> Option<String> {
        let mut found: Vec<(&String, &ModuleScope)> = self.modules.iter().filter(|(_, s)| s.ctors.contains_key(name)).collect();
        found.sort_by_key(|(alias, _)| alias.as_str());
        let (alias, scope) = found.first()?;
        let (id, _) = scope.ctors[name];
        let ty = &self.types[id].name;
        Some(format!("write `{alias}.{name}(…)`, or import its type: `import {}.{{{ty}}}`", scope.path))
    }
}
