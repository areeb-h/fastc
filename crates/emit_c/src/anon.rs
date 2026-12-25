//! Type definitions: user types, plus the unnamed types the program uses,
//! each given a C name the first time it is needed.
//!
//! ```c
//! struct opt0_t  { uint32_t tag; int64_t v; };                       /* int? (tag 1: present) */
//! union  errs1_u { NotFound_t m0; Denied_t m1; };
//! struct errs1_t { uint32_t tag; union errs1_u u; };
//! union  res2_u  { int64_t ok; errs1_t err; };
//! struct res2_t  { uint32_t tag; union res2_u u; };                  /* tag 0: ok */
//! struct tup3_t  { int64_t f0; FcStr *f1; };                         /* (int, str) */
//! ```
//!
//! That is their shape. Each is emitted by `padded_struct`, which also
//! writes `NAME_nat`, the same fields laid out naturally, and declares
//! every gap after a field as `char fc_padN[…]` sized from it (ADR 0080,
//! "every byte of a value is declared"), so `opt0_t` holds
//! `char fc_pad0[FC_GAP(opt0_t_nat, tag, v)]` between its fields.
//!
//! A `T?` and an error union carry a runtime descriptor (they are printed,
//! compared and released like sum types), and a tuple one like a record
//! without a name; a result never outlives the `?` or `catch` that unpacks
//! it, so it has none.

use super::*;

#[derive(Default)]
pub(crate) struct Anon {
    pub(crate) canonical: bool,
    ids: HashMap<Ty, usize>,
    list: Vec<Ty>,
}

impl Anon {
    pub(crate) fn with_canonical(canonical: bool) -> Self {
        Self { canonical, ..Self::default() }
    }
}

// Versioned prefix encoding: sequences carry arity and nominal references
// carry length-delimited native names. No dependence on Rust Debug formatting.
fn abi_key(t: &Ty) -> String {
    fn encode(t: &Ty, out: &mut String) {
        match t {
            Ty::Int => out.push('i'),
            Ty::Float => out.push('f'),
            Ty::Bool => out.push('b'),
            Ty::Str => out.push('s'),
            Ty::Unit => out.push('u'),
            Ty::Decimal(d) => { let _ = write!(out, "d{},{};", d.digits, d.scale); }
            Ty::Fixed(w) => { let _ = write!(out, "w{};", w.name()); }
            Ty::Record(r) | Ty::Sum(r) => {
                let tag = if matches!(t, Ty::Record(_)) { 'r' } else { 'v' };
                let _ = write!(out, "{tag}{}:{};", r.c.len(), r.c);
            }
            Ty::Array(e) | Ty::Opt(e) => {
                out.push(if matches!(t, Ty::Array(_)) { 'a' } else { 'o' });
                encode(e, out);
            }
            Ty::Map(k, v) => { out.push('m'); encode(k, out); encode(v, out); }
            Ty::Block(e) => { out.push('k'); encode(e, out); }
            Ty::Handle(h) => { let _ = write!(out, "h{}:{};", h.c.len(), h.c); }
            Ty::Tuple(ts) | Ty::Errs(ts) => {
                let tag = if matches!(t, Ty::Tuple(_)) { 't' } else { 'e' };
                let _ = write!(out, "{tag}{};", ts.len());
                for ty in ts { encode(ty, out); }
            }
            Ty::Fail(ok, errs) | Ty::Fn(errs, ok) => {
                let tag = if matches!(t, Ty::Fail(..)) { 'x' } else { 'p' };
                let _ = write!(out, "{tag}{};", errs.len());
                encode(ok, out);
                for ty in errs { encode(ty, out); }
            }
            Ty::Error => out.push('z'),
            Ty::Param(_) => unreachable!("{} reached codegen", t.name()),
        }
    }
    let mut out = String::from("v2;");
    encode(t, &mut out);
    out
}

/// The parts of a value, as (type, C path).
type Parts = Vec<(Ty, String)>;

#[derive(Clone, Copy)]
enum Node {
    User(usize),
    Anon(usize),
}

impl Gen<'_> {
    /// The C name of an unnamed type: `opt0`, `errs1`, `res2`.
    pub(crate) fn anon(&self, t: &Ty) -> String {
        let i = self.anon_index(t);
        let kind = match t {
            Ty::Opt(_) => "opt",
            Ty::Errs(_) => "errs",
            Ty::Tuple(_) => "tup",
            _ => "res",
        };
        if self.anon.borrow().canonical {
            // Exact, reversible encoding, not a truncated hash. The HIR
            // nominal names are declaration-derived in module builds.
            let key = abi_key(t);
            let encoded: String = key.bytes().map(|b| format!("{b:02x}")).collect();
            format!("{kind}_{encoded}")
        } else {
            format!("{kind}{i}")
        }
    }

    fn anon_index(&self, t: &Ty) -> usize {
        let mut a = self.anon.borrow_mut();
        if let Some(&i) = a.ids.get(t) {
            return i;
        }
        let i = a.list.len();
        a.list.push(t.clone());
        a.ids.insert(t.clone(), i);
        i
    }

    /// Called once every function is emitted: describes every type and
    /// returns the definitions, which go before everything else.
    /// Descriptors and helpers go to `statics`.
    pub(crate) fn types(&mut self) -> String {
        let prog = self.prog;
        let mut required = std::collections::BTreeSet::new();
        fn collect(t: &Ty, prog: &HProgram, required: &mut std::collections::BTreeSet<usize>) {
            match t {
                Ty::Record(r) | Ty::Sum(r) => {
                    if required.insert(r.id) {
                        for v in &prog.types[r.id].variants {
                            for (_, field) in &v.fields { collect(field, prog, required); }
                        }
                    }
                }
                Ty::Array(e) | Ty::Opt(e) => collect(e, prog, required),
                Ty::Map(k, v) => { collect(k, prog, required); collect(v, prog, required); }
                Ty::Tuple(ts) | Ty::Errs(ts) => {
                    for t in ts { collect(t, prog, required); }
                }
                Ty::Fail(ok, es) | Ty::Fn(es, ok) => {
                    collect(ok, prog, required);
                    for t in es { collect(t, prog, required); }
                }
                _ => {}
            }
        }
        if self.anon.borrow().canonical {
            use fastc_check::visit::by_ref::{walk_block, Node};
            // Entry wrapper types are registered only in its owning unit.
            for i in self.referenced_functions.iter().copied() {
                let f = &prog.fns[i];
                collect(&f.ret, prog, &mut required);
                for &p in &f.params { collect(&f.locals[p].ty, prog, &mut required); }
                if let Some(es) = &f.errs {
                    for e in es { collect(e, prog, &mut required); }
                }
                if self.defined_functions.contains(&i) {
                    for l in &f.locals { collect(&l.ty, prog, &mut required); }
                    walk_block(&f.body, &mut |n| {
                        if let Node::Expr(e) = n { collect(&e.ty, prog, &mut required); }
                    });
                }
            }
            for t in self.anon.borrow().list.iter().chain(self.ty_descs.keys()) {
                collect(t, prog, &mut required);
            }
            // Builtins can introduce the prelude error implicitly.
            if !prog.types.is_empty() { required.insert(0); }
        } else {
            required.extend((0..prog.types.len()).filter(|&i| !prog.types[i].template));
        }
        let mut ids: Vec<_> = required.into_iter().collect();
        if self.anon.borrow().canonical {
            ids.sort_by(|&a, &b| prog.types[a].c.cmp(&prog.types[b].c));
        }
        let users: Vec<_> = ids.iter().map(|&i| &prog.types[i]).collect();
        for t in &users { self.describe(t); }
        // Describing one unnamed type can name more (an optional field's type).
        let mut i = 0;
        loop {
            let next = self.anon.borrow().list.get(i).cloned();
            let Some(t) = next else { break };
            self.describe_anon(&t);
            i += 1;
        }
        let anon = self.anon.borrow().list.clone();

        let mut out = self.entry_typedef();
        for t in &users {
            let _ = writeln!(out, "typedef struct {0}_t {0}_t;", t.c);
        }
        for t in &anon {
            let _ = writeln!(out, "typedef struct {0}_t {0}_t;", self.anon(t));
        }
        // A struct must be complete before another holds it by value. The
        // checker rejects cycles, so this order exists.
        let mut done_user = vec![false; prog.types.len()];
        let mut done_anon = vec![false; anon.len()];
        let nodes = ids.iter().copied().map(Node::User).chain((0..anon.len()).map(Node::Anon));
        for n in nodes.collect::<Vec<_>>() {
            self.define(n, &anon, &mut done_user, &mut done_anon, &mut out);
        }
        // A function value holding its entry holds, in a zero value, an
        // entry that is never called rather than NULL (dispatch.rs).
        for &id in &ids {
            if let Some(p) = self.zero_entry_prototype(id) {
                let _ = writeln!(out, "{p}");
            }
        }
        for (&id, t) in ids.iter().zip(&users) {
            let zero = self.zero_init_user(id).unwrap_or_else(|| "{ 0 }".into());
            let _ = writeln!(out, "static const __attribute__((unused)) FcType {0}_ty;\nstatic const __attribute__((unused)) {0}_t {0}_zero = {zero};", t.c);
        }
        for t in anon.iter().filter(|t| !matches!(t, Ty::Fail(..))) {
            let zero = self.zero_init(t).unwrap_or_else(|| "{ 0 }".into());
            let _ = writeln!(out, "static const __attribute__((unused)) FcType {0}_ty;\nstatic const __attribute__((unused)) {0}_t {0}_zero = {zero};", self.anon(t));
        }
        // Release and retain call each other's, in any order.
        let names = users.iter().map(|t| t.c.clone()).chain(anon.iter().filter(|t| !matches!(t, Ty::Fail(..))).map(|t| self.anon(t)));
        for n in names.collect::<Vec<_>>() {
            let _ = writeln!(out, "static inline void {n}_rel({n}_t v);\nstatic inline {n}_t {n}_ret({n}_t v);");
        }
        for t in users.iter().filter(|t| t.ordered) {
            let _ = writeln!(out, "static inline int {0}_cmp({0}_t a, {0}_t b, const char *f, int l);", t.c);
        }
        for t in anon.iter().filter(|t| matches!(t, Ty::Tuple(_)) && t.ordered_in(&self.prog.types)) {
            let _ = writeln!(out, "static inline int {0}_cmp({0}_t a, {0}_t b, const char *f, int l);", self.anon(t));
        }
        out
    }

    fn define(&self, n: Node, anon: &[Ty], done_user: &mut [bool], done_anon: &mut [bool], out: &mut String) {
        let done = match n {
            Node::User(i) => &mut done_user[i],
            Node::Anon(i) => &mut done_anon[i],
        };
        if *done {
            return;
        }
        *done = true;
        let held: Vec<Ty> = match n {
            Node::User(i) => self.prog.types[i].variants.iter().flat_map(|v| v.fields.iter().map(|(_, t)| t.clone())).collect(),
            Node::Anon(i) => match &anon[i] {
                Ty::Opt(t) => vec![(**t).clone()],
                Ty::Errs(ms) | Ty::Tuple(ms) => ms.clone(),
                Ty::Fail(ok, errs) => vec![(**ok).clone(), error_of(errs)],
                _ => unreachable!(),
            },
        };
        for t in &held {
            let dep = match t {
                Ty::Record(r) | Ty::Sum(r) => Node::User(r.id),
                Ty::Opt(_) | Ty::Errs(_) | Ty::Fail(..) | Ty::Tuple(_) => Node::Anon(self.anon_index(t)),
                _ => continue,
            };
            self.define(dep, anon, done_user, done_anon, out);
        }
        match n {
            Node::User(i) => self.define_user(&self.prog.types[i], out),
            Node::Anon(i) => {
                let t = &anon[i];
                let name = self.anon(t);
                let tag = ("uint32_t".to_string(), "tag".to_string());
                let fields: Vec<(String, String)> = match t {
                    Ty::Opt(inner) if niche(t) => vec![(self.ctype(inner), "v".into())],
                    Ty::Opt(inner) => vec![tag, (self.ctype(inner), "v".into())],
                    Ty::Errs(ms) => {
                        let members: Vec<String> = ms.iter().enumerate().map(|(k, m)| format!("{} m{k};", self.ctype(m))).collect();
                        let _ = writeln!(out, "union {name}_u {{ {} }};", members.join(" "));
                        vec![tag, (format!("union {name}_u"), "u".into())]
                    }
                    Ty::Tuple(ts) => ts.iter().enumerate().map(|(i, t)| (self.ctype(t), format!("f{i}"))).collect(),
                    Ty::Fail(ok, errs) => {
                        let ok = if **ok == Ty::Unit { String::new() } else { format!("{} ok; ", self.ctype(ok)) };
                        let _ = writeln!(out, "union {name}_u {{ {ok}{} err; }};", self.ctype(&error_of(errs)));
                        vec![tag, (format!("union {name}_u"), "u".into())]
                    }
                    _ => unreachable!(),
                };
                padded_struct(out, &format!("{name}_t"), &fields);
            }
        }
    }

    fn define_user(&self, t: &HType, out: &mut String) {
        let fields = |v: &HVariant| v.fields.iter().map(|(name, ty)| (self.ctype(ty), field_c(name))).collect::<Vec<_>>();
        if !t.sum {
            let packed = matches!(&t.layout, Some(l) if l.kind == fastc_syntax::ast::Layout::Packed);
            if packed {
                // Packed: there are no gaps to declare.
                let body: Vec<String> = fields(&t.variants[0]).iter().map(|(ty, name)| format!("{ty} {name};")).collect();
                let _ = writeln!(out, "struct __attribute__((packed)) {}_t {{ {} }};", t.c, body.join(" "));
            } else {
                padded_struct(out, &format!("{}_t", t.c), &fields(&t.variants[0]));
            }
            if let Some(l) = &t.layout {
                // The checker's offsets, which `memory.size` and the
                // byte-order methods rely on, are the C compiler's too.
                let mut facts = vec![format!("sizeof({}_t) == {}", t.c, l.size), format!("_Alignof({}_t) == {}", t.c, l.align)];
                for ((name, _), (offset, _)) in t.variants[0].fields.iter().zip(&l.fields) {
                    facts.push(format!("offsetof({}_t, {}) == {offset}", t.c, field_c(name)));
                }
                let _ = writeln!(out, "_Static_assert({}, \"the layout of {} (ADR 0069)\");", facts.join(" && "), t.name);
            }
            return;
        }
        let tag = ("uint32_t".to_string(), "tag".to_string());
        // A function value's entry, beside its tag (dispatch.rs).
        let id = self.prog.types.iter().position(|x| x.c == t.c).expect("a program type");
        let head: Vec<(String, String)> = std::iter::once(tag).chain(self.entry_member(id)).collect();
        let with_fields: Vec<&HVariant> = t.variants.iter().filter(|v| !v.fields.is_empty()).collect();
        if with_fields.is_empty() {
            padded_struct(out, &format!("{}_t", t.c), &head);
            return;
        }
        let mut members = Vec::new();
        for v in with_fields {
            let vt = format!("{}_{}_vt", t.c, v.c);
            padded_struct(out, &vt, &fields(v));
            members.push(format!("        struct {vt} {}_v;", v.c));
        }
        let _ = writeln!(out, "union {}_u {{\n{}\n}};", t.c, members.join("\n"));
        let members: Vec<(String, String)> = head.into_iter().chain([(format!("union {}_u", t.c), "u".into())]).collect();
        padded_struct(out, &format!("{}_t", t.c), &members);
    }

    /// The descriptor and helpers of a `T?` or an error union. Both are sum
    /// types to the runtime whose present variants have no name, so a
    /// value prints as what it holds.
    fn describe_anon(&mut self, t: &Ty) {
        let n = self.anon(t);
        let (variants, fields) = match t {
            Ty::Opt(inner) => {
                let d = self.desc(inner);
                (format!("{{ \"none\", 0, NULL }}, {{ NULL, 1, {n}_fields }}"), format!("{{ \"v\", offsetof({n}_t, v), {d} }}"))
            }
            Ty::Errs(ms) => {
                let ds: Vec<String> = ms.iter().map(|m| self.desc(m)).collect();
                let fields: Vec<String> = ds.iter().enumerate().map(|(k, d)| format!("{{ \"m{k}\", offsetof({n}_t, u.m{k}), {d} }}")).collect();
                let variants: Vec<String> = (0..ms.len()).map(|k| format!("{{ NULL, 1, &{n}_fields[{k}] }}")).collect();
                (variants.join(", "), fields.join(", "))
            }
            Ty::Tuple(ts) => {
                let fields: Vec<String> = ts.iter().enumerate().map(|(i, t)| format!("{{ \"f{i}\", offsetof({n}_t, f{i}), {} }}", self.desc(t))).collect();
                let _ = writeln!(self.statics, "static const FcField {n}_fields[] = {{ {} }};", fields.join(", "));
                let _ = writeln!(
                    self.statics,
                    "static const __attribute__((unused)) FcType {n}_ty = {{ .kind = FC_T_REC, .nfields = {}, .fields = {n}_fields, .name = NULL, .size = sizeof({n}_t), .drop = {}, .secret = {} }};",
                    ts.len(),
                    t.needs_drop(),
                    self.is_secret(t)
                );
                self.helpers(t);
                if t.ordered_in(&self.prog.types) {
                    let parts: Vec<(String, Ty)> = ts.iter().enumerate().map(|(i, t)| (format!("f{i}"), t.clone())).collect();
                    self.tuple_cmp(&n, &parts);
                }
                return;
            }
            Ty::Fail(ok, errs) => {
                // No descriptor; naming its parts makes sure they're defined.
                self.ctype(ok);
                self.ctype(&error_of(errs));
                return;
            }
            _ => unreachable!(),
        };
        let nvariants = match t {
            Ty::Errs(ms) => ms.len(),
            _ => 2,
        };
        // An error set with no members (a test's) has no variant to name its fields.
        let _ = writeln!(self.statics, "static const __attribute__((unused)) FcField {n}_fields[] = {{ {fields} }};");
        let _ = writeln!(self.statics, "static const FcVariant {n}_variants[] = {{ {variants} }};");
        let _ = writeln!(
            self.statics,
            "static const __attribute__((unused)) FcType {n}_ty = {{ .kind = FC_T_SUM, .nvariants = {nvariants}, .variants = {n}_variants, .name = {}, .size = sizeof({n}_t), .drop = {}, .secret = {}, .niche = {} }};",
            c_str(&t.name()),
            t.needs_drop(),
            self.is_secret(t),
            niche(t)
        );
        self.helpers(t);
    }

    /// Release and retain written out for the type (no descriptor walk:
    /// these run on every copy and every scope exit), and equality: written
    /// out for scalars, unmanaged records and tuples and field-free sums,
    /// otherwise through the runtime.
    pub(crate) fn helpers(&mut self, t: &Ty) {
        let n = match t {
            Ty::Record(r) | Ty::Sum(r) => r.c.clone(),
            _ => self.anon(t),
        };
        // Expand only unmanaged record/tuple trees. Bound expansion so
        // deeply nested or very wide types cannot inflate generated code.
        fn direct(g: &Gen<'_>, ty: &Ty, a: &str, b: &str, budget: &mut usize) -> Option<String> {
            *budget = budget.checked_sub(1)?;
            match ty {
                Ty::Int | Ty::Fixed(_) | Ty::Decimal(_) | Ty::Float | Ty::Bool => Some(format!("({a} == {b})")),
                Ty::Record(r) if !r.drop => {
                    let fields = &g.prog.types[r.id].variants[0].fields;
                    if fields.is_empty() { return None; }
                    fields.iter().map(|(name, ty)| {
                        let f = field_c(name);
                        direct(g, ty, &format!("{a}.{f}"), &format!("{b}.{f}"), budget)
                    }).collect::<Option<Vec<_>>>().map(|xs| xs.join(" && "))
                }
                // A field-free sum is its tag: compare tags, no runtime walk.
                Ty::Sum(r) if g.prog.types[r.id].variants.iter().all(|v| v.fields.is_empty()) => {
                    Some(format!("({a}.tag == {b}.tag)"))
                }
                // A string, array or map compares through the runtime, so
                // a niche optional (no tag) never gets here.
                Ty::Opt(inner) if !niche(ty) => {
                    let payload = direct(g, inner, &format!("{a}.v"), &format!("{b}.v"), budget)?;
                    Some(format!("(({a}.tag == {b}.tag) && ({a}.tag == 0u || ({payload})))"))
                }
                Ty::Tuple(ts) => ts.iter().enumerate().map(|(i, ty)| {
                    direct(g, ty, &format!("{a}.f{i}"), &format!("{b}.f{i}"), budget)
                }).collect::<Option<Vec<_>>>().map(|xs| xs.join(" && ")),
                _ => None,
            }
        }
        let eq = direct(self, t, "a", "b", &mut 64)
            .unwrap_or_else(|| format!("fc_val_eq(&{n}_ty, &a, &b)"));
        let rel = self.each_ref(t, |g, ty, path| g.release(ty, path));
        let ret = self.each_ref(t, |g, ty, path| format!("{path} = {};", g.retain(ty, path)));
        let _ = writeln!(
            self.statics,
            "static inline __attribute__((unused)) void {n}_rel({n}_t v) {{ (void)v;{rel} }}\n\
             static inline __attribute__((unused)) {n}_t {n}_ret({n}_t v) {{{ret} return v; }}\n\
             static inline __attribute__((unused)) bool {n}_eq({n}_t a, {n}_t b) {{ return {eq}; }}"
        );
    }

    /// `stmt` for each reference-counted part of a `v` of type `t`, by tag
    /// where the type has variants.
    fn each_ref(&self, t: &Ty, stmt: impl Fn(&Self, &Ty, &str) -> String) -> String {
        if !t.needs_drop() {
            return String::new();
        }
        if let Ty::Opt(inner) = t {
            if niche(t) {
                return format!(" if (v.v) {{ {} }}", stmt(self, inner, "v.v"));
            }
        }
        // (the tag, if the type has variants; its parts).
        let cases: Vec<(Option<String>, Parts)> = match t {
            Ty::Record(r) | Ty::Sum(r) => {
                let ht = &self.prog.types[r.id];
                ht.variants
                    .iter()
                    .enumerate()
                    .map(|(tag, v)| {
                        let parts = v.fields.iter().map(|(f, ty)| (ty.clone(), format!("v.{}", record::field_path(ht, v, f)))).collect();
                        (ht.sum.then(|| format!("{tag}u")), parts)
                    })
                    .collect()
            }
            Ty::Opt(inner) => vec![(Some("1u".into()), vec![((**inner).clone(), "v.v".into())])],
            Ty::Errs(ms) => ms.iter().enumerate().map(|(k, m)| (Some(format!("{k}u")), vec![(m.clone(), format!("v.u.m{k}"))])).collect(),
            Ty::Tuple(ts) => vec![(None, ts.iter().enumerate().map(|(i, t)| (t.clone(), format!("v.f{i}"))).collect())],
            _ => unreachable!(),
        };
        let mut out = String::new();
        let mut switch = String::new();
        for (tag, parts) in cases {
            let body: String = parts.iter().filter(|(ty, _)| ty.needs_drop()).map(|(ty, path)| format!(" {}", stmt(self, ty, path))).collect();
            match tag {
                _ if body.is_empty() => {}
                None => out.push_str(&body),
                Some(tag) => {
                    let _ = write!(switch, " case {tag}:{body} break;");
                }
            }
        }
        if !switch.is_empty() {
            let _ = write!(out, " switch (v.tag) {{{switch} default: break; }}");
        }
        out
    }
}

impl Gen<'_> {
    /// `tupN_cmp`: -1, 0 or 1, element by element, for `<` on tuples.
    /// `{n}_cmp`, comparing `parts` (C member, type) in order: a tuple's,
    /// or an ordered record's fields.
    pub(crate) fn tuple_cmp(&mut self, n: &str, parts: &[(String, Ty)]) {
        let mut body = String::new();
        for (m, t) in parts {
            let (a, b) = (format!("a.{m}"), format!("b.{m}"));
            let c = match t {
                Ty::Float => format!("fc_fcmp({a}, {b}, f, l)"),
                Ty::Str => format!("fc_str_cmp({a}, {b})"),
                Ty::Tuple(_) => format!("{}_cmp({a}, {b}, f, l)", self.anon(t)),
                Ty::Record(r) => format!("{}_cmp({a}, {b}, f, l)", r.c),
                _ => format!("({a} > {b}) - ({a} < {b})"),
            };
            let _ = write!(body, " c = {c}; if (c) return c;");
        }
        let _ = writeln!(
            self.statics,
            "static inline __attribute__((unused)) int {n}_cmp({n}_t a, {n}_t b, const char *f, int l) {{ int c; (void)f; (void)l;{body} return 0; }}"
        );
    }
}

/// `struct NAME { … }` with `fields` (C type, name) and every gap the C
/// compiler would leave declared as a `char` array (`FC_GAP`, `FC_TAIL` in
/// rt.h), zero-length where there is none, sized from `NAME_nat`, the same
/// fields laid out naturally: the offsets, size and alignment are the
/// target's own, and no byte of a value is implicit padding. GCC's SRA
/// otherwise copies a union through one member's fields and drops the
/// bytes that are that member's padding but another member's data.
pub(crate) fn padded_struct(out: &mut String, name: &str, fields: &[(String, String)]) {
    if fields.is_empty() {
        let _ = writeln!(out, "struct {name} {{ }};");
        return;
    }
    let nat = format!("{name}_nat");
    let decls: Vec<String> = fields.iter().map(|(ty, f)| format!("{ty} {f};")).collect();
    let _ = writeln!(out, "struct {nat} {{ {} }};", decls.join(" "));
    let mut body = Vec::new();
    for (i, (ty, f)) in fields.iter().enumerate() {
        body.push(format!("{ty} {f};"));
        let gap = match fields.get(i + 1) {
            Some((_, next)) => format!("FC_GAP({nat}, {f}, {next})"),
            None => format!("FC_TAIL({nat}, {f})"),
        };
        body.push(format!("char fc_pad{i}[{gap}];"));
    }
    let _ = writeln!(out, "struct {name} {{ {} }};", body.join(" "));
    let _ = writeln!(out, "_Static_assert(sizeof(struct {name}) == sizeof(struct {nat}) && _Alignof(struct {name}) == _Alignof(struct {nat}), \"{name} keeps its natural layout\");");
}
