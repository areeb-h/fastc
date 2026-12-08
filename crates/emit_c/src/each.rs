//! Lambdas: a call to one is its body in place (`Inline`), and the array
//! builtins that take one are loops with its body inside (`Each`).

use super::*;

impl Gen<'_> {
    /// Each parameter borrows its argument, which lives to the end of the
    /// statement, like a function's parameters do.
    pub(crate) fn inline(&mut self, binds: &[(LocalId, HExpr)], body: &HExpr) -> V {
        for (id, x) in binds {
            let v = self.expr(x);
            let n = self.names[*id].clone();
            self.line(format!("{} {n} = {}; (void){n};", self.ctype(&x.ty), v.c));
        }
        self.expr(body)
    }

    pub(crate) fn each(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, l: &HLambda, ty: &Ty) -> V {
        if op == Each::Reduce && ty == &Ty::Int {
            if let Some(plan) = init.and_then(|v| fastc_check::semantic::filter_reduce(arr, v, l)) {
                if let HExprKind::Local(id) = plan.source.kind {
                    if self.narrow_type(id).is_none() {
                        return self.fused_filter_reduce(arr, init.unwrap(), l, plan);
                    }
                }
            }
        }
        self.each_materialized(op, arr, init, l, ty)
    }

    fn fused_filter_reduce(
        &mut self, arr: &HExpr, init: &HExpr, l: &HLambda,
        plan: fastc_check::semantic::FilterReduce<'_>,
    ) -> V {
        let result = self.tmp();
        self.line(format!("int64_t {result};"));
        let slot = self.tmp();
        self.line(format!("FcArr *{slot} = NULL;"));
        self.pend(&slot, &arr.ty);
        self.line("#ifdef FC_SYMBOLIC");
        self.line("{ /* fused filter-reduce */");
        self.indent += 1;
        let a = self.expr(plan.source);
        let ta = self.tmp();
        self.line(format!("FcArr *{ta} = {};", a.c));
        let initial = self.expr(init);
        self.line(format!("{result} = {};", initial.c));
        let i = self.tmp();
        let x = self.names[plan.predicate.params[0]].clone();
        self.line(format!("for (size_t {i} = 0; {i} < {ta}->len; {i}++) {{"));
        self.indent += 1;
        self.line(format!("int64_t {x} = ((const int64_t *){ta}->data)[{i}]; (void){x};"));
        self.begin_frame();
        let pred = self.expr(&plan.predicate.body);
        let keep = self.tmp();
        self.line(format!("bool {keep} = {};", pred.c));
        self.end_frame();
        self.line(format!("if ({keep}) {{"));
        self.indent += 1;
        let acc = self.names[l.params[0]].clone();
        let item = self.names[l.params[1]].clone();
        self.line(format!("int64_t {acc} = {result};"));
        self.line(format!("int64_t {item} = {x};"));
        self.begin_frame();
        let v = self.expr(&l.body);
        self.line(format!("{result} = {};", v.c));
        self.end_frame();
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        self.line("#else");
        // Transfer the materialized filter into the nullable slot in the
        // original expression frame. Ordinary cleanup retains its lifetime.
        self.line("{");
        self.indent += 1;
        let filtered = self.expr(arr);
        let owned = self.take(filtered, &arr.ty);
        self.line(format!("{slot} = {owned};"));
        let v = self.each_from_value(Each::Reduce, &arr.ty, V::plain(slot), Some(init), l, &Ty::Int);
        self.line(format!("{result} = {};", v.c));
        self.indent -= 1;
        self.line("}");
        self.line("#endif");
        V::plain(result)
    }

    fn each_materialized(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, l: &HLambda, ty: &Ty) -> V {
        let a = self.expr(arr);
        self.each_from_value(op, &arr.ty, a, init, l, ty)
    }

    fn each_from_value(&mut self, op: Each, arr_ty: &Ty, a: V, init: Option<&HExpr>, l: &HLambda, ty: &Ty) -> V {
        let Ty::Array(elem) = arr_ty else { unreachable!() };
        let et = self.ctype(elem);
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
        self.line(format!("{et} {x} = (({et} *){ta}->data)[{i}]; (void){x};"));
        self.begin_frame();
        let v = self.expr(&l.body);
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
                    _ => format!("if ({c}) {{ {r} = ({}){{ .tag = 1u, .v = {kept} }}; break; }}", self.ctype(ty)),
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
        self.line(format!("for (size_t {i} = 0; {i} < {ta}->len; {i}++) FC_ARR_PUSH(&{r}, {pt}, (({pt}){{ (int64_t){i}, {kept} }}));"));
        self.pend(&r, ty);
        V { c: r, owned: true }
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
