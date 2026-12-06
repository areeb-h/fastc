//! User types: C structs in dependency order, their runtime descriptors,
//! typed wrappers so generated code never takes a value's address, and
//! building values.
//!
//! A record is a plain struct. A sum type is a `uint32_t tag` followed by a
//! union with one struct per variant that has fields:
//!
//! ```c
//! struct Shape_t { uint32_t tag; union { struct { double r_; } Circle_v; } u; };
//! ```

use super::*;

impl Gen<'_> {
    /// Emits every type's struct definition and returns that text, which
    /// goes before everything else. Descriptors and helpers go to `statics`.
    pub(crate) fn types(&mut self) -> String {
        let prog = self.prog;
        let types = &prog.types;
        let mut out = String::new();
        for t in types {
            let _ = writeln!(out, "typedef struct {0}_t {0}_t;", t.name);
        }
        // A struct must be complete before another holds it by value. The
        // checker rejects cycles, so this order exists.
        let mut done = vec![false; types.len()];
        for id in 0..types.len() {
            Self::define_struct(types, id, &mut done, &mut out);
        }
        for t in types {
            let _ = writeln!(out, "static const FcType {0}_ty;\nstatic const __attribute__((unused)) {0}_t {0}_zero = {{ 0 }};", t.name);
        }
        for t in types {
            self.describe(t);
        }
        out
    }

    fn define_struct(types: &[HType], id: usize, done: &mut [bool], out: &mut String) {
        if done[id] {
            return;
        }
        done[id] = true;
        for v in &types[id].variants {
            for (_, t) in &v.fields {
                if let Ty::Record(r) | Ty::Sum(r) = t {
                    Self::define_struct(types, r.id, done, out);
                }
            }
        }
        let t = &types[id];
        let fields = |v: &HVariant| v.fields.iter().map(|(name, ty)| format!("{} {};", ctype(ty), field_c(name))).collect::<Vec<_>>().join(" ");
        if !t.sum {
            let _ = writeln!(out, "struct {}_t {{ {} }};", t.name, fields(&t.variants[0]));
            return;
        }
        let members: Vec<String> = t.variants.iter().filter(|v| !v.fields.is_empty()).map(|v| format!("        struct {{ {} }} {}_v;", fields(v), v.name)).collect();
        if members.is_empty() {
            let _ = writeln!(out, "struct {}_t {{ uint32_t tag; }};", t.name);
        } else {
            let _ = writeln!(out, "struct {}_t {{\n    uint32_t tag;\n    union {{\n{}\n    }} u;\n}};", t.name, members.join("\n"));
        }
    }

    fn describe(&mut self, t: &HType) {
        let n = &t.name;
        for v in &t.variants {
            if v.fields.is_empty() {
                continue;
            }
            let fields: Vec<String> = v
                .fields
                .iter()
                .map(|(f, ty)| format!("    {{ \"{f}\", offsetof({n}_t, {}), {} }},", field_path(t, v, f), self.desc(ty)))
                .collect();
            let _ = writeln!(self.statics, "static const FcField {}_fields[] = {{\n{}\n}};", v.name, fields.join("\n"));
        }
        let fields_of = |v: &HVariant| if v.fields.is_empty() { "NULL".to_string() } else { format!("{}_fields", v.name) };
        let shape = if t.sum {
            let vs: Vec<String> = t.variants.iter().map(|v| format!("    {{ \"{}\", {}, {} }},", v.name, v.fields.len(), fields_of(v))).collect();
            let _ = writeln!(self.statics, "static const FcVariant {n}_variants[] = {{\n{}\n}};", vs.join("\n"));
            format!(".kind = FC_T_SUM, .nvariants = {}, .variants = {n}_variants", t.variants.len())
        } else {
            format!(".kind = FC_T_REC, .nfields = {}, .fields = {}", t.variants[0].fields.len(), fields_of(&t.variants[0]))
        };
        let _ = writeln!(self.statics, "static const FcType {n}_ty = {{ {shape}, .name = \"{n}\", .size = sizeof({n}_t), .drop = {} }};", t.drop);
        let _ = writeln!(
            self.statics,
            "static inline __attribute__((unused)) void {n}_rel({n}_t v) {{ fc_val_release(&{n}_ty, &v); }}\n\
             static inline __attribute__((unused)) {n}_t {n}_ret({n}_t v) {{ fc_val_retain(&{n}_ty, &v); return v; }}\n\
             static inline __attribute__((unused)) bool {n}_eq({n}_t a, {n}_t b) {{ return fc_val_eq(&{n}_ty, &a, &b); }}"
        );
        if t.sum {
            for (tag, v) in t.variants.iter().enumerate() {
                let params: Vec<String> = v.fields.iter().map(|(f, ty)| format!("{} {}", ctype(ty), field_c(f))).collect();
                let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
                let sets: String = v.fields.iter().map(|(f, _)| format!(" x.u.{}_v.{f} = {f};", v.name, f = field_c(f))).collect();
                let _ = writeln!(
                    self.statics,
                    "static inline __attribute__((unused)) {n}_t {}_new({params}) {{ {n}_t x = {{ 0 }}; x.tag = {tag}u;{sets} return x; }}",
                    v.name
                );
            }
        }
    }

    /// `Point(x: …, y: …)` / `Point(...p, y: …)`: values are evaluated in
    /// source order into temporaries, then the struct is built.
    pub(crate) fn record_value(&mut self, ty: &Ty, spread: Option<&HExpr>, fields: &[(usize, HExpr)]) -> V {
        let Ty::Record(r) = ty else { unreachable!() };
        let rec = self.prog.types[r.id].clone();
        let base = spread.map(|s| self.expr(s));
        let vals = self.field_temps(rec.fields().len(), fields);
        let inits: Vec<String> = rec
            .fields()
            .iter()
            .zip(vals)
            .map(|((name, fty), v)| {
                let value = v.unwrap_or_else(|| {
                    let from = format!("({}).{}", base.as_ref().expect("checker requires every field").c, field_c(name));
                    if fty.needs_drop() {
                        retain(fty, &from)
                    } else {
                        from
                    }
                });
                format!(".{} = {value}", field_c(name))
            })
            .collect();
        self.materialize(ty, format!("({}_t){{ {} }}", rec.name, inits.join(", ")), true)
    }

    /// `Circle(r: …)` or `Red`.
    pub(crate) fn variant_value(&mut self, ty: &Ty, tag: usize, fields: &[(usize, HExpr)]) -> V {
        let Ty::Sum(r) = ty else { unreachable!() };
        let v = self.prog.types[r.id].variants[tag].clone();
        let vals = self.field_temps(v.fields.len(), fields);
        let args: Vec<String> = vals.into_iter().map(|x| x.expect("checker requires every field")).collect();
        self.materialize(ty, format!("{}_new({})", v.name, args.join(", ")), true)
    }

    /// Field values, evaluated in source order into owned temporaries and
    /// placed by field index.
    fn field_temps(&mut self, n: usize, fields: &[(usize, HExpr)]) -> Vec<Option<String>> {
        let mut vals: Vec<Option<String>> = vec![None; n];
        for (fi, x) in fields {
            let v = self.expr(x);
            let o = self.take(v, &x.ty);
            let t = self.tmp();
            self.line(format!("{} {t} = {o};", ctype(&x.ty)));
            vals[*fi] = Some(t);
        }
        vals
    }

    /// `base.field`, borrowed from the base.
    pub(crate) fn field_value(&mut self, base: &HExpr, i: usize) -> V {
        let Ty::Record(r) = &base.ty else { unreachable!() };
        let name = field_c(&self.prog.types[r.id].fields()[i].0);
        let b = self.expr(base);
        V::plain(format!("({}).{name}", b.c))
    }
}

/// The member path of a field inside its type's struct: `r_` in a record,
/// `u.Circle_v.r_` in a sum.
pub(crate) fn field_path(t: &HType, v: &HVariant, field: &str) -> String {
    if t.sum {
        format!("u.{}_v.{}", v.name, field_c(field))
    } else {
        field_c(field)
    }
}
