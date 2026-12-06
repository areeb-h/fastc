//! Records: C structs in dependency order, their runtime descriptors, and
//! typed wrappers so generated code never takes a record's address.

use super::*;

impl Gen<'_> {
    /// Emits every record's struct definition and returns that text, which
    /// goes before everything else. Descriptors and helpers go to `statics`.
    pub(crate) fn records(&mut self) -> String {
        let prog = self.prog;
        let recs = &prog.records;
        let mut types = String::new();
        for r in recs {
            let _ = writeln!(types, "typedef struct {0}_t {0}_t;", r.name);
        }
        // A struct must be complete before another holds it by value. The
        // checker rejects cycles, so this order exists.
        let mut done = vec![false; recs.len()];
        for id in 0..recs.len() {
            Self::define_struct(recs, id, &mut done, &mut types);
        }
        for r in recs {
            let _ = writeln!(types, "static const FcType {0}_ty;\nstatic const __attribute__((unused)) {0}_t {0}_zero = {{ 0 }};", r.name);
        }
        for r in recs {
            self.describe(r);
        }
        types
    }

    fn define_struct(recs: &[HRecord], id: usize, done: &mut [bool], out: &mut String) {
        if done[id] {
            return;
        }
        done[id] = true;
        for (_, t) in &recs[id].fields {
            if let Ty::Record(r) = t {
                Self::define_struct(recs, r.id, done, out);
            }
        }
        let r = &recs[id];
        let _ = writeln!(out, "struct {}_t {{", r.name);
        for (name, t) in &r.fields {
            let _ = writeln!(out, "    {} {};", ctype(t), field_c(name));
        }
        out.push_str("};\n");
    }

    fn describe(&mut self, r: &HRecord) {
        let n = &r.name;
        let fields: Vec<String> = r
            .fields
            .iter()
            .map(|(f, t)| format!("    {{ \"{f}\", offsetof({n}_t, {}), {} }},", field_c(f), self.desc(t)))
            .collect();
        let _ = writeln!(self.statics, "static const FcField {n}_fields[] = {{\n{}\n}};", fields.join("\n"));
        let _ = writeln!(
            self.statics,
            "static const FcType {n}_ty = {{ .kind = FC_T_REC, .name = \"{n}\", .size = sizeof({n}_t), .nfields = {}, .fields = {n}_fields, .drop = {} }};",
            r.fields.len(),
            r.drop
        );
        let _ = writeln!(
            self.statics,
            "static inline __attribute__((unused)) void {n}_rel({n}_t v) {{ fc_val_release(&{n}_ty, &v); }}\n\
             static inline __attribute__((unused)) {n}_t {n}_ret({n}_t v) {{ fc_val_retain(&{n}_ty, &v); return v; }}\n\
             static inline __attribute__((unused)) bool {n}_eq({n}_t a, {n}_t b) {{ return fc_val_eq(&{n}_ty, &a, &b); }}"
        );
    }

    /// `Point(x: …, y: …)` / `Point(...p, y: …)`: values are evaluated in
    /// source order into temporaries, then the struct is built.
    pub(crate) fn record_value(&mut self, ty: &Ty, spread: Option<&HExpr>, fields: &[(usize, HExpr)]) -> V {
        let Ty::Record(r) = ty else { unreachable!() };
        let rec = self.prog.records[r.id].clone();
        let base = spread.map(|s| self.expr(s));
        let mut vals: Vec<Option<String>> = vec![None; rec.fields.len()];
        for (fi, x) in fields {
            let v = self.expr(x);
            let o = self.take(v, &x.ty);
            let t = self.tmp();
            self.line(format!("{} {t} = {o};", ctype(&x.ty)));
            vals[*fi] = Some(t);
        }
        let inits: Vec<String> = rec
            .fields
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

    /// `base.field`, borrowed from the base.
    pub(crate) fn field_value(&mut self, base: &HExpr, i: usize) -> V {
        let Ty::Record(r) = &base.ty else { unreachable!() };
        let name = field_c(&self.prog.records[r.id].fields[i].0);
        let b = self.expr(base);
        V::plain(format!("({}).{name}", b.c))
    }
}
