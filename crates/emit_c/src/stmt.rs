//! Functions, blocks and statements.

use super::*;

impl Gen<'_> {
    pub(crate) fn function(&mut self, f: &HFn) {
        self.moved = match self.ownership_move {
            FactUse::Off => HashSet::new(),
            FactUse::Proven => self.proofs.moved_locals.get(&(f as *const HFn as usize)).into_iter().flatten().copied().collect(),
            FactUse::Unproven => (0..f.locals.len())
                .filter(|&l| !f.params.contains(&l) && fastc_check::ownership::movable_type(&f.locals[l].ty)).collect(),
        };
        self.pending_moves.clear();
        // A `mut` parameter is read and written through its pointer (ADR 0073).
        self.names = (0..f.locals.len())
            .map(|i| if f.locals[i].by_ref { format!("(*{})", local_name(f, i)) } else { local_name(f, i) }).collect();
        self.local_tys = f.locals.iter().map(|l| l.ty.clone()).collect();
        self.local_mut = f.locals.iter().map(|l| l.mutable).collect();
        self.local_unread = f.locals.iter().map(|l| l.name.starts_with('_')).collect();
        self.nonneg.clear();
        self.float_bounds.clear();
        self.int_bounds.clear();
        self.array_bounds.clear();
        self.collection_invariants(f);
        self.narrow = fastc_check::analysis::narrow_local_arrays_with_pipelines(f, &self.local_mut, self.pipeline_layout);
        self.counted.clear();
        self.trusted.clear();
        self.unique.clear();
        self.ret = f.ret.clone();
        self.errs = f.errs.clone();
        self.fail_targets.clear();
        self.temp = 0;
        self.scopes = vec![Vec::new()];
        self.frames.clear();
        self.loops.clear();
        self.loop_exits.clear();
        self.switches = 0;
        self.borrows.clear();
        self.src_line(f.line);
        let into = self.into;
        let proven = if into.is_some() { None } else { self.recurrence_worker(f) };
        let sig = if into.is_some() { self.signature_into(f) } else { self.signature(f) };
        self.line(format!("{sig} {{"));
        self.indent += 1;
        for &p in &f.params {
            if f.locals[p].ty == Ty::Unit {
                continue;
            }
            let n = self.names[p].clone();
            self.line(format!("(void){n};"));
        }
        if self.scratch_unwind {
            self.line("usize fc_scratch0 = fc_scratch_depth();");
        }
        let mut moved: Vec<LocalId> = self.moved.iter().copied().collect();
        if !moved.is_empty() {
            moved.sort_unstable();
            self.line("#ifdef FC_DEBUG");
            for l in moved {
                let n = &self.names[l];
                self.line(format!("bool {n}_mv = false; (void){n}_mv;"));
            }
            self.line("#endif");
        }
        if let Some((worker, bound)) = proven {
            let n = self.names[f.params[0]].clone();
            self.line(format!("if ({n} >= 0 && {n} <= {bound}) return {worker}({n});"));
        }
        let regions = if into.is_some() {
            // An `__into` version: each statement as written (writer.rs).
            (0..f.body.stmts.len()).map(|start| fastc_check::semantic::Region { start, len: 1, action: fastc_check::semantic::Action::Original }).collect()
        } else {
            fastc_check::semantic::regions(f)
        };
        for region in regions {
            let at = region.start;
            if let fastc_check::semantic::Action::PeriodicDot(plan) = region.action {
                // Keep fallback arrays in the original function scope.
                // Successful symbolic execution owns no arrays (NULL is
                // accepted by the ordinary scope-release operation).
                let total = self.names[plan.total].clone();
                let end = self.names[plan.end].clone();
                let initial = if plan.initial == i64::MIN {
                    "INT64_MIN".to_owned()
                } else if plan.initial < 0 {
                    format!("-INT64_C({})", -plan.initial)
                } else {
                    format!("INT64_C({})", plan.initial)
                };
                self.line(format!("int64_t {total} = {initial};"));
                let mut arrays = Vec::new();
                for s in &f.body.stmts[at..at+2] {
                    let HStmtKind::Let { local, value } = &s.kind else { unreachable!() };
                    let name = self.names[*local].clone();
                    let desc = self.narrow_type(*local).map(|(_, d)| d).unwrap_or("&fc_t_int");
                    self.src_line(s.line);
                    self.line(format!("FcArr *{name} = NULL;"));
                    self.scopes.last_mut().unwrap().push((name.clone(), value.ty.clone()));
                    arrays.push((name, desc, s.line));
                }
                self.line("#ifdef FC_SYMBOLIC");
                self.line(format!("if (({end} > 0 && (uint64_t){end} > SIZE_MAX / 16) || !fc_periodic_dot({end}, {}, {}, &{total}))", plan.p, plan.q));
                self.line("#endif");
                self.line("{");
                self.indent += 1;
                for (name, desc, line) in arrays {
                    self.src_line(line);
                    self.line(format!("{name} = fc_arr_new({desc}, 0);"));
                }
                self.stmt(&f.body.stmts[at+2]);
                self.stmt(&f.body.stmts[at+4]);
                self.indent -= 1;
                self.line("}");
            } else if let fastc_check::semantic::Action::PeriodicPipeline(plan) = &region.action {
                self.periodic_pipeline_region(&f.body.stmts[at..at+3], plan);
            } else if let fastc_check::semantic::Action::VirtualRange(bound) = &region.action {
                self.virtual_range_region(&f.body.stmts[at..at+3], *bound);
            } else {
                self.stmt(&f.body.stmts[at]);
            }
        }
        let returned = matches!(f.body.stmts.last().map(|s| &s.kind), Some(HStmtKind::Return(_) | HStmtKind::Raise(_)));
        if !returned && f.ret != Ty::Unit {
            // The checker proved every path returns (a `match` whose arms
            // all `return`); the C compiler can't see that the arms cover
            // every tag. Should that proof be wrong, the program stops.
            self.line("FC_UNREACHABLE(FC_LOC, \"the end of a function that returns a value\");");
        } else if !returned {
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

    // Integer arrays grow geometrically from capacity four. Bounding the
    // positive count by SIZE_MAX / 16 leaves room for rounding capacity
    // upward and for eight-byte elements, including on 32-bit targets.
    // Rejecting the proof retains the original allocation and failure path.
    fn virtual_range_region(&mut self, stmts: &[HStmt], proof: fastc_check::semantic::VirtualRange) {
        let [decl, producer, consumer] = stmts else { unreachable!() };
        let HStmtKind::Let { local, value } = &decl.kind else { unreachable!() };
        let HStmtKind::ForRange { end, .. } = &producer.kind else { unreachable!() };
        let arg = match &consumer.kind {
            HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(_), args), .. }) => &args[0],
            HStmtKind::Return(Some(arg)) => arg,
            _ => unreachable!(),
        };
        let HExprKind::Each { arr, init: Some(init), lambda, .. } = &arg.kind else { unreachable!() };
        let plan = fastc_check::semantic::pipeline_reduce_from(arr, init, lambda, proof.source).expect("validated virtual pipeline");
        let name = self.names[*local].clone();
        let desc = self.narrow_type(*local).map(|(_, d)| d).unwrap_or("&fc_t_int");
        self.src_line(decl.line);
        self.line(format!("FcArr *{name} = NULL;"));
        self.scopes.last_mut().unwrap().push((name.clone(), value.ty.clone()));
        self.line("#ifdef FC_SYMBOLIC");
        self.src_line(producer.line);
        let stop = self.tmp();
        let v = self.expr(end);
        self.line(format!("int64_t {stop} = {};", v.c));
        if let Some(max) = proof.max_count {
            self.line(format!("if ({stop} <= INT64_C({max}) && ({stop} <= 0 || (uint64_t){stop} <= SIZE_MAX / 16)) {{ /* guarded virtual range pipeline */"));
        } else {
            self.line(format!("if ({stop} <= 0 || (uint64_t){stop} <= SIZE_MAX / 16) {{ /* virtual range pipeline */"));
        }
        self.indent += 1;
        let result = self.tmp();
        let seed = self.expr(init);
        self.line(format!("int64_t {result} = {};", seed.c));
        if let Some(poly) = proof.polynomial {
            self.line(format!("if ({stop} <= INT64_C({})) {{ /* closed-form polynomial reduction */", poly.max_count));
            self.indent += 1;
            self.polynomial_sum(poly, &stop, &result);
            self.indent -= 1;
            self.line("} else {");
            self.indent += 1;
        }
        let HExprKind::Int(initial) = init.kind else { unreachable!() };
        let bounds = fastc_check::semantic::accumulation(initial, plan.output);
        let mut widths = Vec::new();
        if let Some(b) = bounds {
            if let Some(limit) = b.max_i32_count {
                widths.push(("int32_t", limit));
            }
            widths.push(("int64_t", b.max_i64_count));
        }
        for (ct, limit) in widths {
            let guard = if limit >= i64::MAX as u64 {
                "true".to_owned()
            } else {
                format!("{stop} <= INT64_C({limit})")
            };
            self.line(format!("if ({guard}) {{ /* bounded virtual {ct} reduction */"));
            self.indent += 1;
            let sum = self.tmp();
            self.line(format!("{ct} {sum} = ({ct}){result};"));
            self.virtual_range_loop(producer, &plan, lambda, proof.induction, &stop, &result, Some((ct, &sum)), consumer.line);
            self.line(format!("{result} = (int64_t){sum};"));
            self.indent -= 1;
            self.line("} else");
        }
        self.line("{ /* checked virtual reduction */");
        self.indent += 1;
        self.virtual_range_loop(producer, &plan, lambda, proof.induction, &stop, &result, None, consumer.line);
        self.indent -= 1;
        self.line("}");
        if proof.polynomial.is_some() {
            self.indent -= 1;
            self.line("}");
        }
        self.periodic_consume_temp(consumer, result);
        self.indent -= 1;
        self.line("}");
        self.line("else");
        self.line("#endif");
        self.line("{");
        self.indent += 1;
        self.src_line(decl.line);
        self.line(format!("{name} = fc_arr_new({desc}, 0);"));
        self.stmt(producer);
        self.stmt(consumer);
        self.indent -= 1;
        self.line("}");
    }

    fn polynomial_sum(&mut self, poly: fastc_check::semantic::Polynomial, stop: &str, result: &str) {
        let [c, b, a] = poly.coefficients;
        // All factors are nonnegative, and the planner proved the final
        // sum fits i64. Cancel denominators before evaluating products.
        self.line(format!("if ({stop} > 0) {{"));
        self.indent += 1;
        let n = self.tmp();
        self.line(format!("uint64_t {n} = (uint64_t){stop}; (void){n};"));
        if c != 0 {
            self.line(format!("{result} += (int64_t)(UINT64_C({c}) * {n});"));
        }
        if b != 0 {
            let x = self.tmp();
            let y = self.tmp();
            self.line(format!("uint64_t {x} = {n}, {y} = {n} - 1;"));
            self.line(format!("if ({x} % 2 == 0) {x} /= 2; else {y} /= 2;"));
            self.line(format!("{result} += (int64_t)({x} * {y} * UINT64_C({b}));"));
        }
        if a != 0 {
            let x = self.tmp();
            let y = self.tmp();
            let z = self.tmp();
            self.line(format!("uint64_t {x} = {n}, {y} = {n} - 1, {z} = 2 * {n} - 1;"));
            self.line(format!("if ({x} % 2 == 0) {x} /= 2; else {y} /= 2;"));
            self.line(format!("if ({x} % 3 == 0) {x} /= 3; else if ({y} % 3 == 0) {y} /= 3; else {z} /= 3;"));
            self.line(format!("{result} += (int64_t)({x} * {y} * {z} * UINT64_C({a}));"));
        }
        self.indent -= 1;
        self.line("}");
    }

    #[allow(clippy::too_many_arguments)]
    fn virtual_range_loop(&mut self, producer: &HStmt, plan: &fastc_check::semantic::PipelineReduce<'_>,
        lambda: &HLambda, bound: fastc_check::analysis::Interval, stop: &str, result: &str,
        native: Option<(&str, &str)>, consumer_line: usize) {
        let HStmtKind::ForRange { var: Some(i), body, .. } = &producer.kind else { unreachable!() };
        let HStmtKind::Expr(HExpr { kind: HExprKind::Push(_, element), .. }) = &body.stmts[0].kind else { unreachable!() };
        let index = self.names[*i].clone();
        self.line(format!("for (int64_t {index} = 0; {index} < {stop}; {index}++) {{"));
        self.indent += 1;
        self.line(format!("(void){index};"));
        self.src_line(body.stmts[0].line);
        self.begin_frame();
        let previous = self.int_bounds.insert(*i, bound);
        let v = self.expr(element);
        self.restore_int(Some((*i, previous)));
        let x = self.tmp();
        self.line(format!("int64_t {x} = {};", v.c));
        self.end_frame();
        self.src_line(consumer_line);
        self.pipeline_element(plan, lambda, &x, result, native);
        self.indent -= 1;
        self.line("}");
    }

    fn periodic_pipeline_region(&mut self, stmts: &[HStmt], plan: &fastc_check::semantic::PeriodicPipeline) {
        use fastc_check::semantic::PeriodicPipeline;
        let [decl, producer, consumer] = stmts else { unreachable!() };
        let HStmtKind::Let { local, value } = &decl.kind else { unreachable!() };
        let name = self.names[*local].clone();
        let desc = self.narrow_type(*local).map(|(_, d)| d).unwrap_or("&fc_t_int");
        self.src_line(decl.line);
        self.line(format!("FcArr *{name} = NULL;"));
        self.scopes.last_mut().unwrap().push((name.clone(), value.ty.clone()));
        self.line("#ifdef FC_SYMBOLIC");
        match plan {
            PeriodicPipeline::Constant(result) => {
                let HStmtKind::ForRange { end, .. } = &producer.kind else { unreachable!() };
                let stop = self.tmp();
                let v = self.expr(end);
                self.line(format!("int64_t {stop} = {};", v.c));
                self.line(format!("if ({stop} <= 0 || (uint64_t){stop} <= SIZE_MAX / 16) {{ /* folded periodic pipeline */"));
                self.indent += 1;
                self.periodic_consume(consumer, HExprKind::Int(*result));
                self.indent -= 1;
                self.line("}");
                self.line("else");
                self.line("#endif");
            }
            PeriodicPipeline::Signed(p) => {
                let n = self.names[p.end].clone();
                let k = p.tails.len();
                let table = self.tmp();
                self.line(format!("static const uint64_t {table}[][3] = {{"));
                self.indent += 1;
                for r in 0..k {
                    let tail = p.tails[r] as u64;
                    let max = p.max_counts[r];
                    let zero = u8::from(p.zero_safe[r]);
                    self.line(format!("{{UINT64_C({tail}), UINT64_C({max}), UINT64_C({zero})}},"));
                }
                self.indent -= 1;
                self.line("};");
                let count = self.tmp();
                let q = self.tmp();
                let r = self.tmp();
                self.line(format!("uint64_t {count} = {n} > 0 ? (uint64_t){n} : UINT64_C(0);"));
                self.line(format!("uint64_t {q} = {count} / UINT64_C({k});"));
                self.line(format!("size_t {r} = (size_t)({count} % UINT64_C({k}));"));
                self.line(format!("if ({count} <= SIZE_MAX / 16 && ({q} == 0 ? {table}[{r}][2] != 0 : {q} <= {table}[{r}][1])) {{ /* signed runtime periodic pipeline */"));
                self.indent += 1;
                let bits = self.tmp();
                let result = self.tmp();
                self.line(format!("uint64_t {bits} = UINT64_C({}) + {q} * UINT64_C({}) + {table}[{r}][0];", p.seed as u64, p.sum as u64));
                self.line(format!("int64_t {result} = {bits} <= (uint64_t)INT64_MAX ? (int64_t){bits} : INT64_MIN + (int64_t)({bits} - (UINT64_C(1) << 63));"));
                self.periodic_consume_temp(consumer, result);
                self.indent -= 1;
                self.line("} else");
                self.line("#endif");
            }
            PeriodicPipeline::Runtime(p) => {
                let n = self.names[p.end].clone();
                let k = p.prefix.len() - 1;
                let sum = p.prefix[k];
                let table = self.tmp();
                self.line(format!("static const uint64_t {table}[] = {{"));
                self.indent += 1;
                for chunk in p.prefix.chunks(8) {
                    let entries = chunk.iter().map(|v| format!("UINT64_C({v})")).collect::<Vec<_>>().join(", ");
                    self.line(format!("{entries},"));
                }
                self.indent -= 1;
                self.line("};");
                let count = self.tmp();
                let q = self.tmp();
                let tail = self.tmp();
                let room = i64::MAX - p.seed;
                self.line(format!("uint64_t {count} = {n} > 0 ? (uint64_t){n} : UINT64_C(0);"));
                if sum != 0 {
                    self.line(format!("uint64_t {q} = {count} / UINT64_C({k});"));
                }
                self.line(format!("uint64_t {tail} = {table}[{count} % UINT64_C({k})];"));
                let guard = if sum == 0 {
                    format!("{tail} <= UINT64_C({room})")
                } else {
                    format!("{tail} <= UINT64_C({room}) && {q} <= (UINT64_C({room}) - {tail}) / UINT64_C({sum})")
                };
                self.line(format!("if ({count} <= SIZE_MAX / 16 && ({guard})) {{ /* runtime periodic pipeline */"));
                self.indent += 1;
                let result = self.tmp();
                let delta = if sum == 0 { tail } else { format!("{q} * UINT64_C({sum}) + {tail}") };
                self.line(format!("int64_t {result} = (int64_t)(UINT64_C({}) + {delta});", p.seed));
                self.periodic_consume_temp(consumer, result);
                self.indent -= 1;
                self.line("} else");
                self.line("#endif");
            }
        }
        self.line("{");
        self.indent += 1;
        self.src_line(decl.line);
        self.line(format!("{name} = fc_arr_new({desc}, 0);"));
        self.stmt(producer);
        self.stmt(consumer);
        self.indent -= 1;
        self.line("}");
    }

    // A temporary scalar binding lets normal print/return lowering
    // preserve formatting, source locations and cleanup.
    fn periodic_consume_temp(&mut self, consumer: &HStmt, result: String) {
        let id = self.names.len();
        self.names.push(result);
        self.local_tys.push(Ty::Int);
        self.local_mut.push(false);
        self.periodic_consume(consumer, HExprKind::Local(id));
        self.names.pop();
        self.local_tys.pop();
        self.local_mut.pop();
    }

    fn periodic_consume(&mut self, consumer: &HStmt, kind: HExprKind) {
        let mut stmt = consumer.clone();
        let value = HExpr { ty: Ty::Int, kind };
        match &mut stmt.kind {
            HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(_), args), .. }) => args[0] = value,
            HStmtKind::Return(Some(arg)) => *arg = value,
            _ => unreachable!(),
        }
        self.stmt(&stmt);
    }

    pub(crate) fn block(&mut self, b: &HBlock, loop_body: bool) {
        self.scopes.push(Vec::new());
        if loop_body {
            self.loops.push((self.scopes.len() - 1, self.frames.len()));
            self.loop_exits.push((self.switches, None));
        }
        self.indent += 1;
        for s in &b.stmts {
            self.stmt(s);
        }
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        if loop_body {
            // A `break` inside a `match`'s `switch` comes here, everything
            // already released, and leaves the loop.
            if let Some((_, Some(exit))) = self.loop_exits.pop() {
                self.line(format!("if (0) {{ {exit}:; break; }}"));
            }
        }
        self.indent -= 1;
        if loop_body {
            self.loops.pop();
        }
        self.scopes.pop();
    }

    // ------------------------------------------------------------ statements

    pub(crate) fn stmt(&mut self, s: &HStmt) {
        self.src_line(s.line);
        let head: Vec<&HExpr> = match &s.kind {
            HStmtKind::While { cond, .. } => vec![cond],
            HStmtKind::ForRange { start, end, .. } => vec![start, end],
            HStmtKind::ForArray { arr, .. } => vec![arr],
            _ => Vec::new(),
        };
        let hoisted = match &s.kind {
            HStmtKind::While { body, .. } | HStmtKind::ForRange { body, .. } | HStmtKind::ForArray { body, .. } => self.kept_unique(&head, body),
            _ => Vec::new(),
        };
        for &a in &hoisted {
            let n = self.read_local(a);
            self.line(format!("fc_arr_unique(&({n})); /* nothing in the loop can share it */"));
        }
        let mark = self.unique.len();
        self.unique.extend(hoisted);
        // Keep the original loop available in every build. Symbolic
        // substitution is experimental and selected by the C build flag.
        let symbolic = fastc_check::semantic::histogram(s, &self.local_mut, |id| {
            self.array_bounds.get(&id).copied()
        });
        if let Some((p, b)) = symbolic {
            let a = self.read_local(p.array);
            let n = &self.names[p.end];
            let total = &self.names[p.total];
            let guard = format!("if (!fc_pair_distance({a}, {n}, (int64_t)({}), (int64_t)({}), &{total})) {{", b.lo, b.hi);
            self.line("#ifdef FC_SYMBOLIC");
            self.line(guard);
            self.line("#endif");
        }
        self.pending_moves.clear();
        self.stmt_kind(s);
        if let HStmtKind::Let { local, .. } | HStmtKind::Assign { local, .. } = &s.kind {
            if self.moved.contains(local) {
                // A new value: the binding may be read, and moved, again.
                let n = self.names[*local].clone();
                self.line("#ifdef FC_DEBUG");
                self.line(format!("{n}_mv = false;"));
                self.line("#endif");
            }
        }
        if symbolic.is_some() {
            self.line("#ifdef FC_SYMBOLIC");
            self.line("}");
            self.line("#endif");
        }
        self.unique.truncate(mark);
    }

    fn stmt_kind(&mut self, s: &HStmt) {
        match &s.kind {
            HStmtKind::Let { local, value } if self.into == Some(writer::Writer::Accumulate(*local)) => self.start_into(value),
            HStmtKind::Return(Some(value)) if self.into.is_some() => self.return_into(value),
            HStmtKind::Let { local, value } => {
                if let Some((ct, desc)) = self.narrow_type(*local) {
                    let HExprKind::Array(items) = &value.kind else { unreachable!() };
                    let name = self.names[*local].clone();
                    self.line(format!("FcArr *{name} = fc_arr_new({desc}, {});", items.len()));
                    self.scopes.last_mut().unwrap().push((name.clone(), value.ty.clone()));
                    self.begin_frame();
                    for item in items {
                        let v = self.expr(item);
                        self.line(format!("FC_ARR_PUSH(&{name}, {ct}, {});", v.c));
                    }
                    self.end_frame();
                    return;
                }
                self.begin_frame();
                if value.ty == Ty::Unit {
                    // A generic copy binding nothing (`T` is unit): the
                    // value is evaluated for its effects, with no variable.
                    self.expr(value);
                    self.end_frame();
                    return;
                }
                let v = self.expr(value);
                let o = self.take(v, &value.ty);
                let name = self.names[*local].clone();
                self.line(format!("{} {name} = {o};", self.ctype(&value.ty)));
                if self.local_unread[*local] {
                    // `_x = f()` keeps a value the program never reads,
                    // which C's -Wunused-variable would refuse.
                    self.line(format!("(void){name};"));
                }
                self.end_frame();
                if !self.local_mut[*local] {
                    self.array_bounds.remove(local);
                    if let Some(b) = self.array_bound(value) {
                        self.array_bounds.insert(*local, b);
                    }
                }
                if let (false, Some(b)) = (self.local_mut[*local], self.int_bound(value)) {
                    self.int_bounds.insert(*local, b);
                }
                if let (false, Some(b)) = (self.local_mut[*local], self.float_bound(value)) {
                    self.float_bounds.insert(*local, b);
                }
                if value.ty.needs_drop() {
                    self.scopes.last_mut().unwrap().push((name, value.ty.clone()));
                }
            }
            HStmtKind::Assign { local, value }
                if self.proofs.reuses.get(&(value as *const HExpr as usize)) == Some(&fastc_check::ownership::Form::Reassign) => {
                self.begin_frame();
                let v = self.reused_each(value, fastc_check::ownership::Form::Reassign);
                let name = self.names[*local].clone();
                self.line(format!("{name} = {};", v.c));
                self.end_frame();
            }
            HStmtKind::Assign { value, .. } if value.ty == Ty::Unit => {
                self.begin_frame();
                self.expr(value);
                self.end_frame();
            }
            HStmtKind::Assign { local, value } => {
                self.begin_frame();
                if matches!(value.kind, HExprKind::Builtin(Builtin::Copy, _)) {
                    self.copy_into = Some(self.copy_allocator(Some(*local)));
                }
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
                let e = if self.counted.contains(local) {
                    // The loop's guard showed it can't overflow.
                    format!("{name} + {}", v.c)
                } else {
                    arith(*op, &self.local_tys[*local], &value.ty, &name, &v.c)
                };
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
                let previous = self.refine_int(cond, true);
                self.block(then, false);
                self.restore_int(previous);
                self.nonneg.truncate(mark);
                match els {
                    Some(b) => {
                        self.line("} else {");
                        let mark = self.assume(else_facts);
                        let previous = self.refine_int(cond, false);
                        self.block(b, false);
                        self.restore_int(previous);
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
                    if simple {
                        self.indent += 1;
                        self.line(format!("if (!({})) break;", bare(&c)));
                        self.indent -= 1;
                    }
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
                // A single constant boolean push has no per-iteration effects
                // other than extending its destination.
                if let [HStmt { kind: HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }), .. }] = body.stmts.as_slice() {
                    if p.path.is_empty() && matches!(&self.local_tys[p.local], Ty::Array(t) if **t == Ty::Bool)
                        && matches!(x.kind, HExprKind::Bool(false)) {
                        let name = self.read_local(p.local);
                        self.line(format!("fc_arr_append_false(&{name}, {ts}, {te}, {inclusive});"));
                        return;
                    }
                }
                // Pure integer construction through stable, by-value field paths.
                // Reject indexed/keyed places and repeated roots conservatively.
                let mut reserve: Vec<&Place> = Vec::new();
                let safe = body.stmts.iter().all(|s| {
                    let HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) = &s.kind else { return false };
                    if p.path.iter().any(|step| !matches!(step, Step::Field(_)))
                        || reserve.iter().any(|other| other.local == p.local)
                        || x.ty != Ty::Int {
                        return false;
                    }
                    let pure = match &x.kind {
                        HExprKind::Int(_) => true,
                        HExprKind::Local(id) => Some(*id) == *var,
                        HExprKind::Arith(Arith::IntMod, a, b) =>
                            matches!(&a.kind, HExprKind::Local(id) if Some(*id) == *var)
                                && matches!(b.kind, HExprKind::Int(k) if k > 0),
                        _ => false,
                    };
                    if pure { reserve.push(p); }
                    pure
                });
                if safe {
                    for p in &reserve {
                        let (name, ty) = self.place_walk(p, &[]);
                        if matches!(ty, Ty::Array(t) if *t == Ty::Int) {
                            self.line(format!("fc_arr_reserve_range(&({name}), {ts}, {te}, {inclusive});"));
                        }
                    }
                }
                let v = match var {
                    Some(id) => self.names[*id].clone(),
                    None => self.tmp(),
                };
                let mark = self.nonneg.len();
                if let (Some(id), true) = (var, self.is_nonneg(start)) {
                    self.nonneg.push(*id);
                }
                let previous_bound = var.and_then(|id| {
                    if self.local_mut[id] {
                        return None;
                    }
                    let bound = self.range_bound(start, end, *inclusive)?;
                    Some((id, self.int_bounds.insert(id, bound)))
                });
                let header = if *inclusive {
                    // Counts in unsigned so `a..=INT64_MAX` can't overflow, and
                    // stops on reaching the end: a shape C compilers optimize
                    // like a plain `<=` loop.
                    let u = self.tmp();
                    format!("if ({ts} <= {te}) for (uint64_t {u} = (uint64_t){ts} - 1u; {u} != (uint64_t){te};) {{ {u}++; int64_t {v} = (int64_t){u}; (void){v};")
                } else {
                    format!("for (int64_t {v} = {ts}; {v} < {te}; {v}++) {{")
                };
                let direct = safe && !reserve.is_empty() && reserve.iter().all(|p| p.path.is_empty());
                if direct {
                    let n = format!("((uint64_t){te} - (uint64_t){ts} + {}u)", u8::from(*inclusive));
                    let mut guards = vec![format!("{ts} >= 0"), format!("{te} >= {ts}")];
                    for p in &reserve {
                        let a = self.read_local(p.local);
                        guards.push(format!("{a}->h.rc == 1 && {n} <= {a}->cap - {a}->len"));
                    }
                    self.line(format!("if ({}) {{", guards.join(" && ")));
                    self.indent += 1;
                    self.line(header.clone());
                    self.indent += 1;
                    for s in &body.stmts {
                        let HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) = &s.kind else { unreachable!() };
                        let a = self.read_local(p.local);
                        let ct = self.narrow_type(p.local).map(|(ct, _)| ct).unwrap_or("int64_t");
                        self.begin_frame();
                        let value = match &x.kind {
                            HExprKind::Int(_) => self.expr(x).c,
                            HExprKind::Local(_) => v.clone(),
                            HExprKind::Arith(_, _, b) => format!("{v} % {}", self.expr(b).c),
                            _ => unreachable!(),
                        };
                        self.line(format!("(({ct} *){a}->data)[{a}->len++] = {value};"));
                        self.end_frame();
                    }
                    self.indent -= 1;
                    self.line("}");
                    self.indent -= 1;
                    self.line("} else {");
                    self.indent += 1;
                }
                let hoist = self.hoist(*var, body);
                if hoist.is_empty() {
                    self.line(header);
                    self.block(body, true);
                    self.line("}");
                } else {
                    let guard = self.guard(&hoist, *var, &ts, &te, *inclusive);
                    self.line(format!("if ({guard}) {{"));
                    self.indent += 1;
                    let (trusted, counted) = (self.trusted.len(), self.counted.len());
                    self.trusted.extend(hoist.trusted);
                    self.counted.extend(hoist.counters.iter().map(|&(c, _)| c));
                    // A single pure, nonnegative reduction can accumulate
                    // in bounded blocks, then widen each partial sum.
                    let reduction = match body.stmts.as_slice() {
                        [HStmt { kind: HStmtKind::Compound { local, op: Arith::IntAdd, value }, .. }] if !inclusive && self.trusted.len() > trusted => {
                            let mut pure = true;
                            fastc_check::visit::by_ref::walk_expr(value, &mut |node| {
                                use fastc_check::visit::by_ref::Node;
                                if let Node::Expr(e) = node {
                                    pure &= match &e.kind {
                                        HExprKind::Int(_) => true,
                                        HExprKind::Local(id) => *id != *local && (!self.local_mut[*id] || self.array_bounds.contains_key(id)),
                                        HExprKind::Index { arr, index, from_end: false } =>
                                            matches!((&arr.kind, &index.kind), (HExprKind::Local(a), HExprKind::Local(i)) if self.trusted.contains(&(*a, *i))),
                                        HExprKind::Arith(Arith::IntAdd | Arith::IntSub | Arith::IntMul, _, _) => self.int_bound(e).is_some(),
                                        HExprKind::Builtin(Builtin::IntAbs, args) => self.abs_is_safe(&args[0]),
                                        _ => false,
                                    };
                                }
                            });
                            hoist.counters.iter().find(|(id, k)| *id == *local && *k > 0 && *k <= i64::from(i32::MAX) / 256)
                                .filter(|_| pure)
                                .map(|(_, k)| (*local, value, (i64::from(i32::MAX) / k).min(65536)))
                        }
                        _ => None,
                    };
                    if let Some((local, value, block)) = reduction {
                        let base = self.tmp();
                        let stop = self.tmp();
                        let part = self.tmp();
                        let total = self.names[local].clone();
                        self.line(format!("for (int64_t {base} = {ts}; {base} < {te};) {{"));
                        self.indent += 1;
                        self.line(format!("int64_t {stop} = {te} - {base} < {block} ? {te} : {base} + {block};"));
                        self.line(format!("int32_t {part} = 0;"));
                        self.line(format!("for (int64_t {v} = {base}; {v} < {stop}; {v}++) {{"));
                        self.indent += 1;
                        self.begin_frame();
                        let x = self.expr(value);
                        self.line(format!("{part} += (int32_t)({});", x.c));
                        self.end_frame();
                        self.indent -= 1;
                        self.line("}");
                        self.line(format!("{total} += (int64_t){part};"));
                        self.line(format!("{base} = {stop};"));
                        self.indent -= 1;
                        self.line("}");
                    } else {
                        self.line(header.clone());
                        self.block(body, true);
                        self.line("}");
                    }
                    self.trusted.truncate(trusted);
                    self.counted.truncate(counted);
                    self.indent -= 1;
                    self.line("} else {");
                    self.indent += 1;
                    self.line(header);
                    self.block(body, true);
                    self.line("}");
                    self.indent -= 1;
                    self.line("}");
                }
                if direct {
                    self.indent -= 1;
                    self.line("}");
                }
                self.nonneg.truncate(mark);
                if let Some((id, old)) = previous_bound {
                    if let Some(bound) = old {
                        self.int_bounds.insert(id, bound);
                    } else {
                        self.int_bounds.remove(&id);
                    }
                }
            }
            HStmtKind::ForArray { var, arr, body } if matches!(&arr.kind, HExprKind::Builtin(Builtin::Text(op), _) if op.next_piece().is_some()) => {
                let HExprKind::Builtin(Builtin::Text(op), args) = &arr.kind else { unreachable!() };
                self.for_pieces(*var, *op, args, body);
            }
            HStmtKind::ForArray { var, arr, body } if matches!(&arr.kind, HExprKind::Builtin(Builtin::Map(MapOp::Keys | MapOp::Values | MapOp::Pairs), _)) => {
                let (HExprKind::Builtin(Builtin::Map(op), args), Ty::Array(elem)) = (&arr.kind, &arr.ty) else { unreachable!() };
                self.for_entries(*var, *op, &args[0], elem, body);
            }
            HStmtKind::ForArray { var, arr, body } if matches!(arr.ty, Ty::Block(_)) => self.for_block(*var, arr, body),
            HStmtKind::ForArray { var, arr, body } => {
                let borrowed = self.borrows_array(s, arr);
                self.begin_frame();
                let a = self.expr(arr);
                let ta = self.tmp();
                match borrowed {
                    Some(name) if !a.owned => {
                        self.line(format!("FcArr *{ta} = {}; /* borrowed: nothing in the loop writes `{name}` */", a.c));
                        self.line("#ifdef FC_DEBUG");
                        self.line(format!("FcBorrow {ta}_b; fc_borrow_begin(&{ta}_b, {ta});"));
                        self.line("#endif");
                        self.end_frame();
                        self.scopes.push(Vec::new());
                        self.borrows.push((self.scopes.len() - 1, format!("{ta}_b")));
                    }
                    _ => {
                        let o = self.take(a, &arr.ty);
                        self.line(format!("FcArr *{ta} = {o}; /* snapshot: the loop sees the array as it was */"));
                        self.end_frame();
                        self.scopes.push(vec![(ta.clone(), arr.ty.clone())]);
                    }
                }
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
                self.borrows.retain(|(d, _)| *d < depth);
            }
            HStmtKind::Return(value) => {
                self.begin_frame();
                match value {
                    // Nothing to return (a generic copy whose `T` is
                    // unit): the value is evaluated for its effects.
                    Some(v) if v.ty == Ty::Unit => {
                        self.expr(v);
                        self.release_all_frames();
                        self.release_scopes_from(0);
                        let ret = self.ret_ok(None);
                        self.line(ret);
                    }
                    Some(v) => {
                        if matches!(v.kind, HExprKind::Builtin(Builtin::Copy, _)) {
                            self.copy_into = Some(self.copy_allocator(None));
                        }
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
            HStmtKind::Seq(ss) => {
                for s in ss {
                    self.stmt(s);
                }
            }
            HStmtKind::Region { name, body, .. } => self.region(name, body),
            HStmtKind::Break | HStmtKind::Continue => {
                // A `catch` handler can break out in the middle of a statement.
                let (depth, frames) = *self.loops.last().expect("checker rejects break outside loops");
                self.release_frames_from(frames);
                self.release_scopes_from(depth);
                let in_switch = self.loop_exits.last().is_some_and(|(open, _)| self.switches > *open);
                if matches!(s.kind, HStmtKind::Break) && in_switch {
                    // C's `break` would leave the `switch`, not the loop.
                    let exit = match &self.loop_exits.last().expect("pushed with the loop").1 {
                        Some(l) => l.clone(),
                        None => {
                            let l = format!("{}_break", self.tmp());
                            self.loop_exits.last_mut().expect("pushed with the loop").1 = Some(l.clone());
                            l
                        }
                    };
                    self.line(format!("goto {exit};"));
                } else {
                    self.line(if matches!(s.kind, HStmtKind::Break) { "break;" } else { "continue;" });
                }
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
