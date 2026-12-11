//! Calls to C functions from `extern` blocks (ADR 0042).

use super::*;

impl Gen<'_> {
    /// `name(args…)` through the header's own prototype. A `cstr` argument
    /// is borrowed for the call; a `cstr` result is copied into `[byte]`.
    pub(crate) fn extern_call(&mut self, idx: usize, args: &[HExpr], ty: &Ty) -> V {
        let f = self.prog.externs[idx].clone();
        let vals: Vec<V> = args.iter().map(|a| self.expr(a)).collect();
        let mut cargs = Vec::new();
        let mut after = Vec::new();
        for (v, p) in vals.iter().zip(&f.params) {
            if p.cstr {
                let t = self.tmp();
                self.line(format!("const char *{t} = fc_cstr_borrow({}, FC_LOC);", v.c));
                after.push(format!("fc_cstr_done({}, {t});", v.c));
                cargs.push(t);
            } else {
                cargs.push(format!("({})({})", p.c, v.c));
            }
        }
        let call = format!("{}({})", f.name, cargs.join(", "));
        let Some(ret) = &f.ret else {
            self.line(format!("{call};"));
            for line in after {
                self.line(line);
            }
            return V::plain("/* nothing */");
        };
        let raw = self.tmp();
        self.line(format!("{} {raw} = {call};", ret.c));
        for line in after {
            self.line(line);
        }
        if ret.cstr {
            self.materialize(ty, format!("fc_cstr_bytes({raw}, FC_LOC)"), true)
        } else {
            let c = self.ctype(ty);
            self.materialize(ty, format!("({c}){raw}"), false)
        }
    }
}

/// What the generated C needs before the runtime header for a program's C
/// functions:
/// - one `// fastc-link: lib` line per library, which the native build
///   turns into `-l` flags;
/// - one `// fastc-extern: name header path:line` line per function, so a
///   failed compile can be reported at the declaration;
/// - each header once.
pub(crate) fn extern_prelude(prog: &HProgram) -> String {
    let mut out = String::new();
    for lib in &prog.links {
        out.push_str(&format!("// fastc-link: {lib}\n"));
    }
    if prog.externs.is_empty() {
        return out;
    }
    for e in &prog.externs {
        out.push_str(&format!("// fastc-extern: {} {} {}:{}\n", e.name, e.header, e.path, e.line));
    }
    let mut headers: Vec<&str> = prog.externs.iter().map(|e| e.header.as_str()).collect();
    headers.sort_unstable();
    headers.dedup();
    out.push_str("#include <sys/types.h>\n");
    for h in headers {
        out.push_str(&format!("#include <{h}>\n"));
    }
    out
}

/// One check per C function that the header's prototype is the declared
/// one (ADR 0042, section 5), at the end of the generated C. Each is a
/// pointer of the declared type initialized with the real function, with
/// incompatible pointer types made an error. Each sits behind a `#line`
/// naming its function, so a failure names it; at the end of the file, that
/// `#line` affects nothing after it.
pub(crate) fn extern_checks(prog: &HProgram) -> String {
    if prog.externs.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n#pragma GCC diagnostic error \"-Wincompatible-pointer-types\"\n\
#ifdef __clang__\n#pragma clang diagnostic error \"-Wincompatible-function-pointer-types\"\n#endif\n");
    let long = |t: &CType| t.c.ends_with("long");
    if prog.externs.iter().any(|e| e.params.iter().chain(&e.ret).any(long)) {
        out.push_str("_Static_assert(sizeof(long) == 8, \"fastc maps c_long to a 64-bit int, which needs LP64\");\n");
    }
    for e in &prog.externs {
        let params = if e.params.is_empty() { "void".to_string() } else {
            e.params.iter().map(|p| p.c).collect::<Vec<_>>().join(", ")
        };
        out.push_str(&format!("#line 1 \"fastc-extern-check:{}\"\n", e.name));
        let ret = match &e.ret {
            None => "void".to_string(),
            // A string C returns is only read, so `char *` matches as well.
            Some(r) if r.cstr => {
                // The call isn't evaluated; its arguments only need the right types,
                // and a string argument isn't NULL so `nonnull` stays quiet.
                let dummies = e.params.iter().map(|p| if p.cstr { "\"\"".to_string() } else { format!("({})0", p.c) })
                    .collect::<Vec<_>>().join(", ");
                let result = format!("__typeof__({}({dummies}))", e.name);
                out.push_str(&format!("_Static_assert(__builtin_types_compatible_p({result}, const char *) \
|| __builtin_types_compatible_p({result}, char *), \"a string result\");\n"));
                result
            }
            Some(r) => r.c.to_string(),
        };
        out.push_str(&format!("static {ret} (*const fc_extern_check_{0})({params}) __attribute__((unused)) = {0};\n", e.name));
    }
    out
}
