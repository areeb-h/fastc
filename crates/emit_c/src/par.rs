//! std.par's calls (ADR 0117, slices P0 and P1).
//!
//! The checker lifted each work function into a function of its own
//! (`par_lift`), whose parameters are the lambda's, then the values it
//! captures; a call's work argument is a `Call` of it with the captures.
//! For each call this writes, into `par_defs` (after the prototypes), an
//! environment struct and a chunk function running units `[lo, hi)` of the
//! job, and at the call: the result allocated before the fork, the
//! environment, `fc_par_run` and the failure, if one was recorded. A
//! program with no `par` call gets none of this, so its C is unchanged.
//!
//! What workers share: the environment (read only), the input array (read
//! only: the caller is blocked in the call, so nothing changes it) and the
//! result array, of which each unit writes its own elements. They allocate
//! nothing and touch no count: the checker refused worker bodies that
//! would (section 4), and their loops read arrays without snapshots.

use super::*;

/// A work function: the lifted function and the values it captures.
struct Work<'e> {
    func: usize,
    caps: &'e [HExpr],
    /// The captures' fields in the environment.
    fields: Vec<String>,
}

impl Gen<'_> {
    pub(crate) fn par_call(&mut self, op: ParOp, args: &[HExpr], ty: &Ty) -> V {
        if op == ParOp::Sum {
            return self.par_sum(&args[0], &args[2], ty);
        }
        let k = self.par_count;
        self.par_count += 1;
        let (ok, errs) = match ty {
            Ty::Fail(ok, errs) => ((**ok).clone(), Some(errs.clone())),
            t => (t.clone(), None),
        };
        let at = |i: usize| -> (usize, Work<'_>) {
            let HExprKind::Call(func, caps) = &args[i].kind else { unreachable!("par_lift: a work function is a call of its lifted function") };
            (i, Work { func: *func, caps, fields: Vec::new() })
        };
        let (places, mut works): (Vec<usize>, Vec<Work<'_>>) = match op {
            ParOp::Map | ParOp::MapIndexed | ParOp::Tabulate => vec![at(1)],
            ParOp::Reduce => vec![at(2)],
            ParOp::MapReduce => vec![at(2), at(3)],
            ParOp::Sum => unreachable!(),
        }.into_iter().unzip();
        // The arguments are read in order, and a value that a later argument
        // must follow (one changing a `mut` variable, say the input) is held
        // in a temporary first, so the call sees it from before the change:
        // the input's length and elements are then the same array's.
        let held = |g: &mut Self, v: V, e: &HExpr, from: usize| -> V {
            if args[from..].iter().any(|l| g.must_follow(e, l)) { g.snapshot(v, e) } else { v }
        };
        // The environment: the input, then what the call needs, then the captures.
        let mut fields: Vec<(String, String)> = Vec::new();
        let mut inits: Vec<(String, String)> = Vec::new();
        let elem = match &args[0].ty {
            Ty::Array(t) => Some((**t).clone()),
            _ => None,
        };
        let input = self.expr(&args[0]);
        let input = held(self, input, &args[0], 1);
        let n = self.tmp();
        match elem {
            Some(_) => {
                fields.push(("FcArr *".into(), "in".into()));
                inits.push(("in".into(), input.c.clone()));
                self.line(format!("int64_t {n} = (int64_t)({})->len;", input.c));
            }
            None => {
                self.line(format!("int64_t {n} = {};", input.c));
                self.line(format!("if ({n} < 0) fc_panic(FC_LOC, \"par.tabulate needs a count of 0 or more, not %lld\", (long long){n});"));
            }
        }
        fields.push(("int64_t".into(), "n".into()));
        inits.push(("n".into(), n.clone()));
        let reduction = matches!(op, ParOp::Reduce | ParOp::MapReduce);
        // A reduction's identity and leaf size (section 3.2).
        let (chunk, leaves) = (self.tmp(), self.tmp());
        if reduction {
            let id = self.expr(&args[1]);
            let id = held(self, id, &args[1], 2);
            fields.push((self.ctype(&ok), "id".into()));
            inits.push(("id".into(), id.c));
        }
        for (j, w) in works.iter_mut().enumerate() {
            for (m, cap) in w.caps.iter().enumerate() {
                if cap.ty == Ty::Unit {
                    continue;
                }
                let v = self.expr(cap);
                let v = held(self, v, cap, places[j] + 1);
                let name = format!("w{j}_{m}");
                fields.push((self.ctype(&cap.ty), name.clone()));
                inits.push((name.clone(), v.c));
                w.fields.push(name);
            }
            self.referenced_functions.insert(w.func);
        }
        // `chunk:` and `threads:`, the last two arguments, read after the
        // work functions: a reduction's leaf size, or a shape-preserving
        // call's fewest elements per piece, and the most threads.
        let (chunk_given, chunk_value) = self.par_optional(&args[args.len() - 2]);
        let chunk_literal = matches!(args[args.len() - 2].kind, HExprKind::None | HExprKind::Some(_));
        let (threads_given, threads_value) = self.par_optional(&args[args.len() - 1]);
        let limit = self.tmp();
        let (cutoff, min_grain) = if reduction {
            self.line(format!("int64_t {chunk} = fc_par_chunk({n}, {chunk_given}, {chunk_value}, {}, FC_LOC);", c_str(op.name())));
            self.line(format!("int64_t {leaves} = {n} / {chunk} + ({n} % {chunk} != 0);"));
            fields.push(("int64_t".into(), "c".into()));
            inits.push(("c".into(), chunk.clone()));
            // Without `chunk:`, fewer than FC_PAR_MAP_CUTOFF elements run on
            // the calling thread; with it, fewer than two leaves.
            let cutoff = match (chunk_literal, chunk_given.as_str()) {
                (true, "true") => "2".to_string(),
                (true, _) => format!("{n} < FC_PAR_MAP_CUTOFF ? INT64_MAX : 2"),
                (false, g) => format!("({g}) || {n} >= FC_PAR_MAP_CUTOFF ? 2 : INT64_MAX"),
            };
            (cutoff, "0".to_string())
        } else {
            self.line(format!("int64_t {chunk} = fc_par_grain({chunk_given}, {chunk_value}, {}, FC_LOC);", c_str(op.name())));
            (format!("fc_par_map_cutoff({chunk})"), chunk.clone())
        };
        self.line(format!("int {limit} = fc_par_limit({threads_given}, {threads_value}, {}, FC_LOC);", c_str(op.name())));
        // The result (or a reduction's leaf values), allocated here.
        let (made, units) = if reduction {
            (Ty::Array(Box::new(ok.clone())), leaves.clone())
        } else {
            (ok.clone(), n.clone())
        };
        let Ty::Array(out_elem) = &made else { unreachable!("checker: par.map's result is an array") };
        let out = self.tmp();
        let d = self.desc(out_elem);
        self.line(format!("FcArr *{out} = fc_arr_new({d}, (usize){units});"));
        self.line(format!("{out}->len = (usize){units};"));
        fields.push(("FcArr *".into(), "out".into()));
        inits.push(("out".into(), out.clone()));
        let env_t = format!("fc_par_env_{k}");
        let chunk_fn = format!("fc_par_chunk_{k}");
        self.par_chunk(op, &chunk_fn, &env_t, &fields, elem.as_ref(), out_elem, &works, errs.as_deref());
        let (env, job, err) = (self.tmp(), self.tmp(), self.tmp());
        let init: Vec<String> = inits.iter().map(|(f, v)| format!(".{f} = {v}")).collect();
        self.line(format!("{env_t} {env} = {{ {} }};", init.join(", ")));
        let (err_at, err_size) = match &errs {
            Some(errs) => {
                let et = self.ctype(&error_of(errs));
                self.line(format!("{et} {err};"));
                (format!("&{err}"), format!("sizeof {err}"))
            }
            None => ("NULL".to_string(), "0".to_string()),
        };
        self.line(format!("FcParJob {job} = {{ .fn = {chunk_fn}, .env = &{env}, .units = {units}, .scale = {}, .cutoff = {cutoff}, .min_grain = {min_grain}, .threads = {limit}, .err = {err_at}, .err_size = {err_size} }};",
            if reduction { chunk.as_str() } else { "1" }));
        self.line(format!("fc_par_run(&{job});"));
        // A panic is raised here, as the sequential program raises it.
        let kind = self.tmp();
        self.line(format!("int {kind} = fc_par_result(&{job});"));
        let result = self.tmp();
        if errs.is_some() {
            self.line(format!("{} {result};", self.ctype(ty)));
            self.line(format!("if ({kind} == FC_PAR_ERROR) {{"));
            self.line(format!("    {}", self.release(&made, &out)));
            self.line(format!("    {result} = ({}){{ .tag = 1u, .u.err = {err} }};", self.ctype(ty)));
            self.line("} else {");
        } else {
            self.line(format!("(void){kind};"));
        }
        self.indent += 1;
        let (value, bad) = if reduction {
            let (v, bad) = self.par_tree(&works[works.len() - 1], &env, &out, &leaves, &ok, errs.as_deref(), &result, ty);
            (v, Some(bad))
        } else {
            (out.clone(), None)
        };
        if errs.is_some() {
            // A failing combine has set the result already.
            let unless = bad.map(|b| format!("if (!{b}) ")).unwrap_or_default();
            self.line(format!("{unless}{result} = ({}){{ .tag = 0u, .u.ok = {value} }};", self.ctype(ty)));
        }
        self.indent -= 1;
        match errs {
            Some(_) => {
                self.line("}");
                V::plain(result)
            }
            None if reduction => V::plain(value),
            None => self.materialize(ty, value, true),
        }
    }

    /// The chunk function and environment of call `name`, into `par_defs`.
    #[allow(clippy::too_many_arguments)]
    fn par_chunk(&mut self, op: ParOp, name: &str, env_t: &str, fields: &[(String, String)], elem: Option<&Ty>, out_elem: &Ty,
        works: &[Work<'_>], errs: Option<&[Ty]>) {
        let saved = (std::mem::take(&mut self.out), self.indent);
        self.indent = 0;
        self.line("typedef struct {");
        for (t, f) in fields {
            self.line(format!("    {t}{}{f};", if t.ends_with('*') { "" } else { " " }));
        }
        self.line(format!("}} {env_t};"));
        self.line(format!("static void {name}(void *fc_e, const FcParPiece *fc_p) {{"));
        self.indent = 1;
        self.line(format!("{env_t} *fc_env = fc_e;"));
        let ot = self.ctype(out_elem);
        self.line(format!("{ot} *fc_out = ({ot} *)fc_env->out->data;"));
        let x = elem.map(|t| {
            let et = self.ctype(t);
            self.line(format!("{et} const *fc_in = ({et} const *)fc_env->in->data;"));
            "fc_in[fc_i]".to_string()
        });
        // Reductions read `fc_in[fc_j]`.
        let fail = "fc_par_fail(fc_p, &{E}); return;";
        match op {
            ParOp::Map | ParOp::MapIndexed | ParOp::Tabulate => {
                self.line("for (int64_t fc_i = fc_p->lo; fc_i < fc_p->hi; fc_i++) {");
                self.indent += 1;
                self.line(format!("if (((fc_i - fc_p->lo) & {}) == 0 && fc_par_stop(fc_p, fc_i)) return;", CHECK_MASK));
                let lead = match op {
                    ParOp::Map => vec![x.clone().unwrap()],
                    ParOp::MapIndexed => vec!["fc_i".to_string(), x.clone().unwrap()],
                    _ => vec!["fc_i".to_string()],
                };
                let v = self.par_apply(&works[0], lead, "fc_env->", errs, fail);
                self.line(format!("fc_out[fc_i] = {v};"));
            }
            ParOp::Reduce | ParOp::MapReduce => {
                self.line("for (int64_t fc_i = fc_p->lo; fc_i < fc_p->hi; fc_i++) {");
                self.indent += 1;
                // Leaf `fc_i`: elements [fc_i * c, min(n, fc_i * c + c)), folded from the identity.
                self.line("int64_t fc_lo = fc_i * fc_env->c;");
                self.line("int64_t fc_hi = fc_env->n - fc_lo < fc_env->c ? fc_env->n : fc_lo + fc_env->c;");
                self.line(format!("{ot} fc_acc = fc_env->id;"));
                self.line("for (int64_t fc_j = fc_lo; fc_j < fc_hi; fc_j++) {");
                self.indent += 1;
                self.line(format!("if (((fc_j - fc_lo) & {}) == 0 && fc_par_stop(fc_p, fc_j)) return;", CHECK_MASK));
                let item = "fc_in[fc_j]".to_string();
                let item = if op == ParOp::MapReduce { self.par_apply(&works[0], vec![item], "fc_env->", errs, fail) } else { item };
                let combine = works.last().unwrap();
                let v = self.par_apply(combine, vec!["fc_acc".into(), item], "fc_env->", errs, fail);
                self.line(format!("fc_acc = {v};"));
                self.indent -= 1;
                self.line("}");
                self.line("fc_out[fc_i] = fc_acc;");
            }
            ParOp::Sum => unreachable!(),
        }
        self.indent -= 1;
        self.line("}");
        self.indent = 0;
        self.line("}");
        let made = std::mem::replace(&mut self.out, saved.0);
        self.indent = saved.1;
        self.par_defs.push_str(&made);
    }

    /// A call of work function `w` with `lead` and its captures (read
    /// through `env`, `fc_env->` or `env.`), as a C value; when it can fail,
    /// a failure runs `fail` with `{E}` naming the error as one of `errs`.
    fn par_apply(&mut self, w: &Work<'_>, lead: Vec<String>, env: &str, errs: Option<&[Ty]>, fail: &str) -> String {
        let f = &self.prog.fns[w.func];
        let name = fn_name(f);
        let own = f.params.len() - w.caps.len();
        let mut args: Vec<String> = f.params[..own].iter().zip(lead)
            .filter(|(&p, _)| f.locals[p].ty != Ty::Unit).map(|(_, a)| a).collect();
        args.extend(w.fields.iter().map(|c| format!("{env}{c}")));
        let call = format!("{name}({})", args.join(", "));
        let Some(from) = f.errs.clone() else { return call };
        let to = errs.expect("checker: a failing work function makes the call fail");
        let res = self.ctype(&Ty::Fail(Box::new(f.ret.clone()), from.clone()));
        let r = self.tmp();
        self.line(format!("{res} {r} = {call};"));
        self.line(format!("if ({r}.tag != 0u) {{"));
        self.indent += 1;
        let e = self.convert_err(&format!("{r}.u.err"), &from, to);
        let et = self.ctype(&error_of(to));
        let named = self.tmp();
        self.line(format!("{et} {named} = {e};"));
        self.line(fail.replace("{E}", &named));
        self.indent -= 1;
        self.line("}");
        format!("{r}.u.ok")
    }

    /// After the join: a reduction's leaf values `part` combined in
    /// section 3.2's tree, on the calling thread. A failing combine sets
    /// `result` to its error and the flag returned with the value.
    #[allow(clippy::too_many_arguments)]
    fn par_tree(&mut self, combine: &Work<'_>, env: &str, part: &str, leaves: &str, ok: &Ty, errs: Option<&[Ty]>, result: &str, ty: &Ty) -> (String, String) {
        let ot = self.ctype(ok);
        let (len, i, v, bad) = (self.tmp(), self.tmp(), self.tmp(), self.tmp());
        self.line(format!("{ot} *{v}_p = ({ot} *){part}->data;"));
        self.line(format!("int64_t {len} = {leaves};"));
        self.line(format!("bool {bad} = false;"));
        self.line(format!("while ({len} > 1 && !{bad}) {{"));
        self.indent += 1;
        self.line(format!("for (int64_t {i} = 0; {i} < {len} / 2; {i}++) {{"));
        self.indent += 1;
        let fail = format!("{result} = ({}){{ .tag = 1u, .u.err = {{E}} }}; {bad} = true; break;", self.ctype(ty));
        let c = self.par_apply(combine, vec![format!("{v}_p[2 * {i}]"), format!("{v}_p[2 * {i} + 1]")], &format!("{env}."), errs, &fail);
        self.line(format!("{v}_p[{i}] = {c};"));
        self.indent -= 1;
        self.line("}");
        self.line(format!("if ({len} % 2 != 0) {v}_p[{len} / 2] = {v}_p[{len} - 1];"));
        self.line(format!("{len} = {len} / 2 + {len} % 2;"));
        self.indent -= 1;
        self.line("}");
        self.line(format!("{ot} {v} = {leaves} == 0 ? {env}.id : {v}_p[0];"));
        self.line(self.release(&Ty::Array(Box::new(ok.clone())), part));
        self.line(format!("(void){bad};"));
        (v, bad)
    }

    /// A `chunk:` or `threads:` argument, an `int?`: C for whether it
    /// holds a value, and for the value.
    fn par_optional(&mut self, e: &HExpr) -> (String, String) {
        match &e.kind {
            HExprKind::Some(v) => ("true".to_string(), self.expr(v).c),
            HExprKind::None => ("false".to_string(), "0".to_string()),
            _ => {
                let v = self.expr(e);
                let t = self.tmp();
                self.line(format!("{} {t} = {};", self.ctype(&e.ty), v.c));
                (self.opt_has(&e.ty, &t), format!("({t}).v"))
            }
        }
    }

    /// `par.sum(xs)` (section 3.3), with `threads:`.
    fn par_sum(&mut self, xs: &HExpr, threads: &HExpr, ty: &Ty) -> V {
        let mut a = self.expr(xs);
        // The array is read before `threads:`, as written: held first when
        // `threads:` could change it.
        if self.must_follow(xs, threads) {
            a = self.snapshot(a, xs);
        }
        let (given, value) = self.par_optional(threads);
        let limit = self.tmp();
        self.line(format!("int {limit} = fc_par_limit({given}, {value}, \"par.sum\", FC_LOC);"));
        let (w, lo, hi, name) = match ty {
            Ty::Float => return V::plain(format!("fc_par_sum_float({}, {limit})", a.c)),
            Ty::Int => ("i64", "INT64_MIN", "INT64_MAX", "int"),
            Ty::Fixed(f) => {
                let (w, lo, hi) = match f {
                    Fixed::I8 => ("i8", "INT8_MIN", "INT8_MAX"),
                    Fixed::I16 => ("i16", "INT16_MIN", "INT16_MAX"),
                    Fixed::I32 => ("i32", "INT32_MIN", "INT32_MAX"),
                    Fixed::Byte => ("u8", "0", "UINT8_MAX"),
                    Fixed::U16 => ("u16", "0", "UINT16_MAX"),
                    Fixed::U32 => ("u32", "0", "UINT32_MAX"),
                    Fixed::U64 => ("u64", "0", "UINT64_MAX"),
                };
                (w, lo, hi, f.name())
            }
            _ => unreachable!("checker: par.sum adds floats or integers"),
        };
        V::plain(format!("(({})fc_par_sum_fits(fc_par_sum_{w}({}, {limit}), (__int128){lo}, (__int128){hi}, \"{name}\", FC_LOC))", self.ctype(ty), a.c))
    }
}

/// A running piece looks at the lowest failing position every
/// FC_PAR_CHECK_EVERY (1024) elements.
const CHECK_MASK: &str = "(FC_PAR_CHECK_EVERY - 1)";

/// Each lifted work function's caller, whose source file its `#line`s name.
pub(crate) fn lifted_callers(prog: &HProgram) -> HashMap<usize, usize> {
    let mut callers = HashMap::new();
    for (i, f) in prog.fns.iter().enumerate() {
        fastc_check::visit::by_ref::walk_block(&f.body, &mut |n| {
            if let fastc_check::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Par(_), args), .. }) = n {
                for a in args {
                    if let HExprKind::Call(g, _) = a.kind {
                        callers.entry(g).or_insert(i);
                    }
                }
            }
        });
    }
    callers
}
