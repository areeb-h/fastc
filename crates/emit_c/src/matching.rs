//! `match`.
//!
//! The scrutinee is copied once into a temporary that lives until the
//! match ends, so names bound by patterns are borrowed views into it: an
//! arm that reassigns the matched variable can't leave them dangling (an
//! immutable variable is used as it is). Arms
//! are tested in order, except that a run of arms on literal keys (strings,
//! integers and ranges, variants) is one dispatch on the value (keyed.rs)
//! with the same order; each arm that runs jumps to the end label. `goto`
//! rather than `break`, which would capture a `break` meant for a loop.

use super::*;

impl Gen<'_> {
    pub(crate) fn match_value(&mut self, ty: &Ty, scrut: &HExpr, arms: &[HArm]) -> V {
        if self.string_match {
            if let Some(value) = self.literal_string_match(ty, scrut, arms) {
                return value;
            }
        }
        let st = scrut.ty.clone();
        let sn = self.held(scrut);
        // No pattern reads it: it was evaluated for its effects.
        if arms.iter().all(|a| matches!(a.pat, HPat::Wild)) {
            self.line(format!("(void)({sn});"));
        }

        let result = (*ty != Ty::Unit).then(|| self.tmp());
        if let Some(r) = &result {
            self.line(format!("{} {r} = {};", self.ctype(ty), self.zero(ty)));
        }
        let end = format!("{}_end", self.tmp());
        // Arms that each pick a different variant, binding its fields, are
        // a `switch`: a jump table rather than a test per arm. A call
        // through a function value is one (ADR 0008).
        let switched = matches!(st, Ty::Sum(_)) && arms.iter().enumerate().all(|(i, a)| a.guard.is_none() && match &a.pat {
            HPat::Variant { tag, fields } => fields.iter().all(|(_, p)| matches!(p, HPat::Bind(_) | HPat::Wild))
                && arms[..i].iter().all(|b| !matches!(b.pat, HPat::Variant { tag: t, .. } if t == *tag)),
            _ => false,
        });
        if switched {
            self.line(format!("switch ({sn}.tag) {{"));
            self.switches += 1;
        }
        if switched {
            for arm in arms {
                let mut binds = Vec::new();
                self.pat_test(&arm.pat, &sn, &st, &mut binds);
                let HPat::Variant { tag, .. } = &arm.pat else { unreachable!("a switched match has only variant arms") };
                self.arm(arm, format!("case {tag}u: {{"), binds, ty, &result, &end);
            }
        } else {
            // Runs of arms on literal keys are dispatched together
            // (keyed.rs); every other arm is tested in turn.
            for seg in keyed::segments(self.prog, &st, arms) {
                match seg {
                    keyed::Segment::Tested(i) => {
                        let arm = &arms[i];
                        let mut binds = Vec::new();
                        let test = self.pat_test(&arm.pat, &sn, &st, &mut binds);
                        let head = match &test {
                            Some(t) => format!("if ({}) {{", bare(t)),
                            None => "{".to_string(),
                        };
                        self.arm(arm, head, binds, ty, &result, &end);
                    }
                    keyed::Segment::Keyed(run) => self.keyed_run(&run, arms, &sn, &st, ty, &result, &end),
                }
            }
        }
        if switched {
            // A lowered function value only holds a tag the lowering made,
            // so a dispatch naming every variant needs no jump-table range
            // check, only a compare and branch to a trap (ADR 0008's exit
            // benchmark), and an entry only matches its own parameter for
            // its own variant (dispatch.rs). Debug builds say where.
            let own = |id: usize| self.in_entry == Some(id) && matches!(scrut.kind, HExprKind::Local(0));
            if matches!(&st, Ty::Sum(r) if self.prog.types[r.id].function
                && (arms.len() == self.prog.types[r.id].variants.len() || own(r.id))) {
                self.line(format!("default: FC_FN_TAG_INVALID(FC_LOC, {sn}.tag);"));
            }
            self.line("}");
            self.switches -= 1;
        }
        if !arms.is_empty() {
            self.line(format!("{end}:;"));
        }
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.scopes.pop();

        match result {
            Some(r) => {
                if ty.needs_drop() {
                    self.pend(&r, ty);
                }
                V { c: r, owned: ty.needs_drop() }
            }
            None => V::plain("/* nothing */"),
        }
    }

    /// One arm: `head` opens its block (a test, or none), then its
    /// bindings, its guard and its body, which jumps to `end`.
    pub(crate) fn arm(&mut self, arm: &HArm, head: String, binds: Vec<(LocalId, String)>, ty: &Ty,
        result: &Option<String>, end: &str) {
        self.line(head);
        self.indent += 1;
        let mut secret_binds = Vec::new();
        for (local, path) in binds {
            let n = self.names[local].clone();
            self.line(format!("{} {n} = {path};", self.ctype(&self.local_tys[local])));
            self.line(format!("(void){n};"));
            if self.is_secret(&self.local_tys[local]) {
                secret_binds.push((n, Ty::Error));
            }
        }
        let bind_scope = if secret_binds.is_empty() {
            None
        } else {
            self.scopes.push(secret_binds);
            Some(self.scopes.len() - 1)
        };
        let guarded = match &arm.guard {
            Some(g) => {
                let c = self.cond_value(g);
                self.line(format!("if ({}) {{", bare(&c)));
                self.indent += 1;
                true
            }
            None => false,
        };
        match &arm.body {
            HArmBody::Expr(e) => {
                self.begin_frame();
                let v = self.expr(e);
                match result {
                    Some(r) => {
                        let o = self.take(v, ty);
                        self.line(format!("{r} = {o};"));
                    }
                    None if e.ty != Ty::Unit && !e.ty.needs_drop() => self.line(format!("(void)({});", v.c)),
                    None => {}
                }
                self.end_frame();
            }
            HArmBody::Block(b) => {
                self.indent -= 1;
                self.block(b, false);
                self.indent += 1;
            }
            // The statements, then the value while the block's locals
            // are still live, then their release (ADR 0075).
            HArmBody::Valued(b, e) => {
                self.scopes.push(Vec::new());
                for st in &b.stmts {
                    self.stmt(st);
                }
                self.begin_frame();
                let v = self.expr(e);
                match result {
                    Some(r) => {
                        let o = self.take(v, ty);
                        self.line(format!("{r} = {o};"));
                    }
                    None if e.ty != Ty::Unit && !e.ty.needs_drop() => self.line(format!("(void)({});", v.c)),
                    None => {}
                }
                self.end_frame();
                let depth = self.scopes.len() - 1;
                self.release_scopes_from(depth);
                self.scopes.pop();
            }
        }
        if let Some(depth) = bind_scope {
            self.release_scopes_from(depth);
        }
        self.line(format!("goto {end};"));
        if guarded {
            self.indent -= 1;
            self.line("}");
            if let Some(depth) = bind_scope {
                self.release_scopes_from(depth);
            }
        }
        if bind_scope.is_some() {
            self.scopes.pop();
        }
        self.indent -= 1;
        self.line("}");
    }

    /// `value` held for a `match` or `if let`: a temporary owning it, in a
    /// new scope that the caller pops. An immutable local can't change
    /// meanwhile, so it is used directly.
    pub(crate) fn held(&mut self, value: &HExpr) -> String {
        if let HExprKind::Local(id) = value.kind {
            if !self.local_mut[id] {
                self.scopes.push(Vec::new());
                return self.read_local(id);
            }
        }
        self.begin_frame();
        let v = self.expr(value);
        let o = self.take(v, &value.ty);
        let t = self.tmp();
        self.line(format!("{} {t} = {o};", self.ctype(&value.ty)));
        self.end_frame();
        self.scopes.push(if value.ty.needs_drop() { vec![(t.clone(), value.ty.clone())] } else { Vec::new() });
        t
    }

    /// The C condition under which `p` matches the value at `path` (`None`:
    /// always), collecting the names it binds as (local, C path).
    pub(crate) fn pat_test(&mut self, p: &HPat, path: &str, ty: &Ty, binds: &mut Vec<(LocalId, String)>) -> Option<String> {
        match p {
            HPat::Wild => None,
            HPat::Bind(local) => {
                binds.push((*local, path.to_string()));
                None
            }
            HPat::Int(v) => Some(format!("({path} == {})", int_lit(*v, ty))),
            HPat::Range { lo, hi, inclusive } => {
                // Inclusive, so the upper limit fits the type: `0..256` on a byte is `0..=255`.
                let top = if *inclusive { *hi } else { hi - 1 };
                // A limit the type already guarantees is left out (`x >= 0` on a byte is always true).
                let (min, max) = match ty {
                    Ty::Fixed(f) if f.signed() => (-(1i128 << (f.bits() - 1)), (1i128 << (f.bits() - 1)) - 1),
                    Ty::Fixed(f) => (0, (1i128 << f.bits()) - 1),
                    _ => (i64::MIN as i128, i64::MAX as i128),
                };
                let mut conds = Vec::new();
                if (*lo as i128) > min {
                    conds.push(format!("{path} >= {}", int_lit(*lo, ty)));
                }
                if (top as i128) < max {
                    conds.push(format!("{path} <= {}", int_lit(top, ty)));
                }
                (!conds.is_empty()).then(|| format!("({})", conds.join(" && ")))
            }
            HPat::Bool(true) => Some(path.to_string()),
            HPat::Bool(false) => Some(format!("(!{path})")),
            HPat::Str(s) => {
                let lit = self.str_lit(s);
                Some(format!("fc_str_eq({path}, {lit})"))
            }
            HPat::Or(alts) => {
                let mut parts = Vec::new();
                for a in alts {
                    parts.push(self.pat_test(a, path, ty, binds)?);
                }
                Some(format!("({})", parts.join(" || ")))
            }
            HPat::None => Some(self.opt_none(ty, path)),
            HPat::Some(inner) => {
                let has = self.opt_has(ty, path);
                let Ty::Opt(t) = ty else { unreachable!() };
                let sub = self.pat_test(inner, &format!("{path}.v"), t, binds);
                Some(match sub {
                    Some(c) => format!("({has} && {c})"),
                    None => has,
                })
            }
            HPat::Member(k, inner) => {
                let Ty::Errs(ms) = ty else { unreachable!() };
                let sub = self.pat_test(inner, &format!("{path}.u.m{k}"), &ms[*k], binds);
                Some(match sub {
                    Some(c) => format!("({path}.tag == {k}u && {c})"),
                    None => format!("{path}.tag == {k}u"),
                })
            }
            HPat::Variant { tag, fields } => {
                let mut conds = Vec::new();
                if let Ty::Sum(_) = ty {
                    conds.push(format!("{path}.tag == {tag}u"));
                }
                for (fi, sub) in fields {
                    let (member, fty) = self.member(ty, *tag, *fi);
                    let sub_path = format!("{path}.{member}");
                    if let Some(c) = self.pat_test(sub, &sub_path, &fty, binds) {
                        conds.push(c);
                    }
                }
                match conds.len() {
                    0 => None,
                    1 => Some(conds.pop().unwrap()),
                    _ => Some(format!("({})", conds.join(" && "))),
                }
            }
        }
    }
}
