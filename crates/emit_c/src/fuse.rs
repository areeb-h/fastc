//! Fused pipelines (ADR 0067, RI1): a chain of `filter` and `map` stages
//! ending in a reduction, as one loop over its source. Each element goes
//! through the stages in order and the terminal consumes what comes out,
//! so no stage builds a temporary array. The facts decide which chains
//! fuse; this only lowers them.
use super::*;
use fastc_check::ownership::{chain, Chain, Terminal};

impl Gen<'_> {
    pub(crate) fn fused_chain(&mut self, e: &HExpr) -> V {
        let Chain { source, stages, terminal } = chain(e).expect("the facts fuse only chains");
        let Ty::Array(elem) = &source.ty else { unreachable!("a chain's source is an array") };
        let a = self.expr(source);
        let ta = self.tmp();
        self.line(format!("FcArr *{ta} = {}; /* fused: no temporary arrays */", a.c));
        let each = match &e.kind {
            HExprKind::Each { init, lambda, .. } => Some((init.as_deref(), &**lambda)),
            _ => None,
        };
        let r = self.tmp();
        let rc = self.tmp();
        match (terminal, each) {
            (Terminal::Sum, _) if e.ty == Ty::Float => self.line(format!("double {r} = 0, {rc} = 0;")),
            (Terminal::Sum | Terminal::Count, _) => self.line(format!("int64_t {r} = 0;")),
            (Terminal::Each(Each::Reduce), Some((init, l))) => {
                let v = self.expr(init.expect("reduce has a starting value"));
                let o = self.take(v, &e.ty);
                let acc = self.names[l.params[0]].clone();
                self.line(format!("{} {acc} = {o};", self.ctype(&e.ty)));
                if e.ty.needs_drop() {
                    self.pend(&acc, &e.ty);
                }
            }
            (Terminal::Each(Each::Any), _) => self.line(format!("bool {r} = false;")),
            (Terminal::Each(Each::All), _) => self.line(format!("bool {r} = true;")),
            (Terminal::Each(Each::Find), _) => {
                self.line(format!("{} {r} = {};", self.ctype(&e.ty), self.zero(&e.ty)));
                if e.ty.needs_drop() {
                    self.pend(&r, &e.ty);
                }
            }
            _ => unreachable!("a chain ends in sum, count, reduce, any, all or find"),
        }
        let i = self.tmp();
        self.line(format!("for (size_t {i} = 0; {i} < {ta}->len; {i}++) {{"));
        self.indent += 1;
        // The current value: the element, then what each map makes of it.
        let mut cur = self.tmp();
        let mut cur_ty = (**elem).clone();
        let et = self.ctype(elem);
        self.line(format!("{et} {cur} = (({et} const *){ta}->data)[{i}];"));
        for (op, l) in &stages {
            let p = self.names[l.params[0]].clone();
            self.line(format!("{} {p} = {cur}; (void){p};", self.ctype(&cur_ty)));
            self.begin_frame();
            let v = self.expr(&l.body);
            let next = self.tmp();
            self.line(format!("{} {next} = {};", self.ctype(&l.body.ty), v.c));
            self.end_frame();
            if *op == Each::Filter {
                self.line(format!("if (!{next}) continue;"));
                cur = p;
            } else {
                cur = next;
                cur_ty = l.body.ty.clone();
            }
        }
        match (terminal, each) {
            (Terminal::Sum, _) if e.ty == Ty::Float => self.line(format!("fc_sum_float_step(&{r}, &{rc}, {cur});")),
            (Terminal::Sum, _) => self.line(format!("{r} = fc_add({r}, {cur}, FC_LOC);")),
            (Terminal::Count, _) => self.line(format!("{r}++;")),
            (Terminal::Each(op), Some((_, l))) => {
                let x = self.names[*l.params.last().unwrap()].clone();
                self.line(format!("{} {x} = {cur}; (void){x};", self.ctype(&cur_ty)));
                self.begin_frame();
                let v = self.expr(&l.body);
                let got = l.body.ty.clone();
                if op == Each::Reduce {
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
                } else {
                    let c = self.tmp();
                    self.line(format!("bool {c} = {};", v.c));
                    self.end_frame();
                    let act = match op {
                        Each::Any => format!("if ({c}) {{ {r} = true; break; }}"),
                        Each::All => format!("if (!{c}) {{ {r} = false; break; }}"),
                        _ => {
                            let kept = if cur_ty.needs_drop() { self.retain(&cur_ty, &x) } else { x.clone() };
                            format!("if ({c}) {{ {r} = ({}){{ .tag = 1u, .v = {kept} }}; break; }}", self.ctype(&e.ty))
                        }
                    };
                    self.line(act);
                }
            }
            _ => unreachable!(),
        }
        self.indent -= 1;
        self.line("}");
        match (terminal, each) {
            (Terminal::Sum, _) if e.ty == Ty::Float => V::plain(format!("({r} + {rc})")),
            (Terminal::Each(Each::Reduce), Some((_, l))) => V { c: self.names[l.params[0]].clone(), owned: e.ty.needs_drop() },
            (Terminal::Each(Each::Find), _) => V { c: r, owned: e.ty.needs_drop() },
            _ => V::plain(r),
        }
    }
}
