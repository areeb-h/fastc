//! Functions, blocks and statements.

use super::*;

impl Gen<'_> {
    pub(crate) fn function(&mut self, f: &HFn) {
        self.names = (0..f.locals.len()).map(|i| local_name(f, i)).collect();
        self.local_tys = f.locals.iter().map(|l| l.ty.clone()).collect();
        self.local_mut = f.locals.iter().map(|l| l.mutable).collect();
        self.nonneg.clear();
        self.ret = f.ret.clone();
        self.errs = f.errs.clone();
        self.temp = 0;
        self.scopes = vec![Vec::new()];
        self.frames.clear();
        self.loops.clear();
        self.src_line(f.line);
        let sig = self.signature(f);
        self.line(format!("{sig} {{"));
        self.indent += 1;
        for &p in &f.params {
            let n = self.names[p].clone();
            self.line(format!("(void){n};"));
        }
        for s in &f.body.stmts {
            self.stmt(s);
        }
        let returned = matches!(f.body.stmts.last().map(|s| &s.kind), Some(HStmtKind::Return(_) | HStmtKind::Raise(_)));
        if !returned {
            self.src_line(f.body.end_line);
            self.release_scopes_from(0);
            if f.errs.is_some() && f.ret == Ty::Unit {
                let ret = self.ret_ok(None);
                self.line(ret);
            }
        }
        self.indent -= 1;
        self.line("}");
        self.out.push('\n');
    }

    pub(crate) fn block(&mut self, b: &HBlock, loop_body: bool) {
        self.scopes.push(Vec::new());
        if loop_body {
            self.loops.push((self.scopes.len() - 1, self.frames.len()));
        }
        self.indent += 1;
        for s in &b.stmts {
            self.stmt(s);
        }
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.indent -= 1;
        if loop_body {
            self.loops.pop();
        }
        self.scopes.pop();
    }

    // ------------------------------------------------------------ statements

    pub(crate) fn stmt(&mut self, s: &HStmt) {
        self.src_line(s.line);
        match &s.kind {
            HStmtKind::Let { local, value } => {
                self.begin_frame();
                let v = self.expr(value);
                let o = self.take(v, &value.ty);
                let name = self.names[*local].clone();
                self.line(format!("{} {name} = {o};", self.ctype(&value.ty)));
                self.end_frame();
                if value.ty.needs_drop() {
                    self.scopes.last_mut().unwrap().push((name, value.ty.clone()));
                }
            }
            HStmtKind::Assign { local, value } => {
                self.begin_frame();
                let v = self.expr(value);
                let o = self.take(v, &value.ty);
                let name = self.names[*local].clone();
                if value.ty.needs_drop() {
                    let t = self.tmp();
                    self.line(format!("{} {t} = {o};", self.ctype(&value.ty)));
                    let r = self.release(&value.ty, &name);
                    self.line(r);
                    self.line(format!("{name} = {t};"));
                } else {
                    self.line(format!("{name} = {o};"));
                }
                self.end_frame();
            }
            HStmtKind::Compound { local, op, value } => {
                self.begin_frame();
                let v = self.expr(value);
                let name = self.names[*local].clone();
                let e = arith(*op, &name, &v.c);
                self.line(format!("{name} = {e};"));
                self.end_frame();
            }
            HStmtKind::PlaceSet { place, value } => self.place_set(place, value),
            HStmtKind::PlaceCompound { place, op, value } => self.place_compound(place, *op, value),
            HStmtKind::Expr(e) => {
                self.begin_frame();
                let v = self.expr(e);
                if e.ty != Ty::Unit && !e.ty.needs_drop() {
                    self.line(format!("(void)({});", v.c));
                }
                self.end_frame();
            }
            HStmtKind::If { cond, then, els } => {
                let (then_facts, else_facts) = self.facts(cond);
                let c = self.cond_value(cond);
                self.line(format!("if ({}) {{", bare(&c)));
                let mark = self.assume(then_facts);
                self.block(then, false);
                self.nonneg.truncate(mark);
                match els {
                    Some(b) => {
                        self.line("} else {");
                        let mark = self.assume(else_facts);
                        self.block(b, false);
                        self.nonneg.truncate(mark);
                        self.line("}");
                    }
                    None => self.line("}"),
                }
            }
            HStmtKind::While { cond, body } => {
                let (code, (c, simple)) = self.capture(|g| {
                    g.indent += 1;
                    g.begin_frame();
                    let v = g.expr(cond);
                    let simple = g.frames.last().unwrap().is_empty();
                    if simple {
                        g.frames.pop();
                    } else {
                        let t = g.tmp();
                        g.line(format!("bool {t} = {};", v.c));
                        g.end_frame();
                        g.line(format!("if (!{t}) break;"));
                    }
                    g.indent -= 1;
                    (v.c, simple)
                });
                if simple && code.trim().is_empty() {
                    self.line(format!("while ({}) {{", bare(&c)));
                } else {
                    self.line("while (1) {");
                    self.out.push_str(&code);
                }
                self.block(body, true);
                self.line("}");
            }
            HStmtKind::ForRange { var, start, end, inclusive, body } => {
                self.begin_frame();
                let s = self.expr(start);
                let e = self.expr(end);
                let (ts, te) = (self.tmp(), self.tmp());
                self.line(format!("int64_t {ts} = {}, {te} = {};", s.c, e.c));
                self.end_frame();
                let v = match var {
                    Some(id) => self.names[*id].clone(),
                    None => self.tmp(),
                };
                let mark = self.nonneg.len();
                if let (Some(id), true) = (var, self.is_nonneg(start)) {
                    self.nonneg.push(*id);
                }
                if *inclusive {
                    let done = self.tmp();
                    self.line(format!("for (int64_t {v} = {ts}, {done} = {ts} > {te}; !{done}; {done} = ({v} == {te}), {v} += !{done}) {{"));
                } else {
                    self.line(format!("for (int64_t {v} = {ts}; {v} < {te}; {v}++) {{"));
                }
                self.block(body, true);
                self.nonneg.truncate(mark);
                self.line("}");
            }
            HStmtKind::ForArray { var, arr, body } => {
                self.begin_frame();
                let a = self.expr(arr);
                let o = self.take(a, &arr.ty);
                let ta = self.tmp();
                self.line(format!("FcArr *{ta} = {o}; /* snapshot: the loop sees the array as it was */"));
                self.end_frame();
                self.scopes.push(vec![(ta.clone(), arr.ty.clone())]);
                let ti = self.tmp();
                self.line(format!("for (size_t {ti} = 0; {ti} < {ta}->len; {ti}++) {{"));
                if let Some(id) = var {
                    let elem = match &arr.ty {
                        Ty::Array(e) => (**e).clone(),
                        _ => unreachable!(),
                    };
                    let n = self.names[*id].clone();
                    let ct = self.ctype(&elem);
                    self.line(format!("    {ct} {n} = (({ct} *){ta}->data)[{ti}];"));
                }
                self.block(body, true);
                self.line("}");
                let depth = self.scopes.len() - 1;
                self.release_scopes_from(depth);
                self.scopes.pop();
            }
            HStmtKind::Return(value) => {
                self.begin_frame();
                match value {
                    Some(v) => {
                        let val = self.expr(v);
                        let o = self.take(val, &v.ty);
                        let r = self.tmp();
                        self.line(format!("{} {r} = {o};", self.ctype(&v.ty)));
                        self.release_all_frames();
                        self.release_scopes_from(0);
                        let ret = self.ret_ok(Some(&r));
                        self.line(ret);
                    }
                    None => {
                        self.release_all_frames();
                        self.release_scopes_from(0);
                        let ret = self.ret_ok(None);
                        self.line(ret);
                    }
                }
                self.frames.pop();
            }
            HStmtKind::Raise(v) => self.raise(v),
            HStmtKind::IfLet { local, value, then, els } => self.if_let(*local, value, then, els.as_ref()),
            HStmtKind::Break | HStmtKind::Continue => {
                // A `catch` handler can break out in the middle of a statement.
                let (depth, frames) = *self.loops.last().expect("checker rejects break outside loops");
                self.release_frames_from(frames);
                self.release_scopes_from(depth);
                self.line(if matches!(s.kind, HStmtKind::Break) { "break;" } else { "continue;" });
            }
        }
    }

    /// Evaluate a condition into a plain bool, releasing its temporaries.
    pub(crate) fn cond_value(&mut self, cond: &HExpr) -> String {
        self.begin_frame();
        let v = self.expr(cond);
        if self.frames.last().unwrap().is_empty() {
            self.frames.pop();
            return v.c;
        }
        let t = self.tmp();
        self.line(format!("bool {t} = {};", v.c));
        self.end_frame();
        t
    }

    // ------------------------------------------------------------ expressions
}
