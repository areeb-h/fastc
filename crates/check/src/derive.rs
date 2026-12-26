//! The conversions ADR 0056 has the compiler write: std.json's `encode[T]`,
//! `json_text[T]` and `from_node[T]` for each data type they're used with. Each copy is
//! straight-line code over the type's parts, calling the copies for those
//! parts and std.json's pieces for arrays, optionals, maps and scalars.
use crate::builtins::Known;
use crate::generic::{subst, Instances, Target};
use crate::hir::*;
use std::collections::HashMap;

mod generate;
mod options;

/// What writing the conversions needs from the checker.
pub(crate) struct Derive {
    /// std's known functions (ADR 0062 section 4).
    pub fns: HashMap<Known, usize>,
    /// Each module's own, where several engines declare one (`from_row`).
    pub by_module: HashMap<(Known, usize), usize>,
    /// The module of each of those.
    pub module_of: HashMap<usize, usize>,
    /// Each of those functions' result type and errors.
    pub sigs: HashMap<usize, (Ty, Option<Vec<Ty>>)>,
    pub types: Vec<HType>,
    /// A field's default, as a function: (type, variant, field).
    pub defaults: HashMap<(usize, usize, usize), usize>,
    /// Which default functions are generic, called as a copy.
    pub generic_defaults: Vec<usize>,
    /// The number of declared functions: copies are numbered after them.
    pub base: usize,
    /// Types' `json(…)` clauses (ADR 0060).
    pub shapes: HashMap<usize, crate::json_options::JsonShape>,
    /// Record fields nothing in the program reads (ADR 0079), known once
    /// every copy is built: the direct path checks them without building
    /// them. Empty until then.
    pub unread: std::cell::RefCell<std::collections::HashSet<(usize, usize)>>,
}

impl crate::Checker<'_> {
    /// A call to a function that fails only for a float it can't write,
    /// std.json's `encode` and `encode_only` and std.http's `json`: with a type holding no
    /// float it can't fail, so it is called without `?`. It still fails as
    /// a copy, so the call handles that with a panic that never happens.
    pub(crate) fn only_floats_fail(&self, idx: usize, binding: &[Option<Ty>], kind: HExprKind, ty: Ty) -> (HExprKind, Ty) {
        let Ty::Fail(ok, _) = &ty else { return (kind, ty) };
        let writes = [Known::Encode, Known::EncodeOnly, Known::Json, Known::EncodeFor, Known::EncodeOnlyFor, Known::JsonFor].iter().any(|&k| self.is_known(idx, k));
        if !writes || binding.first().cloned().flatten().is_none_or(|t| self.holds_float(&t)) {
            return (kind, ty);
        }
        let never = HStmt { kind: HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Panic, vec![HExpr { kind: HExprKind::Str("a value without a float failed to encode".into()), ty: Ty::Str }]), ty: Ty::Unit }), line: 0 };
        let call = HExpr { kind, ty: ty.clone() };
        (HExprKind::Catch { value: Box::new(call), bind: None, handler: Box::new(HHandler::Jump(Box::new(never))) }, (**ok).clone())
    }

    /// What writing std.json's conversions needs, when it's imported.
    pub(crate) fn derive(&self) -> Option<Derive> {
        if self.known(Known::FromNode).is_none() && self.known(Known::FromRow).is_none() && self.known(Known::Generate).is_none() {
            return None;
        }
        let fns = self.known_idx.clone();
        let by_module = self.known_in.clone();
        let module_of = by_module.iter().map(|(&(_, m), &i)| (i, m)).collect();
        let sigs = fns.values().chain(by_module.values()).map(|&i| (i, (self.sigs[i].ret.clone(), self.sigs[i].errs.clone()))).collect();
        let generic_defaults = self.field_defaults.values().copied().filter(|&d| !self.sigs[d].generics.is_empty()).collect();
        Some(Derive { fns, by_module, module_of, sigs, types: self.types.clone(), defaults: self.field_defaults.clone(), generic_defaults, base: self.sigs.len(), shapes: self.json_shapes.clone(), unread: Default::default() })
    }
}

impl Derive {
    /// The body of `template`'s copy for `args`, if the compiler writes it.
    pub(crate) fn body(&self, template: usize, args: &[Ty], f: &mut HFn, instances: &mut Instances) -> Option<HBlock> {
        let t = args.first()?;
        if Some(&template) == self.fns.get(&Known::Generate) {
            let mut w = Writer { d: self, locals: &mut f.locals, instances, viewer: None, module: None };
            let value = w.generate(t);
            return Some(HBlock { stmts: vec![HStmt { kind: HStmtKind::Return(Some(value)), line: f.line }], end_line: f.line });
        }
        let param = HExpr { kind: HExprKind::Local(*f.params.first()?), ty: f.locals[f.params[0]].ty.clone() };
        let only = f.params.get(1).map(|&id| HExpr { kind: HExprKind::Local(id), ty: Ty::Array(Box::new(Ty::Str)) });
        // Several engines declare `from_row`: the copy decodes with its
        // own module's column functions.
        let module = self.module_of.get(&template).copied();
        let is = |k: Known| Some(&template) == self.fns.get(&k) || module.and_then(|m| self.by_module.get(&(k, m))) == Some(&template);
        // The copies taking a viewer have it last.
        let viewer = (is(Known::EncodeFor) || is(Known::EncodeOnlyFor) || is(Known::JsonKeysFor) || is(Known::RefusedKeys)).then(|| {
            let &id = f.params.last().expect("a viewer");
            HExpr { kind: HExprKind::Local(id), ty: f.locals[id].ty.clone() }
        });
        let mut w = Writer { d: self, locals: &mut f.locals, instances, viewer, module };
        if is(Known::ReadValue) || is(Known::ReadSkip) {
            let p = |i: usize| HExpr { kind: HExprKind::Local(f.params[i]), ty: [Ty::Str, Ty::Int, Ty::Int][i].clone() };
            let stmts = if is(Known::ReadValue) { w.direct(t, p(0), p(1), p(2), f.line) } else { w.skip(t, p(0), p(1), p(2), f.line) };
            return Some(HBlock { stmts, end_line: f.line });
        }
        let value = if is(Known::FromRow) {
            w.row_value(t, param)
        } else if is(Known::Shape) {
            w.shape(t, param)
        } else if is(Known::Encode) || is(Known::EncodeFor) {
            w.encode(t, param)
        } else if is(Known::JsonText) {
            if *t == Ty::Str { param } else { w.helper(Known::Encode, vec![param], vec![t.clone()]) }
        } else if is(Known::FromNode) {
            w.decode(t, param)
        } else if is(Known::EncodeOnly) || is(Known::EncodeOnlyFor) {
            w.encode_only(t, param, only?)
        } else if is(Known::JsonKeysFor) {
            w.keys_for(t)
        } else if is(Known::RefusedKeys) {
            w.refused(t)
        } else if is(Known::OptionFields) {
            w.option_fields(t)
        } else if is(Known::OptionHelp) {
            w.option_help(t)
        } else if is(Known::JsonKeys) {
            let keys = w.keys(t).iter().map(|k| text(k)).collect();
            HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(Ty::Str)) }
        } else {
            return None;
        };
        Some(HBlock { stmts: vec![HStmt { kind: HStmtKind::Return(Some(value)), line: f.line }], end_line: f.line })
    }
}

struct Writer<'a> {
    d: &'a Derive,
    locals: &'a mut Vec<Local>,
    instances: &'a mut Instances,
    /// The viewer fields' rules are asked about (ADR 0061 section 4).
    /// Without one, a field with a rule is left out.
    viewer: Option<HExpr>,
    /// The module of the function being written: its own known
    /// functions come first.
    module: Option<usize>,
}

impl Derive {
    /// Whether `t` is or holds a type whose fields have rules.
    fn holds_rules(&self, t: &Ty, seen: &mut Vec<usize>) -> bool {
        match t {
            Ty::Array(x) | Ty::Opt(x) | Ty::Map(_, x) => self.holds_rules(x, seen),
            Ty::Tuple(ts) => ts.iter().any(|x| self.holds_rules(x, seen)),
            Ty::Record(r) | Ty::Sum(r) => {
                if seen.contains(&r.id) {
                    return false;
                }
                seen.push(r.id);
                if self.shapes.get(&r.id).is_some_and(|s| s.visible.iter().flatten().any(Option::is_some)) {
                    return true;
                }
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                self.types[r.id].variants.iter().flat_map(|v| &v.fields).any(|(_, ft)| self.holds_rules(&subst(ft, &binding), seen))
            }
            _ => false,
        }
    }
}

impl Writer<'_> {
    /// `value` as JSON text.
    fn encode(&mut self, t: &Ty, value: HExpr) -> HExpr {
        match t {
            t if self.shown(t) => self.helper(Known::UuidJson, vec![value], vec![]),
            // A decimal's text is a JSON number with exactly its digits (ADR 0086).
            Ty::Int | Ty::Fixed(_) | Ty::Bool | Ty::Decimal(_) => HExpr { kind: HExprKind::Interp(vec![HPiece::Hole(value, None)]), ty: Ty::Str },
            Ty::Float => self.helper(Known::FloatJson, vec![value], vec![]),
            Ty::Str => self.helper(Known::Quote, vec![value], vec![]),
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => self.helper(Known::BytesJson, vec![value], vec![]),
            Ty::Array(x) => self.container((Known::ArrayJson, Known::ArrayJsonFor), value, x),
            Ty::Opt(x) => self.container((Known::OptionalJson, Known::OptionalJsonFor), value, x),
            Ty::Map(_, x) => self.container((Known::MapJson, Known::MapJsonFor), value, x),
            Ty::Tuple(ts) => {
                let items = ts.iter().enumerate().map(|(i, ti)| self.part(ti, field(&value, i, ti))).collect();
                self.helper(Known::ItemsJson, vec![HExpr { kind: HExprKind::Array(items), ty: Ty::Array(Box::new(Ty::Str)) }], vec![])
            }
            Ty::Record(r) => {
                let values = self.fields(r, 0).iter().enumerate().map(|(i, (_, ft))| (field(&value, i, ft), ft.clone())).collect();
                let members = self.keyed(r, 0, values, &value);
                let omits = self.omits(r, &members);
                self.members(members, omits)
            }
            Ty::Sum(r) => {
                let arms = (0..self.d.types[r.id].variants.len()).map(|tag| {
                    let name = self.d.types[r.id].variants[tag].name.clone();
                    let fields = self.fields(r, tag);
                    if fields.is_empty() {
                        return arm(HPat::Variant { tag, fields: vec![] }, text(&format!("\"{name}\"")));
                    }
                    let bound: Vec<(usize, LocalId)> = fields.iter().enumerate().map(|(i, (n, ft))| (i, self.local(n, ft))).collect();
                    let values = fields.iter().zip(&bound).map(|((_, ft), (_, id))| (local(*id, ft), ft.clone())).collect();
                    let mut members = vec![("type".to_string(), Member::Always(text(&format!("\"{name}\""))))];
                    members.extend(self.keyed(r, tag, values, &value));
                    let pat = HPat::Variant { tag, fields: bound.iter().map(|&(i, id)| (i, HPat::Bind(id))).collect() };
                    let omits = self.omits(r, &members);
                    arm(pat, self.members(members, omits))
                }).collect();
                HExpr { kind: HExprKind::Match { scrut: Box::new(value), arms }, ty: Ty::Str }
            }
            _ => text("null"),
        }
    }

    /// `value` with only the members `only` names, each written when
    /// `wanted`: a record's, or each item's of an array or optional.
    fn encode_only(&mut self, t: &Ty, value: HExpr, only: HExpr) -> HExpr {
        match t {
            t if self.shown(t) => self.part(t, value),
            Ty::Record(r) => {
                let values = self.fields(r, 0).iter().enumerate().map(|(i, (_, ft))| (field(&value, i, ft), ft.clone())).collect();
                let some_str = Ty::Opt(Box::new(Ty::Str));
                let members = self.keyed(r, 0, values, &value).into_iter().map(|(key, m)| {
                    let v = match m {
                        Member::Always(v) => HExpr { kind: HExprKind::Some(Box::new(v)), ty: some_str.clone() },
                        Member::Maybe(v) => v,
                    };
                    let wanted = self.helper(Known::Wanted, vec![only.clone(), text(&key)], vec![]);
                    let none = HExpr { kind: HExprKind::None, ty: some_str.clone() };
                    (key, Member::Maybe(HExpr { kind: HExprKind::IfElse(Box::new(wanted), Box::new(v), Box::new(none)), ty: some_str.clone() }))
                }).collect();
                self.members(members, true)
            }
            Ty::Array(x) if **x != Ty::Fixed(Fixed::Byte) => self.container_only((Known::ArrayOnlyJson, Known::ArrayOnlyJsonFor), value, only, x),
            Ty::Opt(x) => self.container_only((Known::OptionalOnlyJson, Known::OptionalOnlyJsonFor), value, only, x),
            _ => self.part(t, value),
        }
    }

    /// The keys `encode_only` can choose from for `t`.
    fn keys(&self, t: &Ty) -> Vec<String> {
        match t {
            t if self.shown(t) => Vec::new(),
            Ty::Record(r) => match self.d.shapes.get(&r.id) {
                Some(s) => s.keys[0].iter().flatten().cloned().collect(),
                None => self.fields(r, 0).into_iter().map(|(n, _)| n).collect(),
            },
            Ty::Array(x) | Ty::Opt(x) if **x != Ty::Fixed(Fixed::Byte) => self.keys(x),
            _ => Vec::new(),
        }
    }

    /// The keys the viewer can name in `t`: those without a rule, with a
    /// rule taking the value (shown for some values), or with a rule
    /// taking the viewer alone that lets it see the field.
    fn keys_for(&mut self, t: &Ty) -> HExpr {
        let strs = Ty::Array(Box::new(Ty::Str));
        match t {
            t if self.shown(t) => HExpr { kind: HExprKind::Array(Vec::new()), ty: strs },
            Ty::Record(r) => {
                let shape = self.d.shapes.get(&r.id).cloned();
                let pair = Ty::Tuple(vec![Ty::Str, Ty::Bool]);
                let keys = self.keys(t).into_iter().map(|key| {
                    let rule = shape.as_ref().and_then(|s| s.keys[0].iter().position(|k| k.as_deref() == Some(key.as_str())).and_then(|i| s.visible[0][i].clone()));
                    let shown = match (rule, &self.viewer) {
                        (Some(rule), Some(v)) if !rule.with_value => HExpr { kind: HExprKind::Call(rule.func, vec![v.clone()]), ty: Ty::Bool },
                        _ => HExpr { kind: HExprKind::Bool(true), ty: Ty::Bool },
                    };
                    HExpr { kind: HExprKind::Tuple(vec![text(&key), shown]), ty: pair.clone() }
                }).collect();
                self.helper(Known::ShownKeys, vec![HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(pair)) }], vec![])
            }
            Ty::Array(x) | Ty::Opt(x) if **x != Ty::Fixed(Fixed::Byte) => self.keys_for(x),
            _ => HExpr { kind: HExprKind::Array(Vec::new()), ty: strs },
        }
    }

    /// The keys of `t`'s fields whose `writable:` rules refuse the viewer
    /// (ADR 0061 section 5): a body's own fields, not those of its parts.
    fn refused(&mut self, t: &Ty) -> HExpr {
        let pair = Ty::Tuple(vec![Ty::Str, Ty::Bool]);
        let mut keys = Vec::new();
        if let (Ty::Record(r) | Ty::Sum(r), Some(viewer)) = (t, &self.viewer) {
            if let Some(shape) = self.d.shapes.get(&r.id) {
                for (rules, names) in shape.writable.iter().zip(&shape.keys) {
                    for (rule, key) in rules.iter().zip(names) {
                        if let (Some(rule), Some(key)) = (rule, key) {
                            let allowed = HExpr { kind: HExprKind::Call(rule.func, vec![viewer.clone()]), ty: Ty::Bool };
                            let refused = HExpr { kind: HExprKind::Not(Box::new(allowed)), ty: Ty::Bool };
                            keys.push(HExpr { kind: HExprKind::Tuple(vec![text(key), refused]), ty: pair.clone() });
                        }
                    }
                }
            }
        }
        self.helper(Known::ShownKeys, vec![HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(pair)) }], vec![])
    }

    /// The viewer, when parts of `t` have rules for it to be asked.
    fn viewer_for(&self, t: &Ty) -> Option<HExpr> {
        self.viewer.clone().filter(|_| self.d.holds_rules(t, &mut Vec::new()))
    }

    /// The JSON text of a part of type `t`: its own copy of `encode`, or
    /// of `encode_for` when it holds rules.
    fn part(&mut self, t: &Ty, value: HExpr) -> HExpr {
        match self.viewer_for(t) {
            Some(v) => {
                let vt = v.ty.clone();
                self.helper(Known::EncodeFor, vec![value, v], vec![t.clone(), vt])
            }
            None => self.helper(Known::Encode, vec![value], vec![t.clone()]),
        }
    }

    /// std.json's piece `name` for a container of `x`, or its `_for`
    /// version taking the viewer when `x` holds rules.
    /// `(plain, with_viewer)`: std.json's writer of a container of `x`,
    /// and its copy taking a viewer.
    fn container(&mut self, (plain, with_viewer): (Known, Known), value: HExpr, x: &Ty) -> HExpr {
        match self.viewer_for(x) {
            Some(v) => {
                let vt = v.ty.clone();
                self.helper(with_viewer, vec![value, v], vec![x.clone(), vt])
            }
            None => self.helper(plain, vec![value], vec![x.clone()]),
        }
    }

    fn container_only(&mut self, (plain, with_viewer): (Known, Known), value: HExpr, only: HExpr, x: &Ty) -> HExpr {
        match self.viewer_for(x) {
            Some(v) => {
                let vt = v.ty.clone();
                self.helper(with_viewer, vec![value, only, v], vec![x.clone(), vt])
            }
            None => self.helper(plain, vec![value, only], vec![x.clone()]),
        }
    }

    /// Variant `tag`'s values under their keys, skipped fields left out:
    /// with `omit_none`, an optional field is a member only when it holds
    /// a value.
    /// A field with a rule is a member only when the rule lets the viewer
    /// see it, asked of the viewer and, when it takes it, `whole`; without
    /// a viewer it's left out.
    fn keyed(&mut self, r: &TyRef, tag: usize, values: Vec<(HExpr, Ty)>, whole: &HExpr) -> Vec<(String, Member)> {
        let fields = self.fields(r, tag);
        let shape = self.d.shapes.get(&r.id).cloned();
        let mut out = Vec::new();
        for (i, ((name, _), (v, ft))) in fields.iter().zip(values).enumerate() {
            let key = match &shape {
                Some(s) => match &s.keys[tag][i] {
                    Some(k) => k.clone(),
                    None => continue,
                },
                None => name.clone(),
            };
            let member = match &ft {
                Ty::Opt(inner) if shape.as_ref().is_some_and(|s| s.omit_none) => Member::Maybe(self.container((Known::PresentJson, Known::PresentJsonFor), v, inner)),
                _ => Member::Always(self.part(&ft, v)),
            };
            let rule = shape.as_ref().and_then(|s| s.visible.get(tag)).and_then(|fs| fs[i].clone());
            let member = match (rule, self.viewer.clone()) {
                (None, _) => member,
                (Some(_), None) => continue,
                (Some(rule), Some(viewer)) => {
                    let args = if rule.with_value { vec![viewer, whole.clone()] } else { vec![viewer] };
                    let shown = HExpr { kind: HExprKind::Call(rule.func, args), ty: Ty::Bool };
                    let some_str = Ty::Opt(Box::new(Ty::Str));
                    let v = match member {
                        Member::Always(v) => HExpr { kind: HExprKind::Some(Box::new(v)), ty: some_str.clone() },
                        Member::Maybe(v) => v,
                    };
                    let hidden = HExpr { kind: HExprKind::None, ty: some_str.clone() };
                    Member::Maybe(HExpr { kind: HExprKind::IfElse(Box::new(shown), Box::new(v), Box::new(hidden)), ty: some_str })
                }
            };
            out.push((key, member));
        }
        out
    }

    /// Whether `members` are written leaving out the empty ones: with
    /// `omit_none`, or when a rule may hide one.
    fn omits(&self, r: &TyRef, members: &[(String, Member)]) -> bool {
        self.d.shapes.get(&r.id).is_some_and(|s| s.omit_none) || members.iter().any(|(_, m)| matches!(m, Member::Maybe(_)))
    }

    /// An object of `members`. With `omit_none`, each is a `str?`, and the
    /// empty ones are left out.
    fn members(&mut self, members: Vec<(String, Member)>, omit_none: bool) -> HExpr {
        // Every member is always written: one string built in one buffer,
        // its keys quoted here rather than on every call.
        if !omit_none {
            let mut pieces = Vec::new();
            let mut lit = String::from("{");
            for (i, (n, m)) in members.into_iter().enumerate() {
                let (Member::Always(v) | Member::Maybe(v)) = m;
                if i > 0 {
                    lit.push(',');
                }
                lit.push_str(&json_quote(&n));
                lit.push(':');
                pieces.push(HPiece::Lit(std::mem::take(&mut lit)));
                pieces.push(HPiece::Hole(v, None));
            }
            lit.push('}');
            pieces.push(HPiece::Lit(lit));
            return HExpr { kind: HExprKind::Interp(pieces), ty: Ty::Str };
        }
        let value_ty = if omit_none { Ty::Opt(Box::new(Ty::Str)) } else { Ty::Str };
        let pair = Ty::Tuple(vec![Ty::Str, value_ty.clone()]);
        let items = members.into_iter().map(|(n, m)| {
            let v = match (m, omit_none) {
                (Member::Always(v), true) => HExpr { kind: HExprKind::Some(Box::new(v)), ty: value_ty.clone() },
                (Member::Always(v) | Member::Maybe(v), _) => v,
            };
            HExpr { kind: HExprKind::Tuple(vec![text(&n), v]), ty: pair.clone() }
        }).collect();
        let members = if omit_none { Known::PresentMembersJson } else { Known::MembersJson };
        self.helper(members, vec![HExpr { kind: HExprKind::Array(items), ty: Ty::Array(Box::new(pair)) }], vec![])
    }

    /// The `t` that parsed value `node` holds.
    fn decode(&mut self, t: &Ty, node: HExpr) -> HExpr {
        let ty = t.clone();
        match t {
            Ty::Int => self.helper(Known::NodeInt, vec![node], vec![]),
            Ty::Fixed(f) => self.helper(crate::builtins::node_fixed(*f), vec![node], vec![]),
            Ty::Float => self.helper(Known::NodeFloat, vec![node], vec![]),
            Ty::Decimal(d) => {
                // Read from the number's text, never through a float.
                let digits = self.helper(Known::NodeDecimal, vec![node.clone()], vec![]);
                self.helper(Known::NodeExact, vec![read_decimal(digits, t), node, int(d.digits as usize), int(d.scale as usize)], vec![ty])
            }
            Ty::Bool => self.helper(Known::NodeBool, vec![node], vec![]),
            Ty::Str => self.helper(Known::NodeStr, vec![node], vec![]),
            t if self.shown(t) => {
                // A string, refused unless it is canonical text, with the
                // reason at its node.
                let s = self.helper(Known::NodeStr, vec![node.clone()], vec![]);
                let id = self.local("text", &Ty::Str);
                let value = self.helper(Known::UuidJsonValue, vec![local(id, &Ty::Str)], vec![]);
                let reason = self.helper(Known::UuidJsonRefusal, vec![local(id, &Ty::Str)], vec![]);
                let checked = self.helper(Known::NodeChecked, vec![value, reason, node], vec![ty]);
                inline(id, s, checked)
            }
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => self.helper(Known::NodeBytes, vec![node], vec![]),
            Ty::Array(x) => self.helper(Known::NodeArray, vec![node], vec![(**x).clone()]),
            Ty::Opt(x) => self.helper(Known::NodeOptional, vec![node], vec![(**x).clone()]),
            Ty::Map(_, x) => self.helper(Known::NodeMap, vec![node], vec![(**x).clone()]),
            Ty::Tuple(ts) => {
                let items = self.helper(Known::NodeItems, vec![node, int(ts.len())], vec![]);
                let id = self.local("items", &items.ty);
                let parts = ts.iter().enumerate().map(|(i, ti)| {
                    let at = HExpr { kind: HExprKind::Index { arr: Box::new(local(id, &items.ty)), index: Box::new(int(i)), from_end: false }, ty: node_ty(&items.ty) };
                    self.read(ti, at)
                }).collect();
                inline(id, items, HExpr { kind: HExprKind::Tuple(parts), ty })
            }
            Ty::Record(r) => {
                let (id, fields) = self.object(&node, r, 0);
                let values = self.field_values(r, 0, id, &fields.ty, &node);
                let value = inline(id, fields, HExpr { kind: HExprKind::Record { spread: None, fields: values }, ty: ty.clone() });
                let Some((check, gives)) = self.d.shapes.get(&r.id).and_then(|s| Some((s.check?, s.check_gives.clone()?))) else { return value };
                let v = self.local("checked", &ty);
                let known = if gives == Ty::Opt(Box::new(Ty::Str)) { Known::NodeChecked } else { Known::NodeRefused };
                let reason = HExpr { kind: HExprKind::Call(check, vec![local(v, &ty)]), ty: gives };
                let checked = self.helper(known, vec![local(v, &ty), reason, node], vec![ty.clone()]);
                inline(v, value, checked)
            }
            Ty::Sum(r) => {
                let tag = self.helper(Known::NodeTag, vec![node.clone()], vec![]);
                let tag_id = self.local("tag", &Ty::Str);
                let mut arms: Vec<HArm> = (0..self.d.types[r.id].variants.len()).map(|v| {
                    let name = self.d.types[r.id].variants[v].name.clone();
                    let value = if self.fields(r, v).is_empty() {
                        HExpr { kind: HExprKind::Variant { tag: v, fields: vec![] }, ty: ty.clone() }
                    } else {
                        let (id, fields) = self.object(&node, r, v);
                        let values = self.field_values(r, v, id, &fields.ty, &node);
                        inline(id, fields, HExpr { kind: HExprKind::Variant { tag: v, fields: values }, ty: ty.clone() })
                    };
                    arm(HPat::Str(name), value)
                }).collect();
                let unknown = self.helper(Known::NodeVariant, vec![node, local(tag_id, &Ty::Str)], vec![ty.clone()]);
                arms.push(arm(HPat::Wild, unknown));
                inline(tag_id, tag, HExpr { kind: HExprKind::Match { scrut: Box::new(local(tag_id, &Ty::Str)), arms }, ty })
            }
            _ => self.helper(Known::NodeVariant, vec![node, text("")], vec![ty]),
        }
    }

    /// `read_value`'s body for `t` (std.json `decode`'s direct path): the
    /// `T` at `at` in `s` and the offset after it, or `Miss` for the
    /// general path to decide. A record gets its own single-pass reader;
    /// arrays, optionals and scalars use std.json's generic readers; any
    /// other type is parsed as a tree and read from it.
    fn direct(&mut self, t: &Ty, s: HExpr, at: HExpr, depth: HExpr, line: usize) -> Vec<HStmt> {
        let stmt = |kind| HStmt { kind, line };
        let args = vec![s.clone(), at.clone(), depth.clone()];
        let read = match t {
            Ty::Int => self.helper(Known::ReadInt, args, vec![]),
            Ty::Float => self.helper(Known::ReadFloat, args, vec![]),
            Ty::Decimal(_) => {
                let digits = self.helper(Known::ReadDecimal, args, vec![]);
                let pair_ty = digits.ty.clone();
                let id = self.local("digits", &pair_ty);
                let part = |i: usize, t: &Ty| field(&local(id, &pair_ty), i, t);
                let kept = self.helper(Known::ReadExact, vec![read_decimal(part(0, &Ty::Str), t), at.clone(), part(1, &Ty::Int)], vec![t.clone()]);
                inline(id, digits, kept)
            }
            Ty::Bool => self.helper(Known::ReadBool, args, vec![]),
            Ty::Str => self.helper(Known::ReadStr, args, vec![]),
            Ty::Array(x) if **x != Ty::Fixed(Fixed::Byte) => self.helper(Known::ReadArray, args, vec![(**x).clone()]),
            Ty::Opt(x) => self.helper(Known::ReadOptional, args, vec![(**x).clone()]),
            t if self.shown(t) => self.helper(Known::ReadTree, args, vec![t.clone()]),
            Ty::Record(r) if self.fields(r, 0).len() <= 62 => return self.direct_record(t, r, s, at, depth, line),
            _ => self.helper(Known::ReadTree, args, vec![t.clone()]),
        };
        vec![stmt(HStmtKind::Return(Some(read)))]
    }

    /// A record read in one pass: each key compared in place with the
    /// fields' keys, its value read by that field's reader, each field
    /// seen at most once. An unknown key, a missing field or a failed
    /// `check` is a `Miss`, so the general path reports it.
    fn direct_record(&mut self, t: &Ty, r: &TyRef, s: HExpr, at: HExpr, depth: HExpr, line: usize) -> Vec<HStmt> {
        let stmt = |kind| HStmt { kind, line };
        let block = |stmts| HBlock { stmts, end_line: line };
        let int_ty = Ty::Int;
        let l = |id: LocalId, ty: &Ty| local(id, ty);
        let shape = self.d.shapes.get(&r.id).cloned();
        let fields = self.fields(r, 0);
        let mut out = Vec::new();
        let i = self.local_mut("i", &int_ty);
        let open = self.helper(Known::ReadOpen, vec![s.clone(), at.clone(), depth.clone()], vec![]);
        out.push(stmt(HStmtKind::Let { local: i, value: open }));
        let seen = self.local_mut("seen", &int_ty);
        out.push(stmt(HStmtKind::Let { local: seen, value: int(0) }));
        // Each read field's value so far: `T?`, or the field's own type
        // when it is optional already.
        let slots: Vec<(Option<String>, Ty, Option<LocalId>)> = fields.iter().enumerate().map(|(k, (name, ft))| {
            let key = match &shape {
                Some(sh) => sh.keys[0][k].clone(),
                None => Some(name.clone()),
            };
            let slot_ty = if matches!(ft, Ty::Opt(_)) { ft.clone() } else { Ty::Opt(Box::new(ft.clone())) };
            (key, slot_ty, None)
        }).collect();
        let mut slots: Vec<(Option<String>, Ty, Option<LocalId>)> = slots;
        for (k, slot) in slots.iter_mut().enumerate() {
            if slot.0.is_some() {
                let id = self.local_mut(&format!("f{k}"), &slot.1);
                out.push(stmt(HStmtKind::Let { local: id, value: HExpr { kind: HExprKind::None, ty: slot.1.clone() } }));
                slot.2 = Some(id);
            }
        }
        // One member: its key, then the matching field's value.
        let key_ty = Ty::Tuple(vec![int_ty.clone(), int_ty.clone(), int_ty.clone()]);
        let key = self.local("key", &key_ty);
        let mut body = vec![stmt(HStmtKind::Let { local: key, value: self.helper(Known::ReadKey, vec![s.clone(), l(i, &int_ty)], vec![]) })];
        let part = |n: usize| field(&local(key, &key_ty), n, &Ty::Int);
        let unknown = self.helper(Known::ReadMiss, vec![part(2)], vec![]);
        let mut chain = vec![stmt(HStmtKind::Expr(unknown))];
        for (k, (name, ft)) in fields.iter().enumerate().rev() {
            let (Some(json_key), slot_ty, Some(slot)) = (&slots[k].0, &slots[k].1, slots[k].2) else { continue };
            let _ = name;
            let got_ty = Ty::Tuple(vec![ft.clone(), int_ty.clone()]);
            let got = self.local(&format!("got{k}"), &got_ty);
            let deeper = HExpr { kind: HExprKind::Arith(Arith::IntAdd, Box::new(depth.clone()), Box::new(int(1))), ty: Ty::Int };
            let mark = self.helper(Known::ReadSeen, vec![l(seen, &int_ty), int(k)], vec![]);
            let unread = self.d.unread.borrow().contains(&(r.id, k));
            let then = match zero(ft).filter(|_| unread) {
                // Nothing reads this field: its value is checked as it would
                // be read, and the field holds an empty value (ADR 0079).
                Some(empty) => {
                    let want = HExpr { kind: HExprKind::None, ty: Ty::Opt(Box::new(ft.clone())) };
                    let end = self.helper(Known::ReadSkip, vec![s.clone(), part(2), deeper, want], vec![ft.clone()]);
                    let stored = if matches!(ft, Ty::Opt(_)) { empty } else { HExpr { kind: HExprKind::Some(Box::new(empty)), ty: slot_ty.clone() } };
                    vec![
                        stmt(HStmtKind::Assign { local: seen, value: mark }),
                        stmt(HStmtKind::Assign { local: i, value: end }),
                        stmt(HStmtKind::Assign { local: slot, value: stored }),
                    ]
                }
                None => {
                    let value = self.helper(Known::ReadValue, vec![s.clone(), part(2), deeper], vec![ft.clone()]);
                    let read = field(&local(got, &got_ty), 0, ft);
                    let stored = if matches!(ft, Ty::Opt(_)) { read } else { HExpr { kind: HExprKind::Some(Box::new(read)), ty: slot_ty.clone() } };
                    vec![
                        stmt(HStmtKind::Assign { local: seen, value: mark }),
                        stmt(HStmtKind::Let { local: got, value }),
                        stmt(HStmtKind::Assign { local: slot, value: stored }),
                        stmt(HStmtKind::Assign { local: i, value: field(&local(got, &got_ty), 1, &Ty::Int) }),
                    ]
                }
            };
            let cond = key_is(s.clone(), part(0), part(1), json_key);
            chain = vec![stmt(HStmtKind::If { cond, then: block(then), els: Some(block(chain)) })];
        }
        body.extend(chain);
        let next_ty = Ty::Tuple(vec![Ty::Bool, int_ty.clone()]);
        let next = self.local("next", &next_ty);
        body.push(stmt(HStmtKind::Let { local: next, value: self.helper(Known::ReadNext, vec![s.clone(), l(i, &int_ty)], vec![]) }));
        body.push(stmt(HStmtKind::Assign { local: i, value: field(&local(next, &next_ty), 1, &Ty::Int) }));
        let more = field(&local(next, &next_ty), 0, &Ty::Bool);
        body.push(stmt(HStmtKind::If { cond: HExpr { kind: HExprKind::Not(Box::new(more)), ty: Ty::Bool }, then: block(vec![stmt(HStmtKind::Break)]), els: None }));
        let empty = self.helper(Known::ReadEmpty, vec![s.clone(), l(i, &int_ty)], vec![]);
        let past = HExpr { kind: HExprKind::Arith(Arith::IntAdd, Box::new(l(i, &int_ty)), Box::new(int(1))), ty: Ty::Int };
        out.push(stmt(HStmtKind::If {
            cond: empty,
            then: block(vec![stmt(HStmtKind::Assign { local: i, value: past })]),
            els: Some(block(vec![stmt(HStmtKind::While { cond: HExpr { kind: HExprKind::Bool(true), ty: Ty::Bool }, body: block(body) })])),
        }));
        // The record: a field not sent is its default, none when optional,
        // and otherwise the general path's error.
        let mut values = Vec::new();
        for (k, (_, ft)) in fields.iter().enumerate() {
            let value = match slots[k].2 {
                None => self.default(r, 0, k, ft).expect("a skipped field has a default"),
                Some(slot) if matches!(ft, Ty::Opt(_)) => l(slot, ft),
                Some(slot) => match self.default(r, 0, k, ft) {
                    Some(d) => HExpr { kind: HExprKind::Catch { value: Box::new(l(slot, &slots[k].1)), bind: None, handler: Box::new(HHandler::Value(d)) }, ty: ft.clone() },
                    None => self.helper(Known::ReadNeed, vec![l(slot, &slots[k].1), at.clone()], vec![ft.clone()]),
                },
            };
            values.push((k, value));
        }
        let rec = self.local("record", t);
        out.push(stmt(HStmtKind::Let { local: rec, value: HExpr { kind: HExprKind::Record { spread: None, fields: values }, ty: t.clone() } }));
        let mut result = l(rec, t);
        if let Some((check, gives)) = shape.as_ref().and_then(|sh| Some((sh.check?, sh.check_gives.clone()?))) {
            let known = if gives == Ty::Opt(Box::new(Ty::Str)) { Known::ReadChecked } else { Known::ReadRefused };
            let reason = HExpr { kind: HExprKind::Call(check, vec![l(rec, t)]), ty: gives };
            result = self.helper(known, vec![l(rec, t), reason, at.clone()], vec![t.clone()]);
        }
        out.push(stmt(HStmtKind::Return(Some(HExpr { kind: HExprKind::Tuple(vec![result, l(i, &int_ty)]), ty: Ty::Tuple(vec![t.clone(), int_ty]) }))));
        out
    }

    /// `read_skip`'s body for `t`: the offset after the `T` at `at`,
    /// checked as `read_value` reads it, without building it; `Miss`
    /// where `read_value` would miss. Types `read_value` reads as a tree,
    /// and records with a `check:`, are read and dropped.
    fn skip(&mut self, t: &Ty, s: HExpr, at: HExpr, depth: HExpr, line: usize) -> Vec<HStmt> {
        let stmt = |kind| HStmt { kind, line };
        let args = vec![s.clone(), at.clone(), depth.clone()];
        let want = |x: &Ty| HExpr { kind: HExprKind::None, ty: Ty::Opt(Box::new(x.clone())) };
        let end = |e: HExpr| field(&e, 1, &Ty::Int);
        let checked = |w: &Self, r: &TyRef| w.d.shapes.get(&r.id).is_some_and(|sh| sh.check.is_some());
        let value = match t {
            Ty::Int => end(self.helper(Known::ReadInt, args, vec![])),
            Ty::Float => end(self.helper(Known::ReadFloat, args, vec![])),
            Ty::Bool => end(self.helper(Known::ReadBool, args, vec![])),
            Ty::Str => self.helper(Known::SkipStr, args, vec![]),
            Ty::Opt(x) => self.helper(Known::SkipOptional, vec![s, at, depth, want(x)], vec![(**x).clone()]),
            Ty::Array(x) if **x != Ty::Fixed(Fixed::Byte) => self.helper(Known::SkipArray, vec![s, at, depth, want(x)], vec![(**x).clone()]),
            t if self.shown(t) => end(self.helper(Known::ReadValue, args, vec![t.clone()])),
            Ty::Record(r) if self.fields(r, 0).len() <= 62 && !checked(self, r) => return self.skip_record(r, s, at, depth, line),
            _ => end(self.helper(Known::ReadValue, args, vec![t.clone()])),
        };
        vec![stmt(HStmtKind::Return(Some(value)))]
    }

    /// A record checked in one pass as `direct_record` reads it: each key
    /// once, each field's value skipped, every required field sent, and
    /// the defaults of those not sent evaluated as reading would.
    fn skip_record(&mut self, r: &TyRef, s: HExpr, at: HExpr, depth: HExpr, line: usize) -> Vec<HStmt> {
        let stmt = |kind| HStmt { kind, line };
        let block = |stmts| HBlock { stmts, end_line: line };
        let int_ty = Ty::Int;
        let l = |id: LocalId| local(id, &Ty::Int);
        let shape = self.d.shapes.get(&r.id).cloned();
        let fields = self.fields(r, 0);
        let keys: Vec<Option<String>> = (0..fields.len()).map(|k| match &shape {
            Some(sh) => sh.keys[0][k].clone(),
            None => Some(fields[k].0.clone()),
        }).collect();
        let mut out = Vec::new();
        let i = self.local_mut("i", &int_ty);
        out.push(stmt(HStmtKind::Let { local: i, value: self.helper(Known::ReadOpen, vec![s.clone(), at.clone(), depth.clone()], vec![]) }));
        let seen = self.local_mut("seen", &int_ty);
        out.push(stmt(HStmtKind::Let { local: seen, value: int(0) }));
        let key_ty = Ty::Tuple(vec![int_ty.clone(), int_ty.clone(), int_ty.clone()]);
        let key = self.local("key", &key_ty);
        let mut body = vec![stmt(HStmtKind::Let { local: key, value: self.helper(Known::ReadKey, vec![s.clone(), l(i)], vec![]) })];
        let part = |n: usize| field(&local(key, &key_ty), n, &Ty::Int);
        let mut chain = vec![stmt(HStmtKind::Expr(self.helper(Known::ReadMiss, vec![part(2)], vec![])))];
        for (k, (_, ft)) in fields.iter().enumerate().rev() {
            let Some(json_key) = &keys[k] else { continue };
            let deeper = HExpr { kind: HExprKind::Arith(Arith::IntAdd, Box::new(depth.clone()), Box::new(int(1))), ty: Ty::Int };
            let want = HExpr { kind: HExprKind::None, ty: Ty::Opt(Box::new(ft.clone())) };
            let mark = self.helper(Known::ReadSeen, vec![l(seen), int(k)], vec![]);
            let end = self.helper(Known::ReadSkip, vec![s.clone(), part(2), deeper, want], vec![ft.clone()]);
            let then = vec![stmt(HStmtKind::Assign { local: seen, value: mark }), stmt(HStmtKind::Assign { local: i, value: end })];
            let cond = key_is(s.clone(), part(0), part(1), json_key);
            chain = vec![stmt(HStmtKind::If { cond, then: block(then), els: Some(block(chain)) })];
        }
        body.extend(chain);
        let next_ty = Ty::Tuple(vec![Ty::Bool, int_ty.clone()]);
        let next = self.local("next", &next_ty);
        body.push(stmt(HStmtKind::Let { local: next, value: self.helper(Known::ReadNext, vec![s.clone(), l(i)], vec![]) }));
        body.push(stmt(HStmtKind::Assign { local: i, value: field(&local(next, &next_ty), 1, &Ty::Int) }));
        let more = field(&local(next, &next_ty), 0, &Ty::Bool);
        body.push(stmt(HStmtKind::If { cond: HExpr { kind: HExprKind::Not(Box::new(more)), ty: Ty::Bool }, then: block(vec![stmt(HStmtKind::Break)]), els: None }));
        let empty = self.helper(Known::ReadEmpty, vec![s.clone(), l(i)], vec![]);
        let past = HExpr { kind: HExprKind::Arith(Arith::IntAdd, Box::new(l(i)), Box::new(int(1))), ty: Ty::Int };
        out.push(stmt(HStmtKind::If {
            cond: empty,
            then: block(vec![stmt(HStmtKind::Assign { local: i, value: past })]),
            els: Some(block(vec![stmt(HStmtKind::While { cond: HExpr { kind: HExprKind::Bool(true), ty: Ty::Bool }, body: block(body) })])),
        }));
        // Required fields: sent, or the general path reports the missing one.
        let mut mask: i64 = 0;
        for (k, (_, ft)) in fields.iter().enumerate() {
            if keys[k].is_some() && !matches!(ft, Ty::Opt(_)) && !self.d.defaults.contains_key(&(r.id, 0, k)) {
                mask |= 1 << k;
            }
        }
        if mask != 0 {
            out.push(stmt(HStmtKind::Expr(self.helper(Known::ReadAll, vec![l(seen), int(mask as usize), at.clone()], vec![]))));
        }
        // A default is evaluated when its field isn't sent, as reading does.
        for (k, (_, ft)) in fields.iter().enumerate() {
            if matches!(ft, Ty::Opt(_)) {
                continue;
            }
            let Some(d) = self.default(r, 0, k, ft) else { continue };
            let eval = stmt(HStmtKind::Expr(d));
            if keys[k].is_some() {
                let unseen = self.helper(Known::ReadUnseen, vec![l(seen), int(k)], vec![]);
                out.push(stmt(HStmtKind::If { cond: unseen, then: block(vec![eval]), els: None }));
            } else {
                out.push(eval);
            }
        }
        out.push(stmt(HStmtKind::Return(Some(l(i)))));
        out
    }

    /// A part of type `t` read from `node`: its own copy of `from_node`.
    fn read(&mut self, t: &Ty, node: HExpr) -> HExpr {
        self.helper(Known::FromNode, vec![node], vec![t.clone()])
    }

    /// The fields of the object `node`, bound to a new local. With
    /// `deny_unknown`, a key variant `tag` doesn't have is an error.
    fn object(&mut self, node: &HExpr, r: &TyRef, tag: usize) -> (LocalId, HExpr) {
        let fields = match self.d.shapes.get(&r.id).filter(|s| s.deny_unknown) {
            Some(s) => {
                let sum = self.d.types[r.id].sum;
                let keys = s.keys[tag].iter().flatten().map(|k| text(k)).chain(sum.then(|| text("type"))).collect();
                let allowed = HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(Ty::Str)) };
                self.helper(Known::NodeKnownFields, vec![node.clone(), allowed], vec![])
            }
            None => self.helper(Known::NodeFields, vec![node.clone()], vec![]),
        };
        (self.local("fields", &fields.ty), fields)
    }

    /// Each field of variant `tag` read from the object's `fields`: an
    /// optional one may be absent, and one with a default is that default
    /// when absent.
    fn field_values(&mut self, r: &TyRef, tag: usize, fields: LocalId, fields_ty: &Ty, node: &HExpr) -> Vec<(usize, HExpr)> {
        let shape = self.d.shapes.get(&r.id).cloned();
        self.fields(r, tag).into_iter().enumerate().map(|(i, (field_name, ft))| {
            let name = match &shape {
                Some(s) => match &s.keys[tag][i] {
                    Some(k) => k.clone(),
                    // A skipped field is its default, checked to exist.
                    None => return (i, self.default(r, tag, i, &ft).expect("a skipped field has a default")),
                },
                None => field_name,
            };
            let all = local(fields, fields_ty);
            let value = if matches!(ft, Ty::Opt(_)) {
                let found = self.helper(Known::NodeFieldOrNull, vec![all, text(&name), node.clone()], vec![]);
                self.read(&ft, found)
            } else {
                let found = self.helper(Known::NodeField, vec![all.clone(), text(&name), node.clone()], vec![]);
                let read = self.read(&ft, found);
                match self.default(r, tag, i, &ft) {
                    Some(d) => {
                        let has = self.helper(Known::NodeHas, vec![all, text(&name)], vec![]);
                        HExpr { kind: HExprKind::IfElse(Box::new(has), Box::new(read), Box::new(d)), ty: ft.clone() }
                    }
                    None => read,
                }
            };
            (i, value)
        }).collect()
    }

    fn default(&mut self, r: &TyRef, tag: usize, fi: usize, ty: &Ty) -> Option<HExpr> {
        let &d = self.d.defaults.get(&(r.id, tag, fi))?;
        let target = if self.d.generic_defaults.contains(&d) { self.instances.id(self.d.base, Target::Fn(d), r.args.clone()) } else { d };
        Some(HExpr { kind: HExprKind::Call(target, vec![]), ty: ty.clone() })
    }

    /// Whether a statement's result fits a `t` (ADR 0083 section 6),
    /// checked once per statement: a record's field names, each followed
    /// by a newline, or a scalar's one column.
    fn shape(&mut self, t: &Ty, stmt: HExpr) -> HExpr {
        // A `Uuid` (ADR 0100) is one column, not a record of them.
        let (Ty::Record(r), false) = (t, self.shown(t)) else {
            return self.helper(Known::ColumnOnly, vec![stmt], vec![]);
        };
        let names: String = self.fields(r, 0).into_iter().map(|(name, _)| name + "\n").collect();
        self.helper(Known::RowShape, vec![stmt, text(&names)], vec![])
    }

    /// The current row as a `t`, once `shape` has passed: each field from
    /// the column of its name, looked for first at the field's position.
    fn row_value(&mut self, t: &Ty, stmt: HExpr) -> HExpr {
        let (Ty::Record(r), false) = (t, self.shown(t)) else {
            return self.column(t, &stmt, int(0), "");
        };
        let fields = self.fields(r, 0);
        let mut binds = Vec::new();
        let mut values = Vec::new();
        for (i, (name, ft)) in fields.into_iter().enumerate() {
            let at = self.helper(Known::ColumnIndex, vec![stmt.clone(), text(&name), int(i)], vec![]);
            let c = self.local("column", &Ty::Int);
            binds.push((c, at));
            values.push((i, self.column(&ft, &stmt, local(c, &Ty::Int), &name)));
        }
        let record = HExpr { kind: HExprKind::Record { spread: None, fields: values }, ty: t.clone() };
        HExpr { kind: HExprKind::Inline { binds, body: Box::new(record), at: At::NONE }, ty: t.clone() }
    }

    /// Column `c` of the current row as a `t`, by the decoding table of
    /// ADR 0083 section 6.
    fn column(&mut self, t: &Ty, stmt: &HExpr, c: HExpr, name: &str) -> HExpr {
        let args = vec![stmt.clone(), c.clone(), text(name)];
        match t {
            Ty::Int => self.helper(Known::RowInt, args, vec![]),
            Ty::Float => self.helper(Known::RowFloat, args, vec![]),
            Ty::Bool => self.helper(Known::RowBool, args, vec![]),
            Ty::Str => self.helper(Known::RowStr, args, vec![]),
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => self.helper(Known::RowBytes, args, vec![]),
            Ty::Fixed(f) => {
                let bits = f.bits();
                let (lo, hi): (i64, i64) = match (f.signed(), bits) {
                    (_, 64) => (0, i64::MAX),
                    (true, b) => (-(1i64 << (b - 1)), (1i64 << (b - 1)) - 1),
                    (false, b) => (0, (1i64 << b) - 1),
                };
                let mut args = args;
                args.push(HExpr { kind: HExprKind::Int(lo), ty: Ty::Int });
                args.push(HExpr { kind: HExprKind::Int(hi), ty: Ty::Int });
                args.push(text(f.name()));
                let v = self.helper(Known::RowRanged, args, vec![]);
                HExpr { kind: HExprKind::Builtin(Builtin::IntTo, vec![v]), ty: t.clone() }
            }
            Ty::Opt(x) => {
                let null = self.helper(Known::RowNull, vec![stmt.clone(), c.clone()], vec![]);
                let some = self.column(x, stmt, c, name);
                let some = HExpr { kind: HExprKind::Some(Box::new(some)), ty: t.clone() };
                let none = HExpr { kind: HExprKind::None, ty: t.clone() };
                HExpr { kind: HExprKind::IfElse(Box::new(null), Box::new(none), Box::new(some)), ty: t.clone() }
            }
            // std.uuid's `Uuid` (ADR 0100 section 6): the engine checks the
            // column's 16 bytes or canonical text, and std.uuid makes it.
            Ty::Record(_) if self.shown(t) => {
                let b = self.helper(Known::RowUuid, args, vec![]);
                self.helper(Known::UuidFromRow, vec![b], vec![])
            }
            // The checker refuses other types where `one`, `maybe` or
            // `all` is called (sql_block.rs), so this isn't reached.
            _ => self.helper(Known::RowInt, args, vec![]),
        }
    }

    fn fields(&self, r: &TyRef, tag: usize) -> Vec<(String, Ty)> {
        let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
        self.d.types[r.id].variants[tag].fields.iter().map(|(n, t)| (n.clone(), subst(t, &binding))).collect()
    }

    fn local_mut(&mut self, name: &str, ty: &Ty) -> LocalId {
        self.locals.push(Local { name: format!("json_{name}"), ty: ty.clone(), kind: LocalKind::Var, mutable: true, borrow: None, by_ref: false, value: false, site: None });
        self.locals.len() - 1
    }

    fn local(&mut self, name: &str, ty: &Ty) -> LocalId {
        self.locals.push(Local { name: format!("json_{name}"), ty: ty.clone(), kind: LocalKind::Var, mutable: false, borrow: None, by_ref: false, value: false, site: None });
        self.locals.len() - 1
    }

    /// A call to std.json's `name`, a copy for `targs` when generic, its
    /// errors passed up.
    /// Whether `t` has its own text (`Uuid`, ADR 0100): its JSON is a
    /// string of it.
    fn shown(&self, t: &Ty) -> bool {
        matches!(t, Ty::Record(r) if self.d.types[r.id].show.is_some())
    }

    fn helper(&mut self, k: Known, args: Vec<HExpr>, targs: Vec<Ty>) -> HExpr {
        let idx = self.module.and_then(|m| self.d.by_module.get(&(k, m))).copied().unwrap_or(self.d.fns[&k]);
        let (ret, errs) = &self.d.sigs[&idx];
        let binding: Vec<Option<Ty>> = targs.iter().cloned().map(Some).collect();
        let ret = subst(ret, &binding);
        let target = if targs.is_empty() { idx } else { self.instances.id(self.d.base, Target::Fn(idx), targs) };
        match errs {
            Some(errs) => {
                let call = HExpr { kind: HExprKind::Call(target, args), ty: Ty::Fail(Box::new(ret.clone()), errs.clone()) };
                HExpr { kind: HExprKind::Try(Box::new(call)), ty: ret }
            }
            None => HExpr { kind: HExprKind::Call(target, args), ty: ret },
        }
    }
}

/// An object member's value: always written, or with `omit_none`, an
/// optional field's `str?`.
enum Member {
    Always(HExpr),
    Maybe(HExpr),
}

/// `s` as a JSON string, as std.json's `quote` writes it.
fn json_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn text(s: &str) -> HExpr {
    HExpr { kind: HExprKind::Str(s.to_string().into()), ty: Ty::Str }
}

fn int(n: usize) -> HExpr {
    HExpr { kind: HExprKind::Int(n as i64), ty: Ty::Int }
}

fn local(id: LocalId, ty: &Ty) -> HExpr {
    HExpr { kind: HExprKind::Local(id), ty: ty.clone() }
}

fn field(value: &HExpr, i: usize, ty: &Ty) -> HExpr {
    HExpr { kind: HExprKind::Field(Box::new(value.clone()), i), ty: ty.clone() }
}

fn node_ty(items: &Ty) -> Ty {
    match items {
        Ty::Array(x) => (**x).clone(),
        _ => Ty::Error,
    }
}

/// `text.to_decimal(P, S)` for decimal type `t`.
fn read_decimal(text: HExpr, t: &Ty) -> HExpr {
    HExpr { kind: HExprKind::Builtin(Builtin::Decimal(DecOp::Read), vec![text]), ty: Ty::Opt(Box::new(t.clone())) }
}

fn inline(id: LocalId, value: HExpr, body: HExpr) -> HExpr {
    let ty = body.ty.clone();
    HExpr { kind: HExprKind::Inline { binds: vec![(id, value)], body: Box::new(body), at: At::NONE }, ty }
}

fn arm(pat: HPat, value: HExpr) -> HArm {
    HArm { pat, guard: None, body: HArmBody::Expr(value) }
}

/// The value an unread field holds after the direct path skips it (ADR
/// 0079): a type with an empty value, or none for types it doesn't skip.
/// Whether `s[start..end]` is `key`, compared in place by the runtime.
fn key_is(s: HExpr, start: HExpr, end: HExpr, key: &str) -> HExpr {
    HExpr { kind: HExprKind::Builtin(Builtin::Text(TextOp::JsonKeyIs), vec![s, start, end, text(key)]), ty: Ty::Bool }
}

fn zero(t: &Ty) -> Option<HExpr> {
    let kind = match t {
        Ty::Int => HExprKind::Int(0),
        Ty::Float => HExprKind::Float(0.0),
        Ty::Decimal(_) => HExprKind::Decimal(0),
        Ty::Bool => HExprKind::Bool(false),
        Ty::Str => HExprKind::Str(String::new().into()),
        Ty::Opt(_) => HExprKind::None,
        Ty::Array(_) => HExprKind::Array(Vec::new()),
        _ => return None,
    };
    Some(HExpr { kind, ty: t.clone() })
}
