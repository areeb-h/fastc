//! Expressions, formatting and builtins.

use super::*;

impl Gen<'_> {
    pub(crate) fn expr(&mut self, e: &HExpr) -> V {
        if let Some(i) = self.read_early.iter().position(|(p, _)| *p == e as *const HExpr as usize) {
            return self.read_early.remove(i).1;
        }
        if self.proofs.chains.contains(&(e as *const HExpr as usize)) {
            return self.fused_chain(e);
        }
        if self.proofs.reuses.get(&(e as *const HExpr as usize)) == Some(&fastc_check::ownership::Form::LastUse) {
            return self.reused_each(e, fastc_check::ownership::Form::LastUse);
        }
        match &e.kind {
            HExprKind::Int(v) => V::plain(int_lit(*v, &e.ty)),
            HExprKind::Float(v) => V::plain(c_float(*v)),
            HExprKind::Decimal(v) => V::plain(crate::decimal::literal(*v, &e.ty)),
            HExprKind::Bool(b) => V::plain(if *b { "true" } else { "false" }),
            HExprKind::ApiDoc(_) => unreachable!("the checker writes every OpenAPI document before emission"),
            HExprKind::Str(s) => {
                let l = self.shared_lit(s);
                V::plain(l)
            }
            HExprKind::Local(_) if e.ty == Ty::Unit => V::plain("/* nothing */"),
            HExprKind::Local(id) => {
                let c = self.read_local(*id);
                self.note_move(e, *id, &c);
                V::plain(c)
            }
            HExprKind::Interp(pieces) => {
                let b = self.tmp();
                self.line(format!("FcBuf {b} = {{0}};"));
                self.pend_buf(&b);
                self.pieces_into(&b, pieces);
                self.unpend_buf(&b);
                self.materialize(&Ty::Str, format!("fc_buf_finish(&{b})"), true)
            }
            HExprKind::LogWrite(w) => {
                self.log_write(w);
                V::plain("/* nothing */")
            }
            HExprKind::Array(items) => {
                let elem = match &e.ty {
                    Ty::Array(t) => (**t).clone(),
                    _ => unreachable!(),
                };
                let d = self.desc(&elem);
                let a = self.materialize(&e.ty, format!("fc_arr_new({d}, {})", items.len()), true);
                for it in items {
                    let v = self.expr(it);
                    let o = self.take(v, &elem);
                    let t = self.tmp();
                    let wipe = if self.is_secret(&elem) { format!(" fc_wipe(&{t}, sizeof({t}));") } else { String::new() };
                    self.line(format!("{{ {} {t} = {o}; fc_arr_push(&{}, &{t});{wipe} }}", self.ctype(&elem), a.c));
                }
                a
            }
            HExprKind::IntNeg(x) => {
                let v = self.expr(x);
                V::plain(format!("fc_neg{}({}, FC_LOC)", int_suffix(&e.ty), v.c))
            }
            HExprKind::BitNot(x) => {
                let v = self.expr(x);
                V::plain(match &e.ty {
                    Ty::Fixed(f) => format!("(({})~({}))", fixed_c(*f), v.c),
                    _ => format!("(~({}))", v.c),
                })
            }
            HExprKind::FloatNeg(x) => {
                let v = self.expr(x);
                V::plain(format!("(-({}))", v.c))
            }
            HExprKind::Not(x) => {
                let v = self.expr(x);
                V::plain(format!("(!({}))", v.c))
            }
            HExprKind::Arith(op, a, b) => {
                let x = self.operand(a, b);
                let y = self.expr(b);
                if self.omits_int(e) {
                    let op = match op {
                        Arith::IntAdd => "ADD",
                        Arith::IntSub => "SUB",
                        Arith::IntMul => "MUL",
                        _ => unreachable!("omits_int takes only these"),
                    };
                    // Narrow the operation only when both inputs and its
                    // result fit signed 32 bits; widen before any consumer.
                    let fits = |e: &HExpr| self.int_bound(e).is_some_and(|b|
                        b.lo >= i64::from(i32::MIN) && b.hi <= i64::from(i32::MAX));
                    if fits(a) && fits(b) && fits(e) {
                        return V::plain(format!("FC_RANGE_{op}32({}, {}, FC_LOC)", x.c, y.c));
                    }
                    return V::plain(format!("FC_RANGE_{op}({}, {}, FC_LOC)", x.c, y.c));
                }
                if let Some(c) = self.proven_arith(e, *op, &x.c, &y.c) {
                    return V::plain(c);
                }
                V::plain(arith(*op, &a.ty, &b.ty, &x.c, &y.c))
            }
            HExprKind::Cmp(op, a, b) => {
                let x = self.operand(a, b);
                let y = self.expr(b);
                if a.ty == Ty::Float && !matches!(op, Cmp::Eq | Cmp::Ne) && self.omits_nan(a, b) {
                    // Neither side can be NaN: C's plain comparison, as for ints.
                    let side = |x: &str| format!("FC_RANGE_FLOAT({x}, FC_LOC)");
                    return V::plain(self.compare(*op, &Ty::Int, &side(&x.c), &side(&y.c)));
                }
                V::plain(self.compare(*op, &a.ty, &x.c, &y.c))
            }
            HExprKind::And(a, b) | HExprKind::Or(a, b) => {
                let is_and = matches!(e.kind, HExprKind::And(..));
                let x = self.expr(a);
                let (code, (y, simple)) = self.capture(|g| {
                    g.indent += 1;
                    g.begin_frame();
                    let y = g.expr(b);
                    let simple = g.frames.last().unwrap().is_empty();
                    g.indent -= 1;
                    (y, simple)
                });
                let frame = self.frames.pop().unwrap();
                if simple && code.is_empty() {
                    let op = if is_and { "&&" } else { "||" };
                    return V::plain(format!("({} {op} {})", x.c, y.c));
                }
                let t = self.tmp();
                self.line(format!("bool {t} = {};", x.c));
                self.line(format!("if ({}{t}) {{", if is_and { "" } else { "!" }));
                self.out.push_str(&code);
                self.indent += 1;
                self.frames.push(frame);
                self.line(format!("{t} = {};", y.c));
                self.end_frame();
                self.indent -= 1;
                self.line("}");
                V::plain(t)
            }
            HExprKind::IfElse(_, a, _) if matches!(&a.kind, HExprKind::LogWrite(w) if w.level < self.log_floor) => V::plain("/* nothing */"),
            HExprKind::IfElse(c, a, b) => self.if_else(&e.ty, c, a, b),
            HExprKind::Call(idx, args) => {
                self.referenced_functions.insert(*idx);
                if self.suspends(*idx) {
                    return self.suspending_call(e, *idx, args);
                }
                if self.string_match && args.len() == 1
                    && self.read_only_views.get(*idx).copied().is_some_and(string_match::ViewDecision::eligible)
                {
                    if let Some(view) = self.classifier_slice_view(&args[0]) {
                        let call = format!("{}({view})", fn_name(&self.prog.fns[*idx]));
                        return self.materialize(&e.ty, call, false);
                    }
                }
                let name = fn_name(&self.prog.fns[*idx]);
                let vals = self.call_args(*idx, args);
                let call = format!("{name}({})", vals.iter().map(|v| v.c.as_str()).collect::<Vec<_>>().join(", "));
                if e.ty == Ty::Unit {
                    self.line(format!("{call};"));
                    V::plain("/* nothing */")
                } else {
                    self.materialize(&e.ty, call, true)
                }
            }
            HExprKind::ExternCall(idx, args) => {
                let mark = self.read_in_order(args);
                let v = self.extern_call(*idx, args, &e.ty);
                self.read_early.truncate(mark);
                v
            }
            HExprKind::Builtin(Builtin::Enumerate, args) => self.enumerate(&args[0], &e.ty),
            HExprKind::Builtin(b @ (Builtin::TaskCall | Builtin::TaskLast | Builtin::TaskResume | Builtin::TaskCancel
                | Builtin::TaskDue | Builtin::TaskExpired | Builtin::TaskWait | Builtin::TaskCount), args) => self.task_builtin(*b, args, &e.ty),
            HExprKind::Builtin(Builtin::Par(op), args) => self.par_call(*op, args, &e.ty),
            HExprKind::Builtin(b, args) => {
                let mark = self.read_in_order(args);
                let v = self.builtin(*b, args, &e.ty);
                self.read_early.truncate(mark);
                v
            }
            HExprKind::Inline { binds, body, at } => self.inline(binds, body, *at),
            HExprKind::Each { op, arr, init, lambda } => {
                let v = self.each(*op, arr, init.as_deref(), lambda, &e.ty);
                if let Some(chain) = self.proofs.stages.get(&(e as *const HExpr as usize)) {
                    self.line(format!("/* chain stage: {} of chain {chain} */", v.c));
                }
                if let Some(reuse) = self.proofs.candidates.get(&(e as *const HExpr as usize)) {
                    self.line(format!("/* reuse candidate: {} of reuse {reuse} */", v.c));
                }
                v
            }
            HExprKind::Lambda(_) | HExprKind::CallParam(..) => unreachable!("specialized before code generation"),
            HExprKind::MakeFn(..) | HExprKind::CallFn(..) => unreachable!("lowered to sum types before code generation"),
            HExprKind::Push(place, x) => self.place_push(place, x),
            HExprKind::WriteBytes { place, order, at, value } => self.write_bytes(place, *order, at.as_deref(), value),
            HExprKind::Append(place, xs) => self.place_append(place, xs),
            HExprKind::Pop(place) => self.place_pop(place, &e.ty),
            HExprKind::Truncate(place, n) => self.place_truncate(place, n),
            HExprKind::Sort(place, range) => self.place_sort(place, range.as_deref()),
            HExprKind::Remove(place, key) => self.place_remove(place, key, &e.ty),
            HExprKind::Map(entries) => self.map_value(&e.ty, entries),
            HExprKind::Key { map, key } => {
                let m = self.expr(map);
                // The map is read first: held when the key may change it.
                let m = if self.changes_state(key) { self.snapshot(m, map) } else { m };
                let k = self.expr(key);
                let k = self.addr(&key.ty, k);
                let ct = self.ctype(&e.ty);
                // Borrowed from the map, which stays alive for the statement.
                self.materialize(&e.ty, format!("*({ct} const *)fc_map_get_or_panic({}, {k}, FC_LOC)", m.c), false)
            }
            HExprKind::Record { spread, fields } => self.record_value(&e.ty, spread.as_deref(), fields),
            HExprKind::Tuple(items) => self.tuple_value(&e.ty, items),
            HExprKind::Variant { tag, fields } => self.variant_value(&e.ty, *tag, fields),
            HExprKind::Match { scrut, arms } => self.match_value(&e.ty, scrut, arms),
            HExprKind::None => V::plain(self.zero(&e.ty)),
            HExprKind::Some(x) => {
                let v = self.expr(x);
                let o = self.take(v, &x.ty);
                let some = self.opt_some(&e.ty, &o);
                self.materialize(&e.ty, some, true)
            }
            HExprKind::Try(x) => self.try_value(x, &e.ty),
            HExprKind::Fallible { body, value, .. } => self.fallible(body, value.as_deref(), &e.ty),
            HExprKind::Catch { value, bind, handler } => self.catch_value(value, *bind, handler, &e.ty),
            HExprKind::Field(base, i) => self.field_value(e, base, *i),
            HExprKind::Index { arr, index, from_end } if matches!(arr.ty, Ty::Block(_)) => {
                let a = self.expr(arr);
                let i = self.expr(index);
                let ct = self.ctype(&e.ty);
                if let (HExprKind::Local(x), HExprKind::Local(y), false) = (&arr.kind, &index.kind, from_end) {
                    if self.trusted.contains(&(*x, *y)) {
                        return V::plain(format!("(({ct} *)({a}).ptr)[FC_RANGE_IDX(({a}).len, {}, FC_LOC)]", i.c, a = a.c));
                    }
                }
                V::plain(format!("(({ct} *)({a}).ptr)[fc_block_idx({a}, {}, {from_end}, FC_LOC)]", i.c, a = a.c))
            }
            HExprKind::Index { arr, index, from_end } if self.changes_state(index) => {
                // The array is read first: held when the index may change
                // it, and indexed through the copy.
                let a = self.expr(arr);
                let a = self.snapshot(a, arr);
                let i = self.expr(index);
                // A narrowed local's elements keep their stored width.
                let ct = match &arr.kind {
                    HExprKind::Local(id) => self.narrow_type(*id).map(|(ct, _)| ct.to_owned()).unwrap_or_else(|| self.ctype(&e.ty)),
                    _ => self.ctype(&e.ty),
                };
                self.materialize(&e.ty, format!("(({ct} *){a}->data)[fc_idx({a}, {}, {from_end}, FC_LOC)]", i.c, a = a.c), false)
            }
            HExprKind::Index { arr, index, from_end } => {
                let a = self.expr(arr);
                let i = self.expr(index);
                let ct = match &arr.kind {
                    HExprKind::Local(id) => self.narrow_type(*id).map(|(ct, _)| ct.to_owned()).unwrap_or_else(|| self.ctype(&e.ty)),
                    _ => self.ctype(&e.ty),
                };
                // Elements through the copy's `restrict` pointer (noalias.rs).
                let elems = match &arr.kind {
                    HExprKind::Local(x) => self.restrict_ptr(*x, index),
                    _ => None,
                }
                .unwrap_or_else(|| format!("(({ct} *){a}->data)", a = a.c));
                if let (HExprKind::Local(x), false) = (&arr.kind, from_end) {
                    if self.index_proven(*x, index) {
                        let at = self.proven_position(&a.c, &i.c);
                        return self.materialize(&e.ty, format!("{elems}[{at}]"), false);
                    }
                }
                // Borrowed from the array, which stays alive for the statement.
                self.materialize(&e.ty, format!("{elems}[fc_idx({a}, {}, {from_end}, FC_LOC)]", i.c, a = a.c), false)
            }
        }
    }

    pub(crate) fn if_else(&mut self, ty: &Ty, c: &HExpr, a: &HExpr, b: &HExpr) -> V {
        let (then_facts, else_facts) = self.facts(c);
        let cv = self.expr(c);
        // Pure, non-heap branches become a C conditional expression.
        let (code_a, (va, simple_a)) = self.capture(|g| {
            g.indent += 1;
            g.begin_frame();
            let mark = g.assume(then_facts);
            let v = g.expr(a);
            g.nonneg.truncate(mark);
            (v, g.frames.last().unwrap().is_empty())
        });
        // The else branch can't see the then branch's temporaries: a
        // failure in it must not release them.
        self.indent -= 1;
        let frame_a = self.frames.pop().unwrap();
        let (code_b, (vb, simple_b)) = self.capture(|g| {
            g.indent += 1;
            g.begin_frame();
            let mark = g.assume(else_facts);
            let v = g.expr(b);
            g.nonneg.truncate(mark);
            (v, g.frames.last().unwrap().is_empty())
        });
        // capture() left the else frame pushed and indent raised
        self.indent -= 1;
        let frame_b = self.frames.pop().unwrap();
        if *ty != Ty::Unit && !ty.needs_drop() && simple_a && simple_b && code_a.is_empty() && code_b.is_empty() {
            return V::plain(format!("({} ? {} : {})", cv.c, va.c, vb.c));
        }
        let result = if *ty == Ty::Unit { None } else { Some(self.tmp()) };
        if let Some(r) = &result {
            self.line(format!("{} {r} = {};", self.ctype(ty), self.zero(ty)));
        }
        for (i, (code, v, frame)) in [(code_a, va, frame_a), (code_b, vb, frame_b)].into_iter().enumerate() {
            self.line(if i == 0 { format!("if ({}) {{", bare(&cv.c)) } else { "} else {".to_string() });
            self.out.push_str(&code);
            self.indent += 1;
            self.frames.push(frame);
            if let Some(r) = &result {
                let o = self.take(v, ty);
                self.line(format!("{r} = {o};"));
            }
            self.end_frame();
            self.indent -= 1;
        }
        self.line("}");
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

    /// `h` formatted into `buf`. With `fuse`, a call to a function with an
    /// `__into` version writes into `buf` itself (writer.rs); `buf` must
    /// then be a buffer dropped if the statement leaves early.
    pub(crate) fn fmt_into(&mut self, buf: &str, h: &HExpr, spec: Option<&FmtSpec>, fuse: bool) {
        if fuse && spec.is_none() && self.write_call(buf, h) {
            return;
        }
        let v = self.expr(h);
        if spec.is_none() && h.ty == Ty::Str {
            self.line(format!("fc_buf_str(&{buf}, {});", v.c));
            return;
        }
        if spec.is_none() && h.ty == Ty::Int {
            self.line(format!("fc_buf_int(&{buf}, {});", v.c));
            return;
        }
        let d = self.desc(&h.ty);
        let t = self.tmp();
        let spec = match spec {
            None => "NULL".to_string(),
            Some(s) => format!(
                "&(FcSpec){{ {}, {}, {} }}",
                s.align.map(|c| format!("'{c}'")).unwrap_or_else(|| "0".into()),
                s.width.map(|w| w as i64).unwrap_or(-1),
                s.prec.map(|p| p as i64).unwrap_or(-1)
            ),
        };
        self.line(format!("{{ {} {t} = {}; fc_fmt(&{buf}, {d}, &{t}, {spec}); }}", self.ctype(&h.ty), v.c));
    }

    /// An enabled std.log event (ADR 0063 section 12): the message, then
    /// each field, formatted with the runtime's formatter into std.log's
    /// fixed buffer and handed to std/log.c, which escapes, cuts and
    /// queues the line. Nothing is allocated.
    fn log_write(&mut self, w: &LogWrite) {
        let b = self.tmp();
        self.line(format!("FcBuf *{b} = fastc_log_text();"));
        for p in &w.message {
            match p {
                HPiece::Lit(s) => self.line(format!("fc_buf_add({b}, {}, {});", c_str(s), s.len())),
                HPiece::Hole(h, spec) => self.fmt_into(&format!("(*{b})"), h, spec.as_ref(), false),
            }
        }
        self.line(format!("fastc_log_begin({}, {}, {}, {}, {b});", w.level, c_str(&w.event), c_str(&w.module), c_str(&w.at)));
        for (i, (key, v)) in w.fields.iter().enumerate() {
            let f = self.tmp();
            self.line(format!("FcBuf *{f} = fastc_log_text();"));
            self.fmt_into(&format!("(*{f})"), v, None, false);
            let d = self.desc(&v.ty);
            self.line(format!("fastc_log_field({}, {}, {d}, {f});", i32::from(i == 0), c_str(key)));
        }
        self.line("fastc_log_end();");
    }

    /// The arguments of a call to function `idx`, in C, evaluated left to
    /// right. A `mut` argument is passed by address: the callee changes the
    /// caller's variable in place (ADR 0073). An argument followed by one
    /// that changes state is held in a temporary first, so it keeps its
    /// value from before the change. Both the plain call and the `__into`
    /// call (writer.rs) go through here.
    pub(crate) fn call_args(&mut self, idx: usize, args: &[HExpr]) -> Vec<V> {
        let by_ref: Vec<usize> = fastc_check::hir::mut_args(self.prog, idx, args).map(|(i, _)| i).collect();
        let callee = &self.prog.fns[idx];
        let lent: Vec<bool> = (0..args.len()).map(|i| callee.params.get(i).is_some_and(|&p| callee.locals[p].borrow.is_some())).collect();
        let pending = self.pending_blocks.len();
        let vals: Vec<V> = args.iter().enumerate().map(|(i, a)| match (&a.kind, by_ref.contains(&i)) {
            (HExprKind::Local(id), true) => V::plain(format!("&{}", self.names[*id])),
            _ => {
                let v = self.expr(a);
                let later = &args[i + 1..];
                // A block made for the call is owned by nothing until the
                // call: in a resumable function it is held, so a
                // cancellation in a later argument frees it.
                let made = match &a.ty {
                    Ty::Block(et) if self.frame_mode && !matches!(a.kind, HExprKind::Local(_)) && !lent[i] && !later.is_empty() => Some(self.ctype(et)),
                    _ => None,
                };
                let v = if made.is_some() || later.iter().any(|l| self.must_follow(a, l)) { self.snapshot(v, a) } else { v };
                if let Some(et) = made {
                    self.pending_blocks.push((v.c.clone(), et));
                }
                v
            }
        // An argument of type nothing is evaluated, in its place, and not
        // passed: the copy taking it has no such parameter.
        }).collect();
        // Every argument has run, so nothing can fail before the call: it
        // takes the counts it owns (O7),
        let vals = vals.into_iter().zip(args).enumerate().filter(|(_, (_, a))| a.ty != Ty::Unit)
            .map(|(i, (v, a))| if self.owns_param_of(idx, i) { V::plain(self.take(v, &a.ty)) } else { v }).collect();
        // and the blocks.
        self.pending_blocks.truncate(pending);
        vals
    }

    /// Operand `a`, evaluated now when `later`, evaluated after it, must
    /// see it finished (see `must_follow`).
    pub(crate) fn operand(&mut self, a: &HExpr, later: &HExpr) -> V {
        let v = self.expr(a);
        if self.must_follow(a, later) { self.snapshot(v, a) } else { v }
    }

    /// Whether `later` must run only after `a` has been evaluated in full,
    /// so `a` is held in a temporary rather than left in the C expression
    /// that `later` joins. Operands are evaluated left to right, and a
    /// panic stops the ones after it (language spec, "Evaluation order"):
    /// - `later` may change a variable through a `mut` parameter (ADR
    ///   0073), which a plain read of `a` would see;
    /// - `a` may panic and `later` may panic or act. C leaves the order of
    ///   a call's arguments unspecified, so in `fc_add(fc_mul(a, a), fc_mul(b, b))`
    ///   GCC reported `b * b`'s overflow and Clang `a * a`'s; and a call in
    ///   `later` is hoisted into a statement before the expression, so in
    ///   `a * a + noisy(7)` it ran, and printed, before `a * a` panicked.
    pub(crate) fn must_follow(&self, a: &HExpr, later: &HExpr) -> bool {
        self.changes_state(later) || (!self.quiet(a) && !self.quiet(later))
    }

    /// Whether `e`'s C can neither panic nor have an effect: literals,
    /// locals, fields, and operators that can't fail on such operands.
    /// Conservative: anything else is assumed to panic or act.
    fn quiet(&self, e: &HExpr) -> bool {
        match &e.kind {
            HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_)
            | HExprKind::Local(_) | HExprKind::None => true,
            HExprKind::Not(x) | HExprKind::BitNot(x) | HExprKind::FloatNeg(x) | HExprKind::Field(x, _) => self.quiet(x),
            HExprKind::Arith(op, a, b) => {
                let cant_fail = match op {
                    Arith::FloatAdd | Arith::FloatSub | Arith::FloatMul | Arith::FloatDiv | Arith::IntDivFloat
                    | Arith::BitAnd | Arith::BitOr | Arith::BitXor => true,
                    // Emitted without a check when its interval is proven.
                    Arith::IntAdd | Arith::IntSub | Arith::IntMul => self.omits_int(e),
                    Arith::IntDiv | Arith::IntMod | Arith::Shl | Arith::Shr => false,
                };
                cant_fail && self.quiet(a) && self.quiet(b)
            }
            // Ordering floats panics on NaN, unless neither side can be NaN.
            HExprKind::Cmp(op, a, b) if a.ty == Ty::Float && !matches!(op, Cmp::Eq | Cmp::Ne)
                && !self.omits_nan(a, b) => false,
            HExprKind::Cmp(_, a, b) | HExprKind::And(a, b) | HExprKind::Or(a, b) => self.quiet(a) && self.quiet(b),
            // An array's count reads its header.
            HExprKind::Builtin(Builtin::ArrCount, args) => args.iter().all(|a| self.quiet(a)),
            _ => false,
        }
    }

    /// Reads, left to right, each argument before the last one that must
    /// follow an earlier one (one that changes a `mut` variable, or one
    /// that may panic or act after one that may panic), so the builtin or
    /// `extern` call, whatever order it evaluates its arguments in, sees
    /// their values from before the change (`p.text.byte_at(advance(p))`)
    /// and the first panic is the leftmost. Returns where this call's
    /// entries start: the caller drops any the call didn't read, which
    /// are owned temporaries freed with the statement.
    fn read_in_order(&mut self, args: &[HExpr]) -> usize {
        let mark = self.read_early.len();
        // The last argument that some earlier one must finish before (see
        // `must_follow`): arguments before it are read now, in order.
        let Some(last) = (1..args.len()).rev()
            .find(|&j| args[..j].iter().any(|a| self.must_follow(a, &args[j]))) else { return mark };
        for (i, a) in args[..last].iter().enumerate() {
            if matches!(a.kind, HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_)) {
                continue;
            }
            // Only an argument that a later one must follow is read now; the
            // rest can't panic, act or see a change, so where they are read
            // doesn't matter, and a local left in place keeps its own facts
            // (a last use stays a read rather than becoming a move).
            if !args[i + 1..].iter().any(|l| self.must_follow(a, l)) {
                continue;
            }
            let v = self.expr(a);
            let v = self.snapshot(v, a);
            self.read_early.push((a as *const HExpr as usize, v));
        }
        mark
    }

    /// Whether evaluating `e` may change a variable that was there before
    /// it (see `fastc_check::hir::changes_state`).
    pub(crate) fn changes_state(&self, e: &HExpr) -> bool {
        fastc_check::hir::changes_state(self.prog, e)
    }

    /// `v`, the value of `a`, held in a temporary now: a literal or an
    /// owned temporary already is one; anything else is copied (retained
    /// when it needs freeing).
    pub(crate) fn snapshot(&mut self, v: V, a: &HExpr) -> V {
        if v.owned || matches!(a.kind, HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_)) {
            return v;
        }
        let owned = a.ty.needs_drop();
        let c = self.take(v, &a.ty);
        self.materialize(&a.ty, c, owned)
    }

    pub(crate) fn builtin(&mut self, b: Builtin, args: &[HExpr], ty: &Ty) -> V {
        if let Builtin::Print(out) = b {
            let fd = match out { fastc_check::hir::Out::Stdout => 1, fastc_check::hir::Out::Stderr => 2 };
            // A single native int needs neither a type descriptor nor a
            // formatting buffer. Evaluate it once before writing any output.
            if args.len() == 1 && args[0].ty == Ty::Int {
                let v = self.expr(&args[0]);
                self.line(format!("fc_out_int_line({}, {fd});", v.c));
                return V::plain("/* nothing */");
            }
            // The line is formatted once, in place: an interpolated
            // argument's pieces go straight into it, not into a string of
            // their own first.
            let buf = self.tmp();
            // Its inline bytes from the start: a short line never reaches
            // the growing path.
            self.line(format!("FcBuf {buf} = {{0}}; {buf}.ptr = {buf}.small; {buf}.cap = sizeof {buf}.small;"));
            self.pend_buf(&buf);
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    self.line(format!("fc_buf_add(&{buf}, \" \", 1);"));
                }
                // An argument already read (`read_in_order`, for a later
                // argument that changes what it reads) is used as read:
                // its pieces aren't evaluated a second time.
                let early = self.read_early.iter().any(|(p, _)| *p == a as *const HExpr as usize);
                match &a.kind {
                    HExprKind::Interp(pieces) if !early => for p in pieces {
                        match p {
                            HPiece::Lit(s) => self.line(format!("fc_buf_add(&{buf}, {}, {});", c_str(s), s.len())),
                            HPiece::Hole(h, spec) => self.fmt_into(&buf, h, spec.as_ref(), true),
                        }
                    },
                    // Nor is a writer call made again in place.
                    _ => self.fmt_into(&buf, a, None, !early),
                }
            }
            self.unpend_buf(&buf);
            self.line(format!("fc_out_line(&{buf}, {fd});"));
            return V::plain("/* nothing */");
        }
        if let Builtin::Text(op) = b {
            return self.text(op, args, ty);
        }
        if let Builtin::Map(op) = b {
            return self.map_op(op, args, ty);
        }
        if let Builtin::ArraySlice | Builtin::ArraySliceFrom = b {
            let a = self.expr(&args[0]);
            let lo = self.expr(&args[1]);
            let call = match args.get(2) {
                Some(hi) => {
                    let hi = self.expr(hi);
                    format!("fc_arr_slice({}, {}, {}, FC_LOC)", a.c, lo.c, hi.c)
                }
                None => format!("fc_arr_slice_from({}, {}, FC_LOC)", a.c, lo.c),
            };
            return self.materialize(ty, call, true);
        }
        if b == Builtin::Copy {
            return self.copy_value(&args[0], ty);
        }
        if b == Builtin::Flatten {
            // ADR 0108: the inner arrays' elements, retained, in one array
            // of the inner element type.
            let a = self.expr(&args[0]);
            let Ty::Array(inner) = ty else { unreachable!("flatten gives an array") };
            let d = self.desc(inner);
            return self.materialize(ty, format!("fc_arr_flatten({}, {d}, FC_LOC)", a.c), true);
        }
        if let Builtin::Take | Builtin::ArrayRepeat = b {
            let a = self.expr(&args[0]);
            let n = self.expr(&args[1]);
            let f = if b == Builtin::Take { "fc_arr_take" } else { "fc_arr_repeat" };
            return self.materialize(ty, format!("{f}({}, {}, FC_LOC)", a.c, n.c), true);
        }
        if let Builtin::Min | Builtin::Max = b {
            // Each side once; `a` when they are equal. Floats compare as
            // `<` does, so NaN panics.
            let x = self.expr(&args[0]);
            let y = self.expr(&args[1]);
            let (ta, tb) = (self.tmp(), self.tmp());
            let ct = self.ctype(ty);
            self.line(format!("{ct} {ta} = {};", x.c));
            self.line(format!("{ct} {tb} = {};", y.c));
            let op = if b == Builtin::Min { Cmp::Lt } else { Cmp::Gt };
            return V::plain(format!("({} ? {tb} : {ta})", self.compare(op, ty, &tb, &ta)));
        }
        if let Builtin::Decimal(op) = b {
            return self.decimal(op, args, ty);
        }
        if let Builtin::Wrapping(op @ (Wrap::Add | Wrap::Sub | Wrap::Mul)) = b {
            // ADR 0115: in unsigned 64-bit arithmetic, which wraps without
            // undefined behavior, then converted back to the type, keeping
            // the low bits (two's complement, as GCC and Clang define it).
            let x = self.expr(&args[0]);
            let y = self.expr(&args[1]);
            let (ta, tb) = (self.tmp(), self.tmp());
            let ct = self.ctype(ty);
            self.line(format!("{ct} {ta} = {};", x.c));
            self.line(format!("{ct} {tb} = {};", y.c));
            let op = match op {
                Wrap::Add => '+',
                Wrap::Sub => '-',
                _ => '*',
            };
            return V::plain(format!("(({ct})((uint64_t){ta} {op} (uint64_t){tb}))"));
        }
        match b {
            Builtin::ScratchMark => return V::plain("((int64_t)fc_scratch_mark())"),
            Builtin::ScratchPush => {
                // The stack takes the value over: a borrowed one is retained.
                let v = self.expr(&args[0]);
                let o = self.take(v, &args[0].ty);
                let (t, ct, d) = (self.tmp(), self.ctype(&args[0].ty), self.desc(&args[0].ty));
                self.line(format!("{ct} {t} = {o};"));
                self.line(format!("fc_scratch_push({d}, &{t});"));
                return V::plain("/* nothing */");
            }
            Builtin::ScratchTake => {
                let Ty::Array(et) = ty else { unreachable!("an array") };
                let mark = self.expr(&args[0]).c;
                let d = self.desc(et);
                return self.materialize(ty, format!("fc_scratch_take({d}, (usize)({mark}))"), true);
            }
            _ => {}
        }
        if b == Builtin::ArrContains {
            let Ty::Array(elem) = &args[0].ty else { unreachable!("an array") };
            let a = self.expr(&args[0]);
            let x = self.expr(&args[1]);
            let (ta, n, r, i) = (self.tmp(), self.tmp(), self.tmp(), self.tmp());
            let et = self.ctype(elem);
            self.line(format!("FcArr *{ta} = {};", a.c));
            self.line(format!("{et} {n} = {};", x.c));
            self.line(format!("bool {r} = false;"));
            let eq = self.compare(Cmp::Eq, elem, &format!("(({et} *){ta}->data)[{i}]"), &n);
            self.line(format!("for (size_t {i} = 0; {i} < {ta}->len; {i}++) if ({}) {{ {r} = true; break; }}", bare(&eq)));
            return V::plain(r);
        }
        if let Builtin::ReadBytes(order) = b {
            return self.read_bytes(order, args, ty);
        }
        let x = self.expr(&args[0]).c;
        let c = match b {
            Builtin::Panic => {
                self.line(format!("fc_panic(FC_LOC, \"%.*s\", (int)({x})->len, ({x})->ptr);"));
                "/* nothing */".into()
            }
            Builtin::ArrCount => format!("((int64_t)({x})->len)"),
            Builtin::BlockCount => format!("((int64_t)({x}).len)"),
            Builtin::BlockAlloc => {
                let Ty::Block(et) = ty else { unreachable!("a block") };
                format!("fc_block_alloc(sizeof({}), {x}, FC_LOC)", self.ctype(et))
            }
            Builtin::BlockFree => {
                let Ty::Block(et) = &args[0].ty else { unreachable!("a block") };
                self.line(format!("fc_block_free({x}, sizeof({}), FC_LOC);", self.ctype(et)));
                "/* nothing */".into()
            }
            Builtin::BlockToArray => {
                let Ty::Block(et) = &args[0].ty else { unreachable!("a block") };
                let d = self.desc(et);
                return self.materialize(ty, format!("fc_block_to_array({d}, {x})"), true);
            }
            Builtin::SumInt => format!("fc_arr_sum_int({x}, FC_LOC)"),
            Builtin::SumFloat => format!("fc_arr_sum_float({x})"),
            Builtin::IntToFloat => format!("((double)({x}))"),
            Builtin::IntTo if args[0].ty == *ty => x,
            Builtin::IntTo if widens(&args[0].ty, ty) => format!("(({})({x}))", self.ctype(ty)),
            Builtin::IntTo => {
                let to = match ty {
                    Ty::Fixed(f) => f.name(),
                    _ => "int",
                };
                match &args[0].ty {
                    Ty::Fixed(f) if !f.signed() => format!("fc_to_{to}_u((uint64_t)({x}), FC_LOC)"),
                    _ => format!("fc_to_{to}_s((int64_t)({x}), FC_LOC)"),
                }
            }
            Builtin::IntWrap => format!("(({})({x}))", self.ctype(ty)),
            Builtin::Wrapping(Wrap::Neg) => format!("(({})(UINT64_C(0) - (uint64_t)({x})))", self.ctype(ty)),
            Builtin::FloatToInt => format!("fc_to_int({x}, FC_LOC)"),
            Builtin::IntAbs if self.range_facts != FactUse::Off && self.int_bound(&args[0]).is_some_and(|b| b.lo > i64::from(i32::MIN) && b.hi <= i64::from(i32::MAX)) => format!("FC_RANGE_ABS32({x}, FC_LOC)"),
            Builtin::IntAbs if self.omits_abs(&args[0]) => format!("FC_RANGE_ABS({x}, FC_LOC)"),
            Builtin::IntAbs => format!("fc_iabs({x}, FC_LOC)"),
            Builtin::FloatAbs => format!("fabs({x})"),
            Builtin::Sqrt => format!("sqrt({x})"),
            Builtin::Trunc => format!("trunc({x})"),
            Builtin::Ceil => format!("ceil({x})"),
            Builtin::Floor => format!("floor({x})"),
            Builtin::Round => format!("round({x})"),
            Builtin::Print(_) | Builtin::Enumerate | Builtin::Text(_) | Builtin::Map(_) | Builtin::Take | Builtin::Flatten | Builtin::ArrayRepeat
            | Builtin::ArraySlice | Builtin::ArraySliceFrom | Builtin::Copy | Builtin::ReadBytes(_) | Builtin::ArrContains | Builtin::Min | Builtin::Max
            | Builtin::ScratchMark | Builtin::ScratchPush | Builtin::ScratchTake
            | Builtin::TaskCall | Builtin::TaskLast | Builtin::TaskResume | Builtin::TaskCancel
            | Builtin::TaskDue | Builtin::TaskExpired | Builtin::TaskWait | Builtin::TaskCount
            | Builtin::Wrapping(_) | Builtin::Par(_) | Builtin::Decimal(_) => unreachable!(),
        };
        V::plain(c)
    }
}

/// The smallest and largest values of an integer type.
fn int_range(ty: &Ty) -> Option<(i128, i128)> {
    match ty {
        Ty::Int => Some((i64::MIN.into(), i64::MAX.into())),
        Ty::Fixed(f) => {
            let bits = f.bits();
            Some(if f.signed() { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) })
        }
        _ => None,
    }
}

/// Does every value of `from` fit in `to`? Then `.to()` can't fail,
/// and is a plain C conversion.
fn widens(from: &Ty, to: &Ty) -> bool {
    match (int_range(from), int_range(to)) {
        (Some((lo, hi)), Some((min, max))) => min <= lo && hi <= max,
        _ => false,
    }
}
