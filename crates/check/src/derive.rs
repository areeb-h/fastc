//! The conversions ADR 0056 has the compiler write: std.json's `encode[T]`,
//! `json_text[T]` and `from_node[T]` for each data type they're used with. Each copy is
//! straight-line code over the type's parts, calling the copies for those
//! parts and std.json's pieces for arrays, optionals, maps and scalars.
use crate::generic::{subst, Instances, Target};
use crate::hir::*;
use std::collections::HashMap;

/// What writing the conversions needs from the checker.
pub(crate) struct Derive {
    /// std.json's functions by name.
    pub fns: HashMap<String, usize>,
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
}

impl crate::Checker<'_> {
    /// A call to a function that fails only for a float it can't write,
    /// std.json's `encode` and `encode_only` and std.http's `json`: with a type holding no
    /// float it can't fail, so it is called without `?`. It still fails as
    /// a copy, so the call handles that with a panic that never happens.
    pub(crate) fn only_floats_fail(&self, idx: usize, binding: &[Option<Ty>], kind: HExprKind, ty: Ty) -> (HExprKind, Ty) {
        let named = |module: Option<usize>, name: &str| {
            let Some(&found) = module.and_then(|m| self.module_fns.get(m)).and_then(|fns| fns.get(name)) else { return false };
            found == idx || self.overloads.get(&found).is_some_and(|all| all.contains(&idx))
        };
        let Ty::Fail(ok, _) = &ty else { return (kind, ty) };
        // `json(status, value)`, not `r.json()`, which reads.
        let response = named(self.http_module, "json") && self.sigs[idx].params.first().is_some_and(|p| p.1 == Ty::Int);
        let seen = named(self.json_module, "encode_for") || named(self.json_module, "encode_only_for") || named(self.http_module, "json_for");
        let writes = named(self.json_module, "encode") || named(self.json_module, "encode_only") || response || seen;
        if !writes || binding.first().cloned().flatten().is_none_or(|t| self.holds_float(&t)) {
            return (kind, ty);
        }
        let never = HStmt { kind: HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Panic, vec![HExpr { kind: HExprKind::Str("a value without a float failed to encode".into()), ty: Ty::Str }]), ty: Ty::Unit }), line: 0 };
        let call = HExpr { kind, ty: ty.clone() };
        (HExprKind::Catch { value: Box::new(call), bind: None, handler: Box::new(HHandler::Jump(Box::new(never))) }, (**ok).clone())
    }

    /// What writing std.json's conversions needs, when it's imported.
    pub(crate) fn derive(&self) -> Option<Derive> {
        let fns = self.module_fns.get(self.json_module?)?.clone();
        let sigs = fns.values().map(|&i| (i, (self.sigs[i].ret.clone(), self.sigs[i].errs.clone()))).collect();
        let generic_defaults = self.field_defaults.values().copied().filter(|&d| !self.sigs[d].generics.is_empty()).collect();
        Some(Derive { fns, sigs, types: self.types.clone(), defaults: self.field_defaults.clone(), generic_defaults, base: self.sigs.len(), shapes: self.json_shapes.clone() })
    }
}

impl Derive {
    /// The body of `template`'s copy for `args`, if the compiler writes it.
    pub(crate) fn body(&self, template: usize, args: &[Ty], f: &mut HFn, instances: &mut Instances) -> Option<HBlock> {
        let t = args.first()?;
        let param = HExpr { kind: HExprKind::Local(*f.params.first()?), ty: f.locals[f.params[0]].ty.clone() };
        let only = f.params.get(1).map(|&id| HExpr { kind: HExprKind::Local(id), ty: Ty::Array(Box::new(Ty::Str)) });
        let is = |name: &str| Some(&template) == self.fns.get(name);
        // The copies taking a viewer have it last.
        let viewer = (is("encode_for") || is("encode_only_for") || is("json_keys_for") || is("refused_keys")).then(|| {
            let &id = f.params.last().expect("a viewer");
            HExpr { kind: HExprKind::Local(id), ty: f.locals[id].ty.clone() }
        });
        let mut w = Writer { d: self, locals: &mut f.locals, instances, viewer };
        let value = if is("encode") || is("encode_for") {
            w.encode(t, param)
        } else if Some(&template) == self.fns.get("json_text") {
            if *t == Ty::Str { param } else { w.helper("encode", vec![param], vec![t.clone()]) }
        } else if Some(&template) == self.fns.get("from_node") {
            w.decode(t, param)
        } else if is("encode_only") || is("encode_only_for") {
            w.encode_only(t, param, only?)
        } else if is("json_keys_for") {
            w.keys_for(t)
        } else if is("refused_keys") {
            w.refused(t)
        } else if Some(&template) == self.fns.get("json_keys") {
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
            Ty::Int | Ty::Fixed(_) | Ty::Bool => HExpr { kind: HExprKind::Interp(vec![HPiece::Hole(value, None)]), ty: Ty::Str },
            Ty::Float => self.helper("float_json", vec![value], vec![]),
            Ty::Str => self.helper("quote", vec![value], vec![]),
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => self.helper("bytes_json", vec![value], vec![]),
            Ty::Array(x) => self.container("array_json", value, x),
            Ty::Opt(x) => self.container("optional_json", value, x),
            Ty::Map(_, x) => self.container("map_json", value, x),
            Ty::Tuple(ts) => {
                let items = ts.iter().enumerate().map(|(i, ti)| self.part(ti, field(&value, i, ti))).collect();
                self.helper("items_json", vec![HExpr { kind: HExprKind::Array(items), ty: Ty::Array(Box::new(Ty::Str)) }], vec![])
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
            Ty::Record(r) => {
                let values = self.fields(r, 0).iter().enumerate().map(|(i, (_, ft))| (field(&value, i, ft), ft.clone())).collect();
                let some_str = Ty::Opt(Box::new(Ty::Str));
                let members = self.keyed(r, 0, values, &value).into_iter().map(|(key, m)| {
                    let v = match m {
                        Member::Always(v) => HExpr { kind: HExprKind::Some(Box::new(v)), ty: some_str.clone() },
                        Member::Maybe(v) => v,
                    };
                    let wanted = self.helper("wanted", vec![only.clone(), text(&key)], vec![]);
                    let none = HExpr { kind: HExprKind::None, ty: some_str.clone() };
                    (key, Member::Maybe(HExpr { kind: HExprKind::IfElse(Box::new(wanted), Box::new(v), Box::new(none)), ty: some_str.clone() }))
                }).collect();
                self.members(members, true)
            }
            Ty::Array(x) if **x != Ty::Fixed(Fixed::Byte) => self.container_only("array_only_json", value, only, x),
            Ty::Opt(x) => self.container_only("optional_only_json", value, only, x),
            _ => self.part(t, value),
        }
    }

    /// The keys `encode_only` can choose from for `t`.
    fn keys(&self, t: &Ty) -> Vec<String> {
        match t {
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
                self.helper("shown_keys", vec![HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(pair)) }], vec![])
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
        self.helper("shown_keys", vec![HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(pair)) }], vec![])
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
                self.helper("encode_for", vec![value, v], vec![t.clone(), vt])
            }
            None => self.helper("encode", vec![value], vec![t.clone()]),
        }
    }

    /// std.json's piece `name` for a container of `x`, or its `_for`
    /// version taking the viewer when `x` holds rules.
    fn container(&mut self, name: &str, value: HExpr, x: &Ty) -> HExpr {
        match self.viewer_for(x) {
            Some(v) => {
                let vt = v.ty.clone();
                self.helper(&format!("{name}_for"), vec![value, v], vec![x.clone(), vt])
            }
            None => self.helper(name, vec![value], vec![x.clone()]),
        }
    }

    fn container_only(&mut self, name: &str, value: HExpr, only: HExpr, x: &Ty) -> HExpr {
        match self.viewer_for(x) {
            Some(v) => {
                let vt = v.ty.clone();
                self.helper(&format!("{name}_for"), vec![value, only, v], vec![x.clone(), vt])
            }
            None => self.helper(name, vec![value, only], vec![x.clone()]),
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
                Ty::Opt(inner) if shape.as_ref().is_some_and(|s| s.omit_none) => Member::Maybe(self.container("present_json", v, inner)),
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
        let value_ty = if omit_none { Ty::Opt(Box::new(Ty::Str)) } else { Ty::Str };
        let pair = Ty::Tuple(vec![Ty::Str, value_ty.clone()]);
        let items = members.into_iter().map(|(n, m)| {
            let v = match (m, omit_none) {
                (Member::Always(v), true) => HExpr { kind: HExprKind::Some(Box::new(v)), ty: value_ty.clone() },
                (Member::Always(v) | Member::Maybe(v), _) => v,
            };
            HExpr { kind: HExprKind::Tuple(vec![text(&n), v]), ty: pair.clone() }
        }).collect();
        let name = if omit_none { "present_members_json" } else { "members_json" };
        self.helper(name, vec![HExpr { kind: HExprKind::Array(items), ty: Ty::Array(Box::new(pair)) }], vec![])
    }

    /// The `t` that parsed value `node` holds.
    fn decode(&mut self, t: &Ty, node: HExpr) -> HExpr {
        let ty = t.clone();
        match t {
            Ty::Int => self.helper("node_int", vec![node], vec![]),
            Ty::Fixed(f) => self.helper(&format!("node_{}", f.name()), vec![node], vec![]),
            Ty::Float => self.helper("node_float", vec![node], vec![]),
            Ty::Bool => self.helper("node_bool", vec![node], vec![]),
            Ty::Str => self.helper("node_str", vec![node], vec![]),
            Ty::Array(x) if **x == Ty::Fixed(Fixed::Byte) => self.helper("node_bytes", vec![node], vec![]),
            Ty::Array(x) => self.helper("node_array", vec![node], vec![(**x).clone()]),
            Ty::Opt(x) => self.helper("node_optional", vec![node], vec![(**x).clone()]),
            Ty::Map(_, x) => self.helper("node_map", vec![node], vec![(**x).clone()]),
            Ty::Tuple(ts) => {
                let items = self.helper("node_items", vec![node, int(ts.len())], vec![]);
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
                let Some(check) = self.d.shapes.get(&r.id).and_then(|s| s.check) else { return value };
                let v = self.local("checked", &ty);
                let reason = HExpr { kind: HExprKind::Call(check, vec![local(v, &ty)]), ty: Ty::Opt(Box::new(Ty::Str)) };
                let checked = self.helper("node_checked", vec![local(v, &ty), reason, node], vec![ty.clone()]);
                inline(v, value, checked)
            }
            Ty::Sum(r) => {
                let tag = self.helper("node_tag", vec![node.clone()], vec![]);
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
                let unknown = self.helper("node_variant", vec![node, local(tag_id, &Ty::Str)], vec![ty.clone()]);
                arms.push(arm(HPat::Wild, unknown));
                inline(tag_id, tag, HExpr { kind: HExprKind::Match { scrut: Box::new(local(tag_id, &Ty::Str)), arms }, ty })
            }
            _ => self.helper("node_variant", vec![node, text("")], vec![ty]),
        }
    }

    /// A part of type `t` read from `node`: its own copy of `from_node`.
    fn read(&mut self, t: &Ty, node: HExpr) -> HExpr {
        self.helper("from_node", vec![node], vec![t.clone()])
    }

    /// The fields of the object `node`, bound to a new local. With
    /// `deny_unknown`, a key variant `tag` doesn't have is an error.
    fn object(&mut self, node: &HExpr, r: &TyRef, tag: usize) -> (LocalId, HExpr) {
        let fields = match self.d.shapes.get(&r.id).filter(|s| s.deny_unknown) {
            Some(s) => {
                let sum = self.d.types[r.id].sum;
                let keys = s.keys[tag].iter().flatten().map(|k| text(k)).chain(sum.then(|| text("type"))).collect();
                let allowed = HExpr { kind: HExprKind::Array(keys), ty: Ty::Array(Box::new(Ty::Str)) };
                self.helper("node_known_fields", vec![node.clone(), allowed], vec![])
            }
            None => self.helper("node_fields", vec![node.clone()], vec![]),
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
                let found = self.helper("node_field_or_null", vec![all, text(&name), node.clone()], vec![]);
                self.read(&ft, found)
            } else {
                let found = self.helper("node_field", vec![all.clone(), text(&name), node.clone()], vec![]);
                let read = self.read(&ft, found);
                match self.default(r, tag, i, &ft) {
                    Some(d) => {
                        let has = self.helper("node_has", vec![all, text(&name)], vec![]);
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

    /// Variant `tag`'s fields, with the type's arguments in place.
    fn fields(&self, r: &TyRef, tag: usize) -> Vec<(String, Ty)> {
        let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
        self.d.types[r.id].variants[tag].fields.iter().map(|(n, t)| (n.clone(), subst(t, &binding))).collect()
    }

    fn local(&mut self, name: &str, ty: &Ty) -> LocalId {
        self.locals.push(Local { name: format!("json_{name}"), ty: ty.clone(), kind: LocalKind::Var, mutable: false });
        self.locals.len() - 1
    }

    /// A call to std.json's `name`, a copy for `targs` when generic, its
    /// errors passed up.
    fn helper(&mut self, name: &str, args: Vec<HExpr>, targs: Vec<Ty>) -> HExpr {
        let idx = self.d.fns[name];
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

fn text(s: &str) -> HExpr {
    HExpr { kind: HExprKind::Str(s.to_string()), ty: Ty::Str }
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

fn inline(id: LocalId, value: HExpr, body: HExpr) -> HExpr {
    let ty = body.ty.clone();
    HExpr { kind: HExprKind::Inline { binds: vec![(id, value)], body: Box::new(body) }, ty }
}

fn arm(pat: HPat, value: HExpr) -> HArm {
    HArm { pat, guard: None, body: HArmBody::Expr(value) }
}
