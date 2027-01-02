//! Strings written straight into the buffer that will hold them.
//!
//! A function whose result is one interpolation, or one string that it
//! only appends to and then returns, gets a second C function, its name
//! with `__into`, that writes the same text into its caller's buffer
//! instead of making a string. Where such a call is a hole of an
//! interpolation, an argument of `print` or a string pushed onto the
//! string an `__into` function is writing, the `__into` version is
//! called, so a value made of nested parts (std.json's `encode` of a
//! record holding records and arrays) is written into one buffer, with no
//! string per part.
//!
//! An accumulator's plain version is its `__into` version writing into a
//! buffer of its own (`wraps`), so the parts it pushes are written
//! straight in wherever it is called, and the finished buffer becomes the
//! string without a copy (runtime fmt.c).
//!
//! The text is the same: the `__into` function evaluates the same
//! expressions in the same order and writes what the string would have
//! held. Its value is NULL, and it fails as the function does: what it
//! wrote is left in the caller's buffer, which the caller drops, since
//! its own `?` fails too.
use super::*;
use fastc_check::visit::by_ref::{walk_expr, walk_stmt, Node};

/// How a function's result can be written into a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Writer {
    /// Its last statement returns an interpolation, or a call to a
    /// writer, and nothing returns earlier.
    Result,
    /// It starts with `mut out = text`, only pushes onto `out`, and ends
    /// by returning `out`; nothing returns earlier.
    Accumulate(LocalId),
}

/// Whether `f` can be written into a buffer, and how.
pub(crate) fn writer_kind(f: &HFn) -> Option<Writer> {
    if f.is_generic() || f.ret != Ty::Str {
        return None;
    }
    let (last, rest) = f.body.stmts.split_last()?;
    let HStmtKind::Return(Some(result)) = &last.kind else { return None };
    // A `return` anywhere else, even inside a `catch`, would leave with
    // a string rather than write it.
    let mut early = false;
    let mut find = |n: Node<'_>| {
        if let Node::Stmt(HStmt { kind: HStmtKind::Return(_), .. }) = n {
            early = true;
        }
    };
    for s in rest {
        walk_stmt(s, &mut find);
    }
    walk_expr(result, &mut find);
    if early {
        return None;
    }
    match &result.kind {
        HExprKind::Interp(_) => Some(Writer::Result),
        _ if writer_call(result).is_some() => Some(Writer::Result),
        HExprKind::Local(out) => accumulates(*out, rest).then_some(Writer::Accumulate(*out)),
        _ => None,
    }
}

/// Whether `rest` starts by binding `out` to a string and then only
/// pushes onto it: `out` isn't read, assigned or changed any other way.
fn accumulates(out: LocalId, rest: &[HStmt]) -> bool {
    let Some((first, body)) = rest.split_first() else { return false };
    let HStmtKind::Let { local, value } = &first.kind else { return false };
    if *local != out || value.ty != Ty::Str {
        return false;
    }
    let mut ok = true;
    let mut check = |n: Node<'_>| match n {
        Node::Expr(e) => match &e.kind {
            HExprKind::Local(id) if *id == out => ok = false,
            HExprKind::Push(place, _) if place.local == out && !place.path.is_empty() => ok = false,
            HExprKind::Append(place, _) | HExprKind::Pop(place) | HExprKind::Remove(place, _) if place.local == out => ok = false,
            _ => {}
        },
        Node::Stmt(s) => match &s.kind {
            HStmtKind::Let { local, .. } | HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. } if *local == out => ok = false,
            HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } if place.local == out => ok = false,
            _ => {}
        },
    };
    walk_expr(value, &mut check);
    for s in body {
        walk_stmt(s, &mut check);
    }
    ok
}

/// The writers called where an `__into` version would be used: in an
/// interpolation's hole, as `print`'s argument or pushed onto a string.
pub(crate) fn fused_calls(prog: &HProgram) -> HashMap<usize, Writer> {
    let kinds: HashMap<usize, Writer> = prog.fns.iter().enumerate()
        .filter_map(|(i, f)| writer_kind(f).map(|w| (i, w))).collect();
    let mut used = HashMap::new();
    let note = |e: &HExpr, used: &mut HashMap<usize, Writer>| {
        if let Some(idx) = writer_call(e) {
            if let Some(&w) = kinds.get(&idx) {
                used.insert(idx, w);
            }
        }
    };
    for f in prog.fns.iter().filter(|f| !f.is_generic()) {
        for s in &f.body.stmts {
            walk_stmt(s, &mut |n| {
                let Node::Expr(e) = n else { return };
                match &e.kind {
                    HExprKind::Interp(pieces) => {
                        for p in pieces {
                            if let HPiece::Hole(h, None) = p {
                                note(h, &mut used);
                            }
                        }
                    }
                    HExprKind::Builtin(Builtin::Print(_), args) => args.iter().for_each(|a| note(a, &mut used)),
                    HExprKind::Push(_, x) => note(x, &mut used),
                    _ => {}
                }
            });
        }
    }
    // A writer used this way that ends with a call to another writer
    // writes that one into the buffer too.
    let mut todo: Vec<usize> = used.keys().copied().collect();
    while let Some(i) = todo.pop() {
        let Some(HStmt { kind: HStmtKind::Return(Some(result)), .. }) = prog.fns[i].body.stmts.last() else { continue };
        if let Some(callee) = writer_call(result) {
            if let Some(&w) = kinds.get(&callee) {
                if used.insert(callee, w).is_none() {
                    todo.push(callee);
                }
            }
        }
    }
    // An accumulator's plain version is its `__into` version writing into
    // a buffer of its own (`wraps`), so every accumulator gets one, called
    // from a fused position or not.
    for (&i, &w) in &kinds {
        if matches!(w, Writer::Accumulate(_)) {
            used.insert(i, w);
        }
    }
    used.retain(|i, _| !prog.fns[*i].is_generic());
    used
}

/// Whether `f`'s plain version is written as a call to its `__into`
/// version. An accumulator's plain version would push each part onto a
/// string, copying it in; through `__into`, parts that are writers are
/// written straight into one buffer. Only functions the semantic passes
/// leave as written: the `__into` version emits each statement as is.
pub(crate) fn wraps(f: &HFn, w: Writer, plain: bool) -> bool {
    matches!(w, Writer::Accumulate(_))
        && (plain || fastc_check::semantic::regions(f).iter().all(|r| matches!(r.action, fastc_check::semantic::Action::Original)))
}

/// The function `e` calls, when `e` is a call or a call with `?` whose
/// value is a string.
pub(crate) fn writer_call(e: &HExpr) -> Option<usize> {
    if e.ty != Ty::Str {
        return None;
    }
    match &e.kind {
        HExprKind::Call(idx, _) => Some(*idx),
        HExprKind::Try(inner) => match &inner.kind {
            HExprKind::Call(idx, _) if matches!(inner.ty, Ty::Fail(..)) => Some(*idx),
            _ => None,
        },
        _ => None,
    }
}

/// The buffer an `__into` function writes into.
pub(crate) const OUT: &str = "(*fc_out)";

impl Gen<'_> {
    pub(crate) fn signature_into(&self, f: &HFn) -> String {
        let sig = self.signature(f);
        let name = fn_name(f);
        let at = sig.find(&format!(" {name}(")).expect("a signature names its function") + 1;
        let (head, tail) = sig.split_at(at);
        let params = &tail[name.len() + 1..];
        let params = if params == "void)" { ")".to_string() } else { format!(", {params}") };
        format!("{head}{name}__into(FcBuf *fc_out{params}")
    }

    /// `f`'s plain version, written as its `__into` version filling a
    /// buffer of its own: the text, or the failure with the buffer
    /// dropped. Parameters pass straight through, owned as they would be.
    pub(crate) fn wrapper(&mut self, f: &HFn) {
        self.src_line(f.line);
        let sig = self.signature(f);
        let name = fn_name(f);
        let mut args = vec!["&fc_b".to_string()];
        args.extend(f.params.iter().filter(|&&p| f.locals[p].ty != Ty::Unit).map(|&p| local_name(f, p)));
        let call = format!("{name}__into({})", args.join(", "));
        self.line(format!("{sig} {{"));
        self.indent += 1;
        self.line("FcBuf fc_b = {0};");
        match &f.errs {
            Some(errs) => {
                let res = self.ctype(&Ty::Fail(Box::new(f.ret.clone()), errs.clone()));
                self.line(format!("{res} fc_r = {call};"));
                self.line("if (fc_r.tag != 0u) {");
                self.line("    fc_buf_drop(&fc_b);");
                self.line("    return fc_r;");
                self.line("}");
                self.line("fc_r.u.ok = fc_buf_finish(&fc_b);");
                self.line("return fc_r;");
            }
            None => {
                self.line(format!("(void){call};"));
                self.line("return fc_buf_finish(&fc_b);");
            }
        }
        self.indent -= 1;
        self.line("}");
        self.line("");
    }

    /// `f`'s `__into` version.
    pub(crate) fn function_into(&mut self, f: &HFn, w: Writer) {
        self.into = Some(w);
        self.function(f);
        self.into = None;
    }

    /// Writes `h`, a call to a function with an `__into` version, into
    /// `buf` through that version. False when `h` isn't such a call.
    pub(crate) fn write_call(&mut self, buf: &str, h: &HExpr) -> bool {
        let Some(idx) = writer_call(h) else { return false };
        if !self.writers.contains_key(&idx) {
            return false;
        }
        let (call_expr, fails) = match &h.kind {
            HExprKind::Try(inner) => (&**inner, Some(&inner.ty)),
            _ => (h, None),
        };
        let HExprKind::Call(_, args) = &call_expr.kind else { unreachable!("writer_call found a call") };
        self.referenced_functions.insert(idx);
        let name = fn_name(&self.prog.fns[idx]);
        let vals = self.call_args(idx, args);
        let mut list = vec![format!("&{buf}")];
        list.extend(vals.into_iter().map(|v| v.c));
        let call = format!("{name}__into({})", list.join(", "));
        match fails {
            None => self.line(format!("(void){call};")),
            Some(Ty::Fail(_, errs)) => {
                let t = self.tmp();
                let ct = self.ctype(&call_expr.ty);
                self.line(format!("{ct} {t} = {call};"));
                self.line(format!("if ({t}.tag != 0u) {{"));
                self.indent += 1;
                self.leave_with_error(&format!("{t}.u.err"), errs, false);
                self.indent -= 1;
                self.line("}");
            }
            Some(_) => unreachable!("writer_call checked the call can fail"),
        }
        true
    }

    /// An interpolation's pieces, written into `buf`.
    pub(crate) fn pieces_into(&mut self, buf: &str, pieces: &[HPiece]) {
        for p in pieces {
            match p {
                HPiece::Lit(s) => {
                    let lit = c_str(s);
                    self.line(format!("fc_buf_add(&{buf}, {lit}, {});", s.len()));
                }
                HPiece::Hole(h, spec) => self.fmt_into(buf, h, spec.as_ref(), true),
            }
        }
    }

    /// In an `__into` function, its last statement: the result written,
    /// then NULL returned.
    pub(crate) fn return_into(&mut self, value: &HExpr) {
        self.begin_frame();
        match &value.kind {
            HExprKind::Interp(pieces) => self.pieces_into(OUT, pieces),
            HExprKind::Local(_) => {} // an accumulator: already written
            _ => self.fmt_into(OUT, value, None, true),
        }
        self.end_frame();
        self.release_scopes_from(0);
        let ret = self.ret_ok(Some("NULL"));
        self.line(ret);
    }

    /// In an `__into` function that accumulates, `mut out = value`:
    /// `value` written.
    pub(crate) fn start_into(&mut self, value: &HExpr) {
        self.begin_frame();
        match &value.kind {
            HExprKind::Interp(pieces) => self.pieces_into(OUT, pieces),
            // A long text is written once, as a static all its uses share.
            HExprKind::Str(s) if s.len() > LONG_TEXT => {
                let lit = self.shared_lit(s);
                self.line(format!("fc_buf_add(&{OUT}, {lit}->ptr, {lit}->len);"));
            }
            HExprKind::Str(s) => {
                let lit = c_str(s);
                self.line(format!("fc_buf_add(&{OUT}, {lit}, {});", s.len()));
            }
            _ => self.fmt_into(OUT, value, None, true),
        }
        self.end_frame();
    }
}

/// Text longer than this is written as a shared static, not in place.
pub(crate) const LONG_TEXT: usize = 64;
