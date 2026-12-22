//! Calls through function values with many variants (ADR 0008).
//!
//! A call through a value is a `switch` on its variant, which GCC and Clang
//! compile as a jump table once there are a handful of cases: read the
//! value's tag, read the table, jump. Where the call can't be predicted,
//! as in a router picking one of 20 handlers per request, the processor
//! waits on both reads before it knows where to go. So a type with the
//! checker's entry functions (`HType::entries`) keeps, beside the tag, a
//! pointer to its variant's entry, set when the value is made; the
//! dispatch function calls through it, one dependent read instead of two.
//! Where the C compiler sees which value it is, the call is direct and
//! inlined as before.
//!
//! The tag stays what the runtime reads to print, copy and release a
//! value, and the entry is set by the variant's constructor alone, so
//! every value made holds one. Programs without such a type get the same
//! C as before.

use super::*;

/// The C type of the entry pointer: a generic function pointer, cast back
/// to the dispatch function's type at the call.
pub(crate) const ENTRY_T: &str = "fcfn_entry_t";

/// The types whose values hold their entry, with their entries. A type
/// whose dispatch or an entry is lowered as a stackless frame (ADR 0107),
/// or has an `__into` version, keeps its `switch`.
pub(crate) fn entry_types(prog: &HProgram, resumable: &[bool], writers: &HashMap<usize, writer::Writer>) -> HashMap<usize, Vec<usize>> {
    prog.types.iter().enumerate().filter(|(_, t)| t.function).filter_map(|(id, t)| {
        let e = t.entries.as_ref()?;
        let direct = |i: &usize| !resumable.get(*i).copied().unwrap_or(true) && !writers.contains_key(i);
        (direct(&e.dispatch) && e.fns.iter().all(direct)).then(|| (id, e.fns.clone()))
    }).collect()
}

impl Gen<'_> {
    /// The member a value of type `id` holds its entry in, if it holds one.
    pub(crate) fn entry_member(&self, id: usize) -> Option<(String, String)> {
        self.entry_types.contains_key(&id).then(|| (ENTRY_T.to_string(), "call".to_string()))
    }

    /// For a variant constructor of type `id`: the statement setting the
    /// entry, after the entry's prototype is written to `statics`.
    pub(crate) fn entry_set(&mut self, id: usize, tag: usize) -> String {
        let Some(fns) = self.entry_types.get(&id) else { return String::new() };
        let f = &self.prog.fns[fns[tag]];
        let _ = writeln!(self.statics, "static __attribute__((unused)) {};", self.signature(f));
        format!(" x.call = ({ENTRY_T})&{};", fn_name(f))
    }

    /// The typedef of the entry pointer, when some type holds one.
    pub(crate) fn entry_typedef(&self) -> String {
        if self.entry_types.is_empty() {
            String::new()
        } else {
            format!("typedef void (*{ENTRY_T})(void);\n")
        }
    }

    /// Writes function `index` if it is the dispatch of a type whose
    /// values hold their entry: a call through the value's entry, which
    /// debug builds first check is its tag's (`fc_fn_entry_check`). Then
    /// the entry of the type's zero value, which is never called. Returns
    /// whether it did.
    pub(crate) fn entry_dispatch(&mut self, index: usize, f: &HFn) -> bool {
        let Some(id) = self.entry_types.keys().copied().find(|&id| self.prog.types[id].entries.as_ref().is_some_and(|e| e.dispatch == index)) else {
            return false;
        };
        self.cur_line = f.line;
        let args: Vec<String> = f.params.iter().filter(|&&p| f.locals[p].ty != Ty::Unit).map(|&p| local_name(f, p)).collect();
        let name = fn_name(f);
        let call = format!("((__typeof__(&{name})){}.call)({})", args[0], args.join(", "));
        let unit = f.ret == Ty::Unit && f.errs.is_none();
        let entries: Vec<String> = self.entry_types[&id].iter().map(|&e| format!("({ENTRY_T})&{}", fn_name(&self.prog.fns[e]))).collect();
        self.line(format!("{} {{", self.signature(f)));
        self.indent += 1;
        self.out.push_str("#ifdef FC_DEBUG\n");
        self.line(format!("static const {ENTRY_T} fc_entries[] = {{ {} }};", entries.join(", ")));
        self.line(format!("fc_fn_entry_check({0}.tag, {0}.call, fc_entries, {1}u, __func__, FC_LOC);", args[0], entries.len()));
        self.out.push_str("#endif\n");
        self.line(if unit { format!("{call};") } else { format!("return {call};") });
        self.indent -= 1;
        self.line("}");
        let trap = zero_entry(&self.prog.types[id]);
        self.line(format!("{} {{", self.signature_named(f, &trap)));
        self.indent += 1;
        for a in &args {
            self.line(format!("(void){a};"));
        }
        self.line("FC_FN_ZERO_CALLED(FC_LOC);");
        self.indent -= 1;
        self.line("}");
        true
    }

    /// The prototype of the zero value's entry of type `id`, if its values
    /// hold their entry.
    pub(crate) fn zero_entry_prototype(&self, id: usize) -> Option<String> {
        self.entry_types.get(&id)?;
        let e = self.prog.types[id].entries.as_ref()?;
        Some(format!("static __attribute__((unused)) {};", self.signature_named(&self.prog.fns[e.dispatch], &zero_entry(&self.prog.types[id]))))
    }

    /// The initializer of `t`'s zero value where it holds, inline and in
    /// its zero variant, a function value holding its entry: every such
    /// value gets the zero entry, so no value's entry is NULL.
    pub(crate) fn zero_init(&self, t: &Ty) -> Option<String> {
        match t {
            Ty::Record(r) | Ty::Sum(r) => self.zero_init_user(r.id),
            Ty::Tuple(ts) => inits(ts.iter().enumerate().filter_map(|(i, ty)| self.zero_init(ty).map(|z| format!(".f{i} = {z}")))),
            _ => None,
        }
    }

    /// `zero_init` of the program's type `id`, worked out once for each.
    pub(crate) fn zero_init_user(&self, id: usize) -> Option<String> {
        if let Some(z) = self.zero_inits.borrow().get(&id) {
            return z.clone();
        }
        let z = self.zero_init_fields(id);
        self.zero_inits.borrow_mut().insert(id, z.clone());
        z
    }

    fn zero_init_fields(&self, id: usize) -> Option<String> {
        let t = &self.prog.types[id];
        if self.entry_types.contains_key(&id) {
            return Some(format!("{{ .call = ({ENTRY_T})&{} }}", zero_entry(t)));
        }
        // A record's fields, or those of a sum's first variant (tag 0).
        let v = t.variants.first()?;
        let prefix = if t.sum { format!("u.{}_v.", v.c) } else { String::new() };
        inits(v.fields.iter().filter_map(|(n, ty)| self.zero_init(ty).map(|z| format!(".{prefix}{} = {z}", field_c(n)))))
    }
}

/// A designated initializer of `members`, if there are any.
fn inits(members: impl Iterator<Item = String>) -> Option<String> {
    let members: Vec<String> = members.collect();
    (!members.is_empty()).then(|| format!("{{ {} }}", members.join(", ")))
}

/// The name of the entry of type `t`'s zero value.
fn zero_entry(t: &HType) -> String {
    format!("{}_zero_entry", t.c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five functions of one type, one reading a local.
    const FIVE: &str = "fn inc(x: int) -> int = x + 1\nfn dbl(x: int) -> int = x * 2\nfn neg(x: int) -> int = -x\n\
        fn sq(x: int) -> int = x * x\nfn main() {\n    k = 3\n    fs: [fn(int) -> int] = [inc, dbl, neg, sq, x => x + k]\n\
        mut t = 0\n    for f in fs { t += f(5) }\n    print(t)\n}\n";

    fn program() -> HProgram {
        let (ast, errors) = fastc_syntax::parse(FIVE);
        assert!(errors.is_empty(), "{errors:?}");
        fastc_check::check(&ast, &fastc_syntax::SourceFile::new("five.fc", FIVE.to_owned())).unwrap()
    }

    /// No program makes a dispatch or an entry into an `__into` writer
    /// today (their bodies are a `match` or an inlined body), so this is
    /// the selection itself: a dispatch or an entry with an `__into`
    /// version, or lowered as a stackless frame, keeps the type's `switch`.
    #[test]
    fn a_writer_or_a_frame_keeps_the_switch() {
        let prog = program();
        let (id, e) = prog.types.iter().enumerate().find_map(|(i, t)| t.entries.as_ref().map(|e| (i, e.clone()))).expect("entries");
        let direct = vec![false; prog.fns.len()];
        assert_eq!(entry_types(&prog, &direct, &HashMap::new()).get(&id), Some(&e.fns));
        for f in std::iter::once(e.dispatch).chain(e.fns.iter().copied()) {
            let writers = HashMap::from([(f, writer::Writer::Result)]);
            assert!(entry_types(&prog, &direct, &writers).is_empty(), "an `__into` version of function {f}");
            let mut resumable = direct.clone();
            resumable[f] = true;
            assert!(entry_types(&prog, &resumable, &HashMap::new()).is_empty(), "a frame for function {f}");
        }
    }
}
