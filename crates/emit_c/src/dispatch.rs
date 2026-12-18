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
    /// values hold their entry: a call through the value's entry. Returns
    /// whether it did.
    pub(crate) fn entry_dispatch(&mut self, index: usize, f: &HFn) -> bool {
        if !self.entry_types.keys().any(|&id| self.prog.types[id].entries.as_ref().is_some_and(|e| e.dispatch == index)) {
            return false;
        }
        let args: Vec<String> = f.params.iter().filter(|&&p| f.locals[p].ty != Ty::Unit).map(|&p| local_name(f, p)).collect();
        let name = fn_name(f);
        let call = format!("((__typeof__(&{name})){}.call)({})", args[0], args.join(", "));
        let unit = f.ret == Ty::Unit && f.errs.is_none();
        self.line(format!("{} {{", self.signature(f)));
        self.indent += 1;
        self.line(if unit { format!("{call};") } else { format!("return {call};") });
        self.indent -= 1;
        self.line("}");
        true
    }
}
