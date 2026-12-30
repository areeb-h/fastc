//! Calls to C functions from `extern` blocks (ADR 0042).

use super::*;

impl Gen<'_> {
    /// `name(args…)` through the header's own prototype, or a constant's
    /// value. A `cstr` argument is borrowed for the call, a buffer is passed
    /// as its data and length, and a handle as what it holds. `out`
    /// handles become results after the return value.
    pub(crate) fn extern_call(&mut self, idx: usize, args: &[HExpr], ty: &Ty) -> V {
        let f = self.prog.externs[idx].clone();
        if self.frame_mode && f.name == fastc_check::suspension::SLEEP_SHIM && !f.konst {
            return self.suspending_sleep(args);
        }
        if f.konst {
            let c = self.ctype(ty);
            return self.materialize(ty, format!("({c})({})", f.name), false);
        }
        let mut args = args.iter();
        let (mut cargs, mut after, mut outs) = (Vec::new(), Vec::new(), Vec::new());
        for p in &f.params {
            if p.kind == CKind::Out {
                let t = self.tmp();
                let h = &self.prog.handles[handle_of(&p.ty)];
                self.line(format!("{} {t} = {};", h.repr, if h.int { "-1" } else { "NULL" }));
                cargs.push(format!("&{t}"));
                outs.push((t, p.ty.clone()));
                continue;
            }
            let a = args.next().expect("the checker matched arguments to parameters");
            if p.kind == CKind::BytesMut {
                let HExprKind::Local(local) = a.kind else { unreachable!("a mut buffer argument is a local") };
                let place = Place { local, path: Vec::new() };
                let idx = self.place_indices(&place);
                let (lv, _) = self.place_walk(&place, &idx);
                self.line(format!("fc_arr_unique(&({lv}));"));
                cargs.push(format!("(void *)({lv})->data"));
                cargs.push(format!("(size_t)({lv})->len"));
                continue;
            }
            let v = self.expr(a);
            match p.kind {
                CKind::Cstr => {
                    let t = self.tmp();
                    self.line(format!("const char *{t} = fc_cstr_borrow({}, FC_LOC);", v.c));
                    after.push(format!("fc_cstr_done({}, {t});", v.c));
                    cargs.push(t);
                }
                CKind::Bytes => {
                    cargs.push(format!("(const void *)({})->data", v.c));
                    cargs.push(format!("(size_t)({})->len", v.c));
                }
                CKind::Handle => {
                    let h = &self.prog.handles[handle_of(&p.ty)];
                    cargs.push(format!("({})({})->v.{}", h.repr, v.c, if h.int { "i" } else { "p" }));
                }
                _ => cargs.push(format!("({})({})", p.c, v.c)),
            }
        }
        let call = format!("{}({})", f.name, cargs.join(", "));
        // C may wait, write to stdout or stderr itself, or fork: stdout's
        // pending lines go first (ADR 0081). A function that only reads does
        // none of it, and in a `par` worker the flush would race with the
        // other threads' and print lines twice.
        if !fastc_check::hir::only_reads(&f) {
            self.line("fc_out_sync();");
        }
        let mut parts = Vec::new();
        match &f.ret {
            None => self.line(format!("{call};")),
            Some(ret) => {
                let raw = self.tmp();
                self.line(format!("{} {raw} = {call};", ret.c));
                parts.push((raw, ret.clone()));
            }
        }
        for line in after {
            self.line(line);
        }
        let mut owned: Vec<String> = parts.into_iter().map(|(raw, ret)| match ret.kind {
            CKind::Cstr => self.string_result(&ret.ty, &raw, &f.name),
            CKind::Handle => self.handle_result(&ret.ty, &raw, &f.name),
            _ => format!("({}){raw}", self.ctype(&ret.ty)),
        }).collect();
        for (t, out_ty) in outs {
            let v = self.handle_result(&out_ty, &t, &f.name);
            owned.push(v);
        }
        match owned.len() {
            0 => V::plain("/* nothing */"),
            1 => self.materialize(ty, owned.remove(0), true),
            _ => {
                let inits: Vec<String> = owned.iter().enumerate().map(|(i, c)| format!(".f{i} = {c}")).collect();
                self.materialize(ty, format!("({}){{ {} }}", self.ctype(ty), inits.join(", ")), true)
            }
        }
    }

    /// A string C returned, copied into an owned `[byte]`, or `[byte]?`
    /// when NULL is allowed.
    fn string_result(&mut self, ty: &Ty, raw: &str, callee: &str) -> String {
        let Ty::Opt(_) = ty else {
            let msg = c_str(&format!("`{callee}` returned NULL where it was declared to return a string"));
            self.line(format!("if (!{raw}) fc_panic(FC_LOC, {msg});"));
            return format!("fc_cstr_bytes({raw}, FC_LOC)");
        };
        let (t, ct) = (self.tmp(), self.ctype(ty));
        self.line(format!("{ct} {t} = {};", self.zero(ty)));
        let some = self.opt_some(ty, &format!("fc_cstr_bytes({raw}, FC_LOC)"));
        self.line(format!("if ({}) {t} = {some};", bare(raw)));
        t
    }

    /// A new handle owning what C returned, or `none` for NULL (or a
    /// negative integer) when the type is optional; otherwise that panics.
    fn handle_result(&mut self, ty: &Ty, raw: &str, callee: &str) -> String {
        let h = self.prog.handles[handle_of(ty)].clone();
        let absent = if h.int { format!("{raw} < 0") } else { format!("{raw} == NULL") };
        if !matches!(ty, Ty::Opt(_)) {
            let msg = c_str(&format!("`{callee}` returned no {} where it was declared to return one", h.name));
            self.line(format!("if ({}) fc_panic(FC_LOC, {msg});", bare(&absent)));
        }
        let t = self.tmp();
        let (field, cast) = if h.int { ("i", "i64") } else { ("p", "void *") };
        self.line(format!("FcHandle *{t} = NULL;"));
        self.line(format!("if (!({absent})) {{ {t} = fc_handle_new({}, {}_close); {t}->v.{field} = ({cast}){raw}; }}",
            c_str(&h.name), h.c));
        match ty {
            Ty::Opt(_) => format!("({}){{ .tag = {t} != NULL, .v = {t} }}", self.ctype(ty)),
            _ => t,
        }
    }
}

/// The handle a `Db` or `Db?` names.
fn handle_of(ty: &Ty) -> usize {
    match ty {
        Ty::Handle(r) => r.id,
        Ty::Opt(t) => handle_of(t),
        _ => unreachable!("a handle parameter has a handle type"),
    }
}

/// Each handle type's descriptor, and its close function's prototype; the
/// close functions themselves come last, with the checks.
pub(crate) fn handle_defs(prog: &HProgram) -> String {
    let mut out = String::new();
    for h in &prog.handles {
        out.push_str(&format!("static void {}_close(FcHandle *h) __attribute__((unused));
", h.c));
        out.push_str(&format!("static const FcType {}_ty __attribute__((unused)) = {{ .kind = FC_T_HANDLE, .name = {}, .drop = true }};
",
            h.c, c_str(&h.name)));
    }
    out
}

/// What the generated C needs before the runtime header for a program's C
/// functions:
/// - one `// fastc-link: lib` line per library, which the native build
///   turns into `-l` flags;
/// - one `// fastc-extern: name header path:line` line per C function and
///   constant, and one `// fastc-drop: close handle header path:line` per
///   handle, so a failed compile can be reported at the declaration;
/// - each header once.
///
/// The driver reads the `// fastc-` lines only while nothing else has
/// come (`header_lines`), so they are first in the file; `defaults`,
/// std.log's from the project's `[log]`, follow them, before the shims.
pub(crate) fn extern_prelude(prog: &HProgram, defaults: &str) -> String {
    let mut out = String::new();
    // std.par's runtime (ADR 0117): the driver compiles the runtime with
    // FC_PAR and links its pool for this program only.
    if prog.shims.iter().any(|s| s.contains("\n#include \"fastc/par.h\"\n")) {
        out.push_str("// fastc-runtime: par\n");
    }
    for lib in &prog.links {
        out.push_str(&format!("// fastc-link: {lib}\n"));
    }
    if prog.externs.is_empty() && prog.handles.is_empty() {
        return out;
    }
    for e in &prog.externs {
        out.push_str(&format!("// fastc-extern: {} {} {}:{}\n", e.name, e.header, e.path, e.line));
    }
    for h in &prog.handles {
        out.push_str(&format!("// fastc-drop: {} {} {} {}:{}\n", h.drop, h.name, h.header, h.path, h.line));
    }
    let mut headers: Vec<&str> = prog.externs.iter().map(|e| e.header.as_str())
        .chain(prog.handles.iter().map(|h| h.header.as_str())).collect();
    headers.sort_unstable();
    headers.dedup();
    out.push_str(defaults);
    out.push_str("#include <sys/types.h>\n");
    for h in headers {
        out.push_str(&format!("#include <{h}>\n"));
    }
    for shim in &prog.shims {
        out.push_str(shim);
    }
    if prog.shims.iter().any(|s| s.contains("fastc_database_index")) {
        out.push_str(&database_table(&prog.databases));
    }
    out
}

/// The facts std.sqlite's shim declares, for each database (ADR 0083
/// sections 2, 7 and 12).
fn database_table(databases: &[DatabaseFacts]) -> String {
    let mut out = String::new();
    for (i, d) in databases.iter().enumerate() {
        if d.migrations.is_empty() {
            continue;
        }
        let _ = writeln!(out, "static const struct fastc_migration fastc_migrations_{i}[] = {{");
        for m in &d.migrations {
            let _ = writeln!(out, "    {{ {}, {}, {}, {} }},", m.version, c_str(&m.name), c_str(&m.sha256), c_str(&m.text));
        }
        out.push_str("};\n");
    }
    out.push_str("const struct fastc_database fastc_databases[] = {\n");
    for (i, d) in databases.iter().enumerate() {
        let migration = if d.migrations.is_empty() { "NULL".to_string() } else { format!("fastc_migrations_{i}") };
        let _ = writeln!(out, "    {{ {}, {}, {}, {}, {}, {migration}, {}, {} }},", c_str(&d.name), c_str(d.engine.name()), d.minimum, i32::from(d.exclusive),
            d.migrations.len(), c_str(&d.fingerprint), c_str(&d.fingerprint_sql));
    }
    let _ = writeln!(out, "}};\nconst int fastc_database_total = {};", databases.len());
    out
}

/// The C types a header may use for one boundary type: each declared
/// function's prototype must be one of their combinations.
fn spellings(p: &CType, prog: &HProgram) -> Vec<Vec<String>> {
    let one = |c: &str| vec![vec![c.to_string()]];
    match p.kind {
        CKind::Bytes => vec![["const void *", "const char *", "const unsigned char *"].map(String::from).to_vec(), vec!["size_t".into()]],
        CKind::BytesMut => vec![["void *", "char *", "unsigned char *"].map(String::from).to_vec(), vec!["size_t".into()]],
        CKind::Out => one(&format!("{} *", prog.handles[handle_of(&p.ty)].repr)),
        _ => one(&p.c),
    }
}

/// The header checks (ADR 0042, section 5), at the end of the generated C.
/// Each sits behind a `#line` naming its function, so a failure names it;
/// at the end of the file, that `#line` affects nothing after it.
/// - A function's type must be one of the prototypes its declaration
///   allows, tested with `_Generic`.
/// - A constant's type must be the declared one.
/// - Each handle's close function calls its destructor, with incompatible
///   pointer types made an error.
pub(crate) fn extern_checks(prog: &HProgram) -> String {
    if prog.externs.is_empty() && prog.handles.is_empty() {
        return String::new();
    }
    let mut out = String::from("\n");
    let long = |t: &CType| t.c.ends_with("long");
    if prog.externs.iter().any(|e| e.params.iter().chain(&e.ret).any(long)) {
        out.push_str("_Static_assert(sizeof(long) == 8, \"fastc maps c_long to a 64-bit int, which needs LP64\");\n");
    }
    for e in &prog.externs {
        out.push_str(&format!("#line 1 \"fastc-extern-check:{}\"\n", e.name));
        if e.konst {
            let ty = e.ret.as_ref().map_or("int", |r| r.c.as_str());
            out.push_str(&format!("_Static_assert(_Generic(({}), {ty}: 1, default: 0), \"fastc-extern: {}\");\n", e.name, e.name));
            continue;
        }
        let mut positions: Vec<Vec<String>> = e.params.iter().flat_map(|p| spellings(p, prog)).collect();
        if positions.is_empty() {
            positions.push(vec!["void".into()]);
        }
        let rets: Vec<String> = match &e.ret {
            None => vec!["void".into()],
            // A string C returns is only read, so `char *` matches as well.
            Some(r) if r.kind == CKind::Cstr => vec!["const char *".into(), "char *".into()],
            Some(r) => vec![r.c.clone()],
        };
        let mut prototypes: Vec<String> = Vec::new();
        for ret in &rets {
            let mut lists: Vec<Vec<&str>> = vec![Vec::new()];
            for alternatives in &positions {
                lists = lists.iter().flat_map(|l| alternatives.iter().map(move |a| {
                    let mut next = l.clone();
                    next.push(a.as_str());
                    next
                })).collect();
            }
            prototypes.extend(lists.into_iter().map(|l| format!("{ret} (*)({}): 1", l.join(", "))));
        }
        out.push_str(&format!("_Static_assert(_Generic(&{}, {}, default: 0), \"fastc-extern: {}\");\n",
            e.name, prototypes.join(", "), e.name));
    }
    if !prog.handles.is_empty() {
        out.push_str("#pragma GCC diagnostic error \"-Wincompatible-pointer-types\"\n");
        out.push_str("#pragma GCC diagnostic error \"-Wint-conversion\"\n");
    }
    for h in &prog.handles {
        out.push_str(&format!("#line 1 \"fastc-drop-check:{}\"\n", h.name));
        let field = if h.int { "i" } else { "p" };
        out.push_str(&format!("static void {}_close(FcHandle *h) {{ {}(({})h->v.{field}); }}\n", h.c, h.drop, h.repr));
    }
    out
}
