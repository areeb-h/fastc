//! User types: their runtime descriptors, typed wrappers so generated
//! code never takes a value's address, and building values. Struct
//! definitions are in `anon`, with the unnamed types.
//!
//! A record is a plain struct. A sum type is a `uint32_t tag` followed by a
//! union with one struct per variant that has fields:
//!
//! ```c
//! struct Shape_Circle_vt { double r_; };
//! union  Shape_u { struct Shape_Circle_vt Circle_v; };
//! struct Shape_t { uint32_t tag; union Shape_u u; };
//! ```
//!
//! each with its gaps declared (`anon::padded_struct`).

use super::*;

/// Whether `t` is `Secret[T]` itself. Building one marks what it holds as
/// secret; a type holding a `Secret` needs no mark of its own, since that
/// part is marked already and its other fields aren't secret.
fn seals(t: &HType) -> bool {
    t.secret && !t.sum && t.name == "Secret"
}

impl Gen<'_> {
    /// A user type's runtime descriptor, helpers and constructors.
    pub(crate) fn describe(&mut self, t: &HType) {
        let n = &t.c;
        for v in &t.variants {
            if v.fields.is_empty() {
                continue;
            }
            let fields: Vec<String> = v
                .fields
                .iter()
                .map(|(f, ty)| format!("    {{ \"{f}\", offsetof({n}_t, {}), {} }},", field_path(t, v, f), self.desc(ty)))
                .collect();
            let _ = writeln!(self.statics, "static const FcField {}_fields[] = {{\n{}\n}};", v.c, fields.join("\n"));
        }
        let fields_of = |v: &HVariant| if v.fields.is_empty() { "NULL".to_string() } else { format!("{}_fields", v.c) };
        let shape = if t.sum {
            let vs: Vec<String> = t.variants.iter().map(|v| format!("    {{ \"{}\", {}, {} }},", v.name, v.fields.len(), fields_of(v))).collect();
            let _ = writeln!(self.statics, "static const FcVariant {n}_variants[] = {{\n{}\n}};", vs.join("\n"));
            format!(".kind = FC_T_SUM, .nvariants = {}, .variants = {n}_variants", t.variants.len())
        } else {
            format!(".kind = FC_T_REC, .nfields = {}, .fields = {}", t.variants[0].fields.len(), fields_of(&t.variants[0]))
        };
        let seals = if seals(t) || self.force_secret { ", .seals = true" } else { "" };
        let show = t.show.as_ref().map(|f| format!(", .show = {f}")).unwrap_or_default();
        let _ = writeln!(self.statics, "static const __attribute__((unused)) FcType {n}_ty = {{ {shape}, .name = \"{}\", .size = sizeof({n}_t), .drop = {}, .opaque = {}, .secret = {}{seals}{show} }};", t.name, t.drop, t.opaque, t.secret || self.force_secret);
        self.layout_codecs(t);
        let id = self.prog.types.iter().position(|x| x.c == t.c).expect("a program type");
        let r = TyRef { id, name: t.name.clone(), c: t.c.clone(), drop: t.drop, args: Vec::new() };
        self.helpers(&if t.sum { Ty::Sum(r) } else { Ty::Record(r) });
        if t.ordered {
            let parts: Vec<(String, Ty)> = t.variants[0].fields.iter().map(|(f, ty)| (field_c(f), ty.clone())).collect();
            self.tuple_cmp(n, &parts);
        }
        if t.sum {
            for (tag, v) in t.variants.iter().enumerate() {
                let entry = self.entry_set(id, tag);
                let params: Vec<String> = v.fields.iter().map(|(f, ty)| format!("{} {}", self.ctype(ty), field_c(f))).collect();
                let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
                let sets: String = v.fields.iter().map(|(f, _)| format!(" x.u.{}_v.{f} = {f};", v.c, f = field_c(f))).collect();
                let _ = writeln!(
                    self.statics,
"static inline __attribute__((unused)) {n}_t {}_new({params}) {{ {n}_t x = {{ 0 }}; x.tag = {tag}u;{entry}{sets} return x; }}",
                    v.c
                );
            }
        }
    }

    /// `Point(x: …, y: …)` / `Point(...p, y: …)`: values are evaluated in
    /// source order into temporaries, then the struct is built.
    pub(crate) fn record_value(&mut self, ty: &Ty, spread: Option<&HExpr>, fields: &[(usize, HExpr)]) -> V {
        let Ty::Record(r) = ty else { unreachable!() };
        let rec = self.prog.types[r.id].clone();
        // The base is read before the fields: held in a temporary when a
        // field's value may change a variable it reads.
        let hold = fields.iter().any(|(_, x)| self.changes_state(x));
        // Only the fields not given are read of a local whose fields move:
        // `S(...s, xs: xs)` after `xs = s.xs` (ADR 0067, O8).
        let parts = match spread.map(|s| &s.kind) {
            Some(&HExprKind::Local(id)) if self.moved_parts.iter().any(|&(l, _)| l == id) => Some(id),
            _ => None,
        };
        let mut held: HashMap<usize, V> = HashMap::new();
        if let (Some(id), true) = (parts, hold) {
            for (i, (name, fty)) in rec.fields().iter().enumerate().filter(|(i, _)| fields.iter().all(|(given, _)| given != i)) {
                let from = format!("({}).{}", self.read_part(id, i), field_c(name));
                let c = if fty.needs_drop() { self.retain(fty, &from) } else { from };
                let v = self.materialize(fty, c, fty.needs_drop());
                held.insert(i, v);
            }
        }
        let base = spread.filter(|_| parts.is_none()).map(|s| {
            let v = self.expr(s);
            if hold { self.snapshot(v, s) } else { v }
        });
        let (vals, wipes) = self.field_temps(rec.fields().len(), fields.iter().map(|(i, x)| (*i, x)), rec.secret || self.force_secret);
        let inits: Vec<String> = rec
            .fields()
            .iter()
            .zip(vals)
            .enumerate()
            .map(|(i, ((name, fty), v))| {
                let value = v.unwrap_or_else(|| {
                    if let Some(v) = held.remove(&i) {
                        return self.take(v, fty);
                    }
                    let base = parts.map_or_else(|| base.as_ref().expect("checker requires every field").c.clone(), |id| self.read_part(id, i));
                    let from = format!("({base}).{}", field_c(name));
                    if fty.needs_drop() {
                        self.retain(fty, &from)
                    } else {
                        from
                    }
                });
                format!(".{} = {value}", field_c(name))
            })
            .collect();
        // Every field given: the base was still evaluated, for its effects,
        // and is read nowhere.
        if let Some(b) = base.as_ref().filter(|_| fields.len() == rec.fields().len()) {
            self.line(format!("(void)({});", b.c));
        }
        let v = self.materialize(ty, format!("({}_t){{ {} }}", rec.c, inits.join(", ")), true);
        for t in wipes {
            self.line(format!("fc_wipe(&{t}, sizeof({t}));"));
        }
        if seals(&rec) || self.force_secret {
            self.line(format!("fc_secret_mark(&{}, &{}_ty);", v.c, rec.c));
        }
        v
    }

    /// `Circle(r: …)` or `Red`.
    pub(crate) fn variant_value(&mut self, ty: &Ty, tag: usize, fields: &[(usize, HExpr)]) -> V {
        let Ty::Sum(r) = ty else { unreachable!() };
        let v = self.prog.types[r.id].variants[tag].clone();
        let (vals, wipes) = self.field_temps(v.fields.len(), fields.iter().map(|(i, x)| (*i, x)), false);
        let args: Vec<String> = vals.into_iter().map(|x| x.expect("checker requires every field")).collect();
        let out = self.materialize(ty, format!("{}_new({})", v.c, args.join(", ")), true);
        for t in wipes {
            self.line(format!("fc_wipe(&{t}, sizeof({t}));"));
        }
        if self.force_secret {
            self.line(format!("fc_secret_mark(&{}, &{}_ty);", out.c, r.c));
        }
        out
    }

    /// Field values, evaluated in source order into owned temporaries and
    /// placed by field index. Each stays pending until all are made, so a
    /// later field leaving with an error releases the earlier ones.
    fn field_temps<'e>(&mut self, n: usize, fields: impl Iterator<Item = (usize, &'e HExpr)>, wipe_all: bool) -> (Vec<Option<String>>, Vec<String>) {
        let mut vals: Vec<Option<String>> = vec![None; n];
        let mut made = Vec::new();
        let mut wipes = Vec::new();
        for (fi, x) in fields {
            let v = self.expr(x);
            let o = self.take(v, &x.ty);
            let t = self.tmp();
            self.line(format!("{} {t} = {o};", self.ctype(&x.ty)));
            if x.ty.needs_drop() {
                self.pend(&t, &x.ty);
                made.push((t.clone(), x.ty.clone()));
            }
            if wipe_all || self.is_secret(&x.ty) {
                wipes.push(t.clone());
            }
            vals[fi] = Some(t);
        }
        for (t, ty) in made {
            self.take(V { c: t, owned: true }, &ty);
        }
        (vals, wipes)
    }

    /// `(a, b)`: like a record, values in order into temporaries first.
    pub(crate) fn tuple_value(&mut self, ty: &Ty, items: &[HExpr]) -> V {
        let (vals, wipes) = self.field_temps(items.len(), items.iter().enumerate(), false);
        let inits: Vec<String> = vals.into_iter().enumerate().map(|(i, v)| format!(".f{i} = {}", v.expect("every element"))).collect();
        let out = self.materialize(ty, format!("({}){{ {} }}", self.ctype(ty), inits.join(", ")), true);
        for t in wipes {
            self.line(format!("fc_wipe(&{t}, sizeof({t}));"));
        }
        out
    }

    /// `base.field` or `base.0`, borrowed from the base.
    pub(crate) fn field_value(&mut self, e: &HExpr, base: &HExpr, i: usize) -> V {
        let (member, _) = self.member(&base.ty, 0, i);
        if let HExprKind::Local(id) = base.kind {
            if self.moved_parts.iter().any(|&(l, _)| l == id) {
                let c = format!("({}).{member}", self.read_part(id, i));
                self.note_part_move(e, id, i, &c);
                return V::plain(c);
            }
        }
        let b = self.expr(base);
        V::plain(format!("({}).{member}", b.c))
    }

    /// The C member and type of field `i` of variant `tag` of a record, sum
    /// or tuple type (a record or tuple has only variant 0).
    pub(crate) fn member(&self, ty: &Ty, tag: usize, i: usize) -> (String, Ty) {
        match ty {
            Ty::Record(r) | Ty::Sum(r) => {
                let t = &self.prog.types[r.id];
                let v = &t.variants[tag];
                let (name, fty) = &v.fields[i];
                (field_path(t, v, name), fty.clone())
            }
            Ty::Tuple(ts) => (format!("f{i}"), ts[i].clone()),
            _ => unreachable!("checker gives fields only to records, sums and tuples"),
        }
    }
}

/// The member path of a field inside its type's struct: `r_` in a record,
/// `u.Circle_v.r_` in a sum.
pub(crate) fn field_path(t: &HType, v: &HVariant, field: &str) -> String {
    if t.sum {
        format!("u.{}_v.{}", v.c, field_c(field))
    } else {
        field_c(field)
    }
}
