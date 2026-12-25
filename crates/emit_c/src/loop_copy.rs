//! A range loop's two copies (bounds.rs): one test before the loop picks
//! the copy without the checks its facts make redundant, or the copy with
//! every check. Inside the copy without checks, sums may also be checked
//! once per block (ADR 0118, `FASTC_OVERFLOW_BLOCKS`).
//!
//! Overflow blocks. A body made only of `s += xs[i]` statements, where
//! each `s` is a mutable int declared before the loop, `i` is the loop
//! variable and each read is already proven in bounds, is run in blocks of at most `BLOCK`
//! iterations. A first pass over a block adds in wrapping arithmetic and
//! notes whether every element read lies in [-2^52, 2^52). If it does,
//! and each sum `s` lies at least `n * 2^52` away from both ends of the
//! int range (`n` its additions in the block), no partial sum can have
//! overflowed: the pass's results are exact and are kept. Otherwise
//! nothing is kept and the block runs again with every check, which
//! panics at the same addition, with the same operands and line, as the
//! loop without blocks would. The first pass has no effects besides its
//! own temporaries, so running the block again is unobservable. Debug
//! builds also add with checks during the first pass and report a kept
//! block whose additions overflowed as a compiler bug.

use super::*;

/// Iterations per block, divided by the most additions any sum gets per
/// iteration (rounded up to a power of two): at most 1024 additions to a
/// sum per block, so `n * 2^52 <= 2^62`.
const BLOCK: i64 = 1024;
/// Elements in [-2^52, 2^52) are those `x + 2^52` keeps below 2^53.
const BIAS_BITS: u32 = 52;
/// More additions to one sum per iteration than this, and the loop is left alone.
const MAX_ADDS: usize = 64;

impl Gen<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn range_copies(&mut self, var: Option<LocalId>, body: &HBlock, header: String, v: &str, ts: &str, te: &str, inclusive: bool) {
        // Inside a nest's copy (nest.rs), its inner loops run as they are.
        if self.nest_ready.contains(&(body as *const HBlock as usize)) {
            if self.sum_in_blocks(var, body, &bounds::Hoist::default(), v, ts, te, inclusive) {
                return;
            }
            self.line(header);
            self.block(body, true);
            self.line("}");
            return;
        }
        if let Some(nest) = self.nest_plan(var, body) {
            return self.nest_copies(nest, var, body, header, ts, te, inclusive);
        }
        let hoist = self.hoist(var, body);
        if hoist.is_empty() {
            self.line(header);
            self.block(body, true);
            self.line("}");
            return;
        }
        let mut guard = self.guard(&hoist, var, ts, te, inclusive);
        let noalias = self.noalias(var, body);
        if let Some(test) = noalias.as_ref().and_then(|n| self.noalias_guard(n)) {
            guard = if guard == "1" { test } else { format!("{guard} && {test}") };
        }
        self.line(format!("if ({guard}) {{"));
        self.indent += 1;
        // The counters' scan reads the elements, so it runs before this
        // copy's `restrict` pointers exist (incr.rs).
        let counts_test = match hoist.counts.is_empty() {
            true => None,
            false => self.counts_guard(&hoist.counts, ts, te, inclusive).map(|test| {
                let room = self.tmp();
                self.line(format!("const int64_t {room} = {test};"));
                room
            }),
        };
        let outline = noalias.as_ref().and_then(|n| self.outline_plan(var, body, n, false));
        let restrict = noalias.as_ref().map(|n| self.noalias_open(n, outline.is_none()));
        let redirect = outline.as_ref().map(|_| self.outline_begin());
        let (trusted, counted, proven, ops) = (self.trusted.len(), self.counted.len(), self.proven_idx.len(), self.proven_ops.len());
        self.trusted.extend(hoist.trusted.iter().copied());
        self.counted.extend(hoist.counters.iter().map(|&(c, _)| c));
        self.proven_idx.extend(hoist.affine.iter().map(|p| (p.arr, p.index)));
        self.proven_idx.extend(hoist.masked.iter().map(|m| (m.arr, m.index)));
        self.proven_ops.extend(hoist.affine.iter().flat_map(|p| p.arith.iter().map(|(a, _)| *a)));
        match (hoist.counts.is_empty(), counts_test.clone()) {
            (true, _) => self.unchecked_loop(var, body, &hoist, trusted, noalias.as_ref(), &header, v, ts, te, inclusive),
            (false, test) => {
                // Element counters (incr.rs): their additions go unchecked
                // only where their own test passes.
                if let Some(test) = &test {
                    self.line(format!("if ({test}) {{"));
                    self.indent += 1;
                }
                let ops = self.proven_ops.len();
                self.proven_ops.extend(hoist.counts.iter().flat_map(|c| c.ops.iter().copied()));
                self.unchecked_loop(var, body, &hoist, trusted, noalias.as_ref(), &header, v, ts, te, inclusive);
                self.proven_ops.truncate(ops);
                if test.is_some() {
                    self.indent -= 1;
                    self.line("} else {");
                    self.indent += 1;
                    self.unchecked_loop(var, body, &hoist, trusted, noalias.as_ref(), &header, v, ts, te, inclusive);
                    self.indent -= 1;
                    self.line("}");
                }
            }
        }
        if let (Some(plan), Some(r), Some(mark)) = (&outline, redirect, restrict) {
            let pointers = self.restrict[mark..].to_vec();
            let mut bounds = vec![ts, te];
            bounds.extend(counts_test.as_deref());
            self.outline_end(plan, r, &pointers, &bounds);
        }
        self.trusted.truncate(trusted);
        self.counted.truncate(counted);
        self.proven_idx.truncate(proven);
        self.proven_ops.truncate(ops);
        if let Some(mark) = restrict {
            self.restrict.truncate(mark);
        }
        self.indent -= 1;
        self.line("} else {");
        self.indent += 1;
        self.line(header);
        self.block(body, true);
        self.line("}");
        self.indent -= 1;
        self.line("}");
    }

    /// The loop of the copy without checks, the facts already in place.
    #[allow(clippy::too_many_arguments)]
    fn unchecked_loop(&mut self, var: Option<LocalId>, body: &HBlock, hoist: &bounds::Hoist, trusted: usize, noalias: Option<&noalias::NoAlias>,
        header: &str, v: &str, ts: &str, te: &str, inclusive: bool) {
        if self.bounded_reduction(body, hoist, trusted, v, ts, te, inclusive) || self.sum_in_blocks(var, body, hoist, v, ts, te, inclusive) {
            return;
        }
        match noalias {
            Some(n) => self.noalias_loop(n, body, header, ts, te, inclusive),
            None => {
                self.line(header);
                self.block(body, true);
                self.line("}");
            }
        }
    }

    /// A single pure, nonnegative reduction can accumulate in bounded
    /// blocks, then widen each partial sum (ADR 0012).
    #[allow(clippy::too_many_arguments)]
    fn bounded_reduction(&mut self, body: &HBlock, hoist: &bounds::Hoist, trusted: usize, v: &str, ts: &str, te: &str, inclusive: bool) -> bool {
        if self.range_facts == FactUse::Off {
            return false;
        }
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
        let Some((local, value, block)) = reduction else { return false };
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
        self.src_line(body.stmts[0].line);
        self.begin_frame();
        let x = self.expr(value);
        self.line(format!("{part} = FC_RANGE_PART({part}, {}, FC_LOC);", x.c));
        self.end_frame();
        self.indent -= 1;
        self.line("}");
        self.line(format!("{total} = FC_RANGE_ADD({total}, {part}, FC_LOC);"));
        self.line(format!("{base} = {stop};"));
        self.indent -= 1;
        self.line("}");
        true
    }

    /// The sums of a body of `s += xs[idx]` statements, each with its
    /// statements' values, or nothing if the body has another shape.
    fn block_sums<'b>(&self, var: Option<LocalId>, body: &'b HBlock, hoist: &bounds::Hoist) -> Option<Vec<(LocalId, Vec<&'b HExpr>)>> {
        let var = var?;
        let mut sums: Vec<(LocalId, Vec<&'b HExpr>)> = Vec::new();
        for s in &body.stmts {
            let HStmtKind::Compound { local, op: Arith::IntAdd, value } = &s.kind else { return None };
            let HExprKind::Index { arr, index, from_end: false } = &value.kind else { return None };
            let HExprKind::Local(a) = arr.kind else { return None };
            // A plain index: computing it can't panic, so the first pass
            // can't stop the program where the checked loop wouldn't
            // (an affine index's own arithmetic is checked, and could).
            let proven = matches!(index.kind, HExprKind::Local(x) if self.index_proven(a, index) && x == var);
            let int_array = matches!(&self.local_tys[a], Ty::Array(t) if **t == Ty::Int);
            if !proven || !int_array || value.ty != Ty::Int || self.local_tys[*local] != Ty::Int || !self.local_mut[*local]
                || *local >= var || hoist.counters.iter().any(|(c, _)| c == local) {
                return None;
            }
            match sums.iter_mut().find(|(s, _)| s == local) {
                Some((_, values)) => values.push(value),
                None => sums.push((*local, vec![value])),
            }
        }
        (!sums.is_empty() && sums.iter().all(|(_, values)| values.len() <= MAX_ADDS)).then_some(sums)
    }

    /// The copy without checks run in overflow blocks (see the module
    /// comment), if the body has their shape and the switch is on.
    #[allow(clippy::too_many_arguments)]
    fn sum_in_blocks(&mut self, var: Option<LocalId>, body: &HBlock, hoist: &bounds::Hoist, v: &str, ts: &str, te: &str, inclusive: bool) -> bool {
        if self.overflow_blocks == FactUse::Off || inclusive {
            return false;
        }
        let Some(sums) = self.block_sums(var, body, hoist) else { return false };
        let most = sums.iter().map(|(_, values)| values.len()).max().unwrap_or(1).next_power_of_two() as i64;
        let block = BLOCK / most;
        let (base, stop, seen) = (self.tmp(), self.tmp(), self.tmp());
        // Per sum: its wrapping total, and in debug builds a checked
        // shadow and whether it overflowed.
        let parts: Vec<(LocalId, usize, String, String, String)> = sums.iter()
            .map(|(s, values)| (*s, values.len(), self.tmp(), self.tmp(), self.tmp())).collect();
        self.line(format!("for (int64_t {base} = {ts}; {base} < {te};) {{"));
        self.indent += 1;
        self.line(format!("int64_t {stop} = (uint64_t){te} - (uint64_t){base} < {block}u ? {te} : {base} + {block};"));
        let mut init = vec![format!("uint64_t {seen} = 0")];
        init.extend(parts.iter().map(|(s, _, u, _, _)| format!("{u} = (uint64_t){}", self.names[*s])));
        self.line(format!("{};", init.join(", ")));
        self.line("#ifdef FC_DEBUG");
        for (s, _, _, shadow, over) in &parts {
            self.line(format!("int64_t {shadow} = {}; bool {over} = false;", self.names[*s]));
        }
        self.line("#endif");
        self.line(format!("for (int64_t {v} = {base}; {v} < {stop}; {v}++) {{"));
        self.indent += 1;
        for st in &body.stmts {
            let HStmtKind::Compound { local, value, .. } = &st.kind else { unreachable!("block_sums checked the shape") };
            let (_, _, u, shadow, over) = parts.iter().find(|p| p.0 == *local).expect("every sum has its parts");
            let (u, shadow, over) = (u.clone(), shadow.clone(), over.clone());
            self.src_line(st.line);
            self.begin_frame();
            let x = self.expr(value);
            let t = self.tmp();
            self.line(format!("uint64_t {t} = (uint64_t)(int64_t)({}); {u} += {t}; {seen} |= {t} + ((uint64_t)1 << {BIAS_BITS});", x.c));
            self.line("#ifdef FC_DEBUG");
            self.line(format!("if (__builtin_add_overflow({shadow}, (int64_t){t}, &{shadow})) {over} = true;"));
            self.line("#endif");
            self.end_frame();
        }
        self.indent -= 1;
        self.line("}");
        let mut keep = vec![format!("{seen} >> {} == 0", BIAS_BITS + 1)];
        for (s, n, ..) in &parts {
            let name = &self.names[*s];
            let room = format!("((int64_t)({stop} - {base}) * {n} << {BIAS_BITS})");
            keep.push(format!("{name} <= INT64_MAX - {room} && {name} >= INT64_MIN + {room}"));
        }
        // `all` keeps every block: `seen` is then only evaluated, not tested.
        let keep = if self.overflow_blocks == FactUse::Unproven { format!("((void){seen}, 1)") } else { keep.join(" && ") };
        self.line(format!("if ({keep}) {{"));
        self.indent += 1;
        for (s, _, u, shadow, over) in &parts {
            let name = self.names[*s].clone();
            self.line(format!("{name} = (int64_t){u};"));
            self.line("#ifdef FC_DEBUG");
            self.line(format!("if ({over} || {shadow} != {name}) fc_panic(FC_LOC, \"overflow fact violated (compiler bug): a sum checked once per block overflowed\");"));
            self.line("#endif");
        }
        self.indent -= 1;
        self.line("} else {");
        self.indent += 1;
        self.line(format!("for (int64_t {v} = {base}; {v} < {stop}; {v}++) {{"));
        self.block(body, true);
        self.line("}");
        self.indent -= 1;
        self.line("}");
        self.line(format!("{base} = {stop};"));
        self.indent -= 1;
        self.line("}");
        true
    }
}
