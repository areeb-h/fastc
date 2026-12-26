//! Lambdas: a call to one is its body in place (`Inline`), and the array
//! builtins that take one are loops with its body inside (`Each`).

use super::*;

impl Gen<'_> {
    /// `body` emitted with a panic in it reported where `at` says, when it
    /// names a line: a lambda's body, compiled where it is called or into
    /// a function of its own, maybe of another file.
    pub(crate) fn at_line(&mut self, at: At, body: &HExpr) -> V {
        let file = self.fn_files.get(at.home).cloned().unwrap_or_else(|| self.path.clone());
        let (line, path) = (self.cur_line, self.path.clone());
        if at.line == 0 || (at.line == line && file == path) {
            return self.expr(body);
        }
        self.cur_line = at.line;
        let _ = writeln!(self.out, "#line {} {file}", at.line);
        let v = self.expr(body);
        self.cur_line = line;
        // `#line` takes a positive number: an enclosing line of 0 (none)
        // restores the file at line 1; checks still say line 0.
        let _ = writeln!(self.out, "#line {} {path}", line.max(1));
        v
    }

    pub(crate) fn lambda_body(&mut self, l: &HLambda) -> V {
        self.at_line(l.at, &l.body)
    }

    /// Each parameter borrows its argument, which lives to the end of the
    /// statement, like a function's parameters do. When a later argument
    /// or the body may change a variable (see `changes_state`), the
    /// argument is held in a temporary of its own first, so the body sees
    /// its value from before the change and nothing frees it underneath.
    pub(crate) fn inline(&mut self, binds: &[(LocalId, HExpr)], body: &HExpr, at: At) -> V {
        for (i, (id, x)) in binds.iter().enumerate() {
            let v = self.expr(x);
            // Nothing to hold: evaluating it has done what it does.
            if x.ty == Ty::Unit {
                continue;
            }
            // An argument moved into the call owns its value here, when
            // that takes no count of its own.
            if self.moved.contains(id) {
                if v.owned || self.pending_moves.contains_key(&v.c) {
                    let (n, c) = (self.names[*id].clone(), self.take(v, &x.ty));
                    self.line(format!("{} {n} = {c}; (void){n};", self.ctype(&x.ty)));
                    self.pend(&n, &x.ty);
                    self.clear_flags(vec![format!("{n}_mv")]);
                    continue;
                }
                self.moved.remove(id);
            }
            let later = binds[i + 1..].iter().any(|(_, l)| self.changes_state(l)) || self.changes_state(body);
            let v = if later { self.snapshot(v, x) } else { v };
            let n = self.names[*id].clone();
            self.line(format!("{} {n} = {}; (void){n};", self.ctype(&x.ty), v.c));
        }
        self.at_line(at, body)
    }

    pub(crate) fn each(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, l: &HLambda, ty: &Ty) -> V {
        // `xs.reduce(init, f)` reads `xs` first: when `init` must follow it
        // (it changes a `mut` variable, say `xs`), `xs` is held in a
        // temporary first, so the loop's length and elements are the same
        // array's, from before the change.
        if let Some(v) = init.filter(|v| self.must_follow(arr, v)) {
            let a = self.expr(arr);
            let a = self.snapshot(a, arr);
            return self.each_from_value(op, &arr.ty, a, Some(v), l, ty);
        }
        if op == Each::Reduce && ty == &Ty::Int {
            if let Some(plan) = init.and_then(|v| fastc_check::semantic::pipeline_reduce(arr, v, l)) {
                return self.fused_pipeline_reduce(arr, init.unwrap(), l, plan);
            }
        }
        self.each_materialized(op, arr, init, l, ty)
    }

    fn fused_pipeline_reduce(
        &mut self, arr: &HExpr, init: &HExpr, l: &HLambda,
        plan: fastc_check::semantic::PipelineReduce<'_>,
    ) -> V {
        let storage = match plan.source.kind {
            HExprKind::Local(id) => self.narrow_type(id).map(|(ct, _)| ct),
            _ => None,
        };
        let result = self.tmp();
        self.line(format!("int64_t {result};"));
        let slots: Vec<_> = plan.stages.iter().map(|_| {
            let slot = self.tmp();
            self.line(format!("FcArr *{slot} = NULL;"));
            self.pend(&slot, &arr.ty);
            slot
        }).collect();
        // Evaluate the source once, before choosing either lowering.
        let a = self.expr(plan.source);
        let ta = self.tmp();
        self.line(format!("FcArr *{ta} = {};", a.c));
        self.line("#ifdef FC_SYMBOLIC");
        // Every intermediate is an integer array, and filters can grow
        // geometrically. A narrow source alone does not prove capacity.
        self.line(format!("if ({ta}->len <= SIZE_MAX / 16)"));
        let marker = if plan.stages.len() == 1 && plan.stages[0].op == Each::Filter {
            "{ /* fused filter-reduce */"
        } else {
            "{ /* fused integer pipeline */"
        };
        self.line(marker);
        self.indent += 1;
        let initial = self.expr(init);
        self.line(format!("{result} = {};", initial.c));
        let HExprKind::Int(seed) = init.kind else { unreachable!() };
        if let Some(bounds) = fastc_check::semantic::accumulation(seed, plan.output) {
            if let Some(limit) = bounds.max_i32_count.filter(|&n| n != u64::MAX) {
                self.line(format!("if ((uint64_t){ta}->len <= UINT64_C({limit})) {{ /* bounded i32 reduction */"));
                self.indent += 1;
                self.pipeline_loop(&plan, l, &ta, &result, Some("int32_t"));
                self.indent -= 1;
                self.line("} else");
            }
            if bounds.max_i64_count == u64::MAX {
                self.line("{ /* bounded i64 reduction */");
                self.indent += 1;
                self.pipeline_loop(&plan, l, &ta, &result, Some("int64_t"));
                self.indent -= 1;
                self.line("}");
            } else {
                self.line(format!("if ((uint64_t){ta}->len <= UINT64_C({})) {{ /* bounded i64 reduction */", bounds.max_i64_count));
                self.indent += 1;
                self.pipeline_loop(&plan, l, &ta, &result, Some("int64_t"));
                self.indent -= 1;
                self.line("} else { /* ordered checked reduction */");
                self.indent += 1;
                self.pipeline_loop(&plan, l, &ta, &result, None);
                self.indent -= 1;
                self.line("}");
            }
        } else {
            self.pipeline_loop(&plan, l, &ta, &result, None);
        }
        self.indent -= 1;
        self.line("}");
        self.line("else");
        self.line("#endif");
        // Materialize in source order, moving each owned stage into its
        // original statement frame. The fused arm leaves these slots null.
        self.line("{");
        self.indent += 1;
        let mut value = V::plain(ta);
        for (j, (stage, slot)) in plan.stages.iter().zip(&slots).enumerate() {
            let produced = self.each_from_layout(stage.op, &arr.ty, value, None, stage.lambda, &arr.ty, if j == 0 { storage } else { None });
            let owned = self.take(produced, &arr.ty);
            self.line(format!("{slot} = {owned};"));
            value = V::plain(slot.clone());
        }
        let v = self.each_from_value(Each::Reduce, &arr.ty, value, Some(init), l, &Ty::Int);
        self.line(format!("{result} = {};", v.c));
        self.indent -= 1;
        self.line("}");
        V::plain(result)
    }

    fn pipeline_loop(
        &mut self, plan: &fastc_check::semantic::PipelineReduce<'_>, l: &HLambda,
        ta: &str, result: &str, width: Option<&str>,
    ) {
        let sum = width.map(|ct| {
            let sum = self.tmp();
            self.line(format!("{ct} {sum} = ({ct}){result};"));
            sum
        });
        let i = self.tmp();
        let x = self.tmp();
        self.line(format!("size_t {i} = 0;"));
        let storage = match plan.source.kind {
            HExprKind::Local(id) => self.narrow_type(id).map(|(ct, _)| ct),
            _ => None,
        };
        if let (Some(ct), Some(sum)) = (width, &sum) {
            if storage.is_none() {
                self.vector_prefix(plan, ta, &i, sum, ct);
            } else if ct == "int32_t" {
                if let HExprKind::Local(id) = plan.source.kind {
                    if let Some(layout) = self.narrow.get(&id).copied() {
                        self.direct_storage_prefix(plan, ta, &i, sum, layout);
                    }
                }
            }
        }
        let physical = storage.unwrap_or("int64_t");
        self.line(format!("for (; {i} < {ta}->len; {i}++) {{"));
        self.indent += 1;
        self.line(format!("int64_t {x} = ((const {physical} *){ta}->data)[{i}];"));
        self.pipeline_element(plan, l, &x, result, width.zip(sum.as_deref()));
        self.indent -= 1;
        self.line("}");
        if let Some(sum) = sum {
            self.line(format!("{result} = (int64_t){sum};"));
        }
    }

    pub(crate) fn pipeline_element(
        &mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        l: &HLambda, x: &str, result: &str, native: Option<(&str, &str)>,
    ) {
        if let Some((ct, sum)) = native {
            if plan.stages.iter().any(|stage| stage.op == Each::Filter) {
                self.line("#ifdef FC_PREDICATE");
                self.predicated_element(plan, x, ct, sum);
                self.line("#else");
                self.branching_element(plan, l, x, result, native);
                self.line("#endif");
                return;
            }
        }
        self.branching_element(plan, l, x, result, native);
    }

    fn predicated_element(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        x: &str, ct: &str, sum: &str) {
        let live = self.tmp();
        self.line(format!("bool {live} = true; /* predicated bounded pipeline */"));
        for stage in &plan.stages {
            self.line("{");
            self.indent += 1;
            let id = stage.lambda.params[0];
            let param = self.names[id].clone();
            let lo = match stage.input.lo {
                i64::MIN => "INT64_MIN".to_owned(),
                v if v < 0 => format!("-INT64_C({})", -v),
                v => format!("INT64_C({v})"),
            };
            // An inactive lane must still satisfy the input proof before
            // native arithmetic is evaluated, including narrowing casts.
            self.line(format!("int64_t {param} = {live} ? {x} : {lo}; (void){param};"));
            self.begin_frame();
            let previous = self.int_bounds.insert(id, stage.input);
            let v = self.lambda_body(stage.lambda);
            self.restore_int(Some((id, previous)));
            let t = self.tmp();
            let ty = self.ctype(&stage.lambda.body.ty);
            self.line(format!("{ty} {t} = {};", v.c));
            self.end_frame();
            match stage.op {
                Each::Filter => self.line(format!("{live} = {live} & {t};")),
                Each::Map => self.line(format!("{x} = {t};")),
                _ => unreachable!(),
            }
            self.indent -= 1;
            self.line("}");
        }
        self.line(format!("{sum} += ({ct})({live} ? {x} : 0);"));
    }

    fn branching_element(&mut self, plan: &fastc_check::semantic::PipelineReduce<'_>,
        l: &HLambda, x: &str, result: &str, native: Option<(&str, &str)>) {
        for stage in &plan.stages {
            self.line("{");
            self.indent += 1;
            let param = self.names[stage.lambda.params[0]].clone();
            self.line(format!("int64_t {param} = {x}; (void){param};"));
            self.begin_frame();
            // This fact applies only after the preceding fused stages.
            let id = stage.lambda.params[0];
            let previous = self.int_bounds.insert(id, stage.input);
            let v = self.lambda_body(stage.lambda);
            self.restore_int(Some((id, previous)));
            let t = self.tmp();
            let ct = self.ctype(&stage.lambda.body.ty);
            self.line(format!("{ct} {t} = {};", v.c));
            self.end_frame();
            match stage.op {
                Each::Filter => self.line(format!("if (!{t}) continue;")),
                Each::Map => self.line(format!("{x} = {t};")),
                _ => unreachable!("only total producer stages are planned"),
            }
            self.indent -= 1;
            self.line("}");
        }
        if let Some((ct, sum)) = native {
            self.line(format!("{sum} += ({ct}){x};"));
        } else {
            let acc = self.names[l.params[0]].clone();
            let item = self.names[l.params[1]].clone();
            self.line(format!("int64_t {acc} = {result};"));
            self.line(format!("int64_t {item} = {x};"));
            self.begin_frame();
            let v = self.lambda_body(l);
            self.line(format!("{result} = {};", v.c));
            self.end_frame();
        }
    }

    fn each_materialized(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, l: &HLambda, ty: &Ty) -> V {
        let a = self.expr(arr);
        self.each_from_value(op, &arr.ty, a, init, l, ty)
    }

    fn each_from_value(&mut self, op: Each, arr_ty: &Ty, a: V, init: Option<&HExpr>, l: &HLambda, ty: &Ty) -> V {
        self.each_from_layout(op, arr_ty, a, init, l, ty, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn each_from_layout(&mut self, op: Each, arr_ty: &Ty, a: V, init: Option<&HExpr>, l: &HLambda, ty: &Ty, storage: Option<&str>) -> V {
        let Ty::Array(elem) = arr_ty else { unreachable!() };
        let et = self.ctype(elem);
        let physical = storage.unwrap_or(&et);
        let ta = self.tmp();
        self.line(format!("FcArr *{ta} = {};", a.c));
        let key = match op {
            Each::SortBy => Some(l.body.ty.clone()),
            _ => None,
        };
        // The result, or for sort_by the keys.
        let r = self.tmp();
        match op {
            Each::Map | Each::Filter | Each::SortBy => {
                let made = key.as_ref().map(|k| Ty::Array(Box::new(k.clone()))).unwrap_or_else(|| ty.clone());
                let Ty::Array(e) = &made else { unreachable!() };
                let d = self.desc(e);
                let cap = if op == Each::Filter { "0".to_string() } else { format!("{ta}->len") };
                self.line(format!("FcArr *{r} = fc_arr_new({d}, {cap});"));
                self.pend(&r, &made);
            }
            Each::Reduce => {
                let v = self.expr(init.expect("reduce has a starting value"));
                let o = self.take(v, ty);
                let acc = self.names[l.params[0]].clone();
                self.line(format!("{} {acc} = {o};", self.ctype(ty)));
                if ty.needs_drop() {
                    self.pend(&acc, ty);
                }
            }
            Each::Any => self.line(format!("bool {r} = false;")),
            Each::All => self.line(format!("bool {r} = true;")),
            Each::Find => {
                self.line(format!("{} {r} = {};", self.ctype(ty), self.zero(ty)));
                if ty.needs_drop() {
                    self.pend(&r, ty);
                }
            }
        }
        let i = self.tmp();
        self.line(format!("for (size_t {i} = 0; {i} < {ta}->len; {i}++) {{"));
        self.indent += 1;
        let x = self.names[*l.params.last().unwrap()].clone();
        self.line(format!("{et} {x} = (({physical} const *){ta}->data)[{i}]; (void){x};"));
        self.begin_frame();
        let v = self.lambda_body(l);
        let got = l.body.ty.clone();
        match op {
            Each::Map | Each::SortBy => {
                let o = self.take(v, &got);
                self.line(format!("FC_ARR_PUSH(&{r}, {}, {o});", self.ctype(&got)));
                self.end_frame();
            }
            Each::Reduce => {
                let o = self.take(v, &got);
                let t = self.tmp();
                self.line(format!("{} {t} = {o};", self.ctype(&got)));
                self.end_frame();
                let acc = self.names[l.params[0]].clone();
                if got.needs_drop() {
                    let rel = self.release(&got, &acc);
                    self.line(rel);
                }
                self.line(format!("{acc} = {t};"));
            }
            Each::Filter | Each::Any | Each::All | Each::Find => {
                let c = self.tmp();
                self.line(format!("bool {c} = {};", v.c));
                self.end_frame();
                let kept = if elem.needs_drop() { self.retain(elem, &x) } else { x.clone() };
                let act = match op {
                    Each::Filter => format!("if ({c}) FC_ARR_PUSH(&{r}, {et}, {kept});"),
                    Each::Any => format!("if ({c}) {{ {r} = true; break; }}"),
                    Each::All => format!("if (!{c}) {{ {r} = false; break; }}"),
                    _ => format!("if ({c}) {{ {r} = {}; break; }}", self.opt_some(ty, &kept)),
                };
                self.line(act);
            }
        }
        self.indent -= 1;
        self.line("}");
        match op {
            Each::SortBy => {
                let k = key.unwrap();
                let cmp = self.key_cmp(&k);
                let s = self.tmp();
                self.line(format!("FcArr *{s} = fc_arr_sort_by({ta}, {r}, {cmp}, FC_LOC);"));
                self.pend(&s, ty);
                V { c: s, owned: true }
            }
            Each::Reduce => V { c: self.names[l.params[0]].clone(), owned: ty.needs_drop() },
            Each::Find | Each::Map | Each::Filter => V { c: r, owned: ty.needs_drop() },
            Each::Any | Each::All => V::plain(r),
        }
    }

    /// `xs.enumerate()`: `[(int, T)]`.
    pub(crate) fn enumerate(&mut self, arr: &HExpr, ty: &Ty) -> V {
        let (Ty::Array(elem), Ty::Array(pair)) = (&arr.ty, ty) else { unreachable!() };
        let a = self.expr(arr);
        let (ta, r, i) = (self.tmp(), self.tmp(), self.tmp());
        let (et, pt) = (self.ctype(elem), self.ctype(pair));
        let d = self.desc(pair);
        self.line(format!("FcArr *{ta} = {};", a.c));
        self.line(format!("FcArr *{r} = fc_arr_new({d}, {ta}->len);"));
        let x = format!("(({et} *){ta}->data)[{i}]");
        let kept = if elem.needs_drop() { self.retain(elem, &x) } else { x };
        self.line(format!("for (size_t {i} = 0; {i} < {ta}->len; {i}++) FC_ARR_PUSH(&{r}, {pt}, (({pt}){{ .f0 = (int64_t){i}, .f1 = {kept} }}));"));
        self.pend(&r, ty);
        V { c: r, owned: true }
    }

    /// The in-place sort `xs.sort()` uses for elements of type `t` (ADR
    /// 0110), made once per type from the runtime's FC_SORT_DEFINE with the
    /// language's `<` for `t`: plain for integers, NaN-checked for floats.
    pub(crate) fn sort_fn(&mut self, t: &Ty) -> String {
        if let Some(n) = self.sorts.get(t) {
            return n.clone();
        }
        let n = format!("fsort{}", self.sorts.len());
        let ct = self.ctype(t);
        let less = match t {
            Ty::Float => "fc_flt(x, y, f, l)".to_string(),
            Ty::Str => "(fc_str_cmp(x, y) < 0)".to_string(),
            Ty::Tuple(_) => format!("({}_cmp(x, y, f, l) < 0)", self.anon(t)),
            Ty::Record(r) => format!("({}_cmp(x, y, f, l) < 0)", r.c),
            _ => "((x) < (y))".to_string(),
        };
        let _ = writeln!(self.statics, "#define {n}_less(x, y) {less}");
        let _ = writeln!(self.statics, "FC_SORT_DEFINE({n}, {ct}, {n}_less) /* {} */", t.name());
        self.sorts.insert(t.clone(), n.clone());
        n
    }

    /// The comparison `sort_by` uses for keys of type `k`, made once per type.
    fn key_cmp(&mut self, k: &Ty) -> String {
        if let Some(n) = self.key_cmps.get(k) {
            return n.clone();
        }
        let n = format!("kcmp{}", self.key_cmps.len());
        let ct = self.ctype(k);
        let (x, y) = ("x[a]", "x[b]");
        let body = match k {
            Ty::Float => format!("fc_fcmp({x}, {y}, f, l)"),
            Ty::Str => format!("fc_str_cmp({x}, {y})"),
            Ty::Tuple(_) => format!("{}_cmp({x}, {y}, f, l)", self.anon(k)),
            Ty::Record(r) => format!("{}_cmp({x}, {y}, f, l)", r.c),
            _ => format!("({x} > {y}) - ({x} < {y})"),
        };
        let _ = writeln!(
            self.statics,
            "static int {n}(const void *keys, size_t a, size_t b, const char *f, int l) {{ {ct} const *x = keys; (void)f; (void)l; return {body}; }} /* {} */",
            k.name()
        );
        self.key_cmps.insert(k.clone(), n.clone());
        n
    }
}
