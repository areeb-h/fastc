//! A two-level loop nest copied as a whole (ADR 0124, `FASTC_LOOP_NEST`).
//!
//! bounds.rs and affine.rs copy only the innermost loop: each entry into
//! it evaluates the guard, and the outer loop's body is the guard and both
//! copies. That costs the guard once per outer iteration, and C compilers
//! won't unroll and jam a nest whose outer body branches between two
//! copies of the inner loop (GCC jams `for k { for j { g[j] += a[k][j] } }`
//! in hand-written C).
//!
//! A range loop over `k` whose body holds range loops over `j` (directly,
//! not inside an `if`, and with no loop inside them), no call, no `while`
//! and no loop over an array, is copied whole instead. Each fact the inner
//! loop's own copy would rest on is an index `c * j + Σ m * t + K` in
//! `0..xs.count()` (affine.rs; a plain `xs[j]` is `1 * j`, an invariant
//! `xs[x]` is `x`), or one of its arithmetic nodes not overflowing. Here
//! the terms `t` may also depend on `k`: through `k` itself and the
//! immutable ints the outer body binds (`row = k * n`), which stand for
//! their values. When
//! - no inner loop's own copy trusts an array the outer body declares
//!   (it doesn't exist where the guard runs, so the nest would check it at
//!   every index; that inner loop keeps its own copy and there is no nest),
//! - every array the facts index isn't resized or assigned in the nest,
//! - every term, and the inner loop's bounds, is a sum of literals,
//!   `k`, `xs.count()` of arrays the nest doesn't resize, and ints declared
//!   before the nest that it doesn't assign, under `+`, `-` and `*` with
//!   `k` in at most one factor of each product (so linear in `k`), and
//! - the coefficient of `j` (`c` and the invariant parts) doesn't depend
//!   on `k`,
//!
//! then for each `k` the index over `j` in `a(k)..b(k)` lies between its
//! values at `j = a(k)` and `j = b(k) - 1`, and each of those is linear in
//! `k`, so lies between its values at the first and last `k`: the index
//! stays between its values at the four corners. The guard computes the
//! four with checked arithmetic (an overflow fails it) and requires them
//! in bounds, and the same for each arithmetic node, which proves none
//! overflows. An empty inner range only makes the test stricter. The outer
//! loop's own indices get the ordinary one-loop facts (affine.rs over the
//! whole nest, which the arrays' and invariants' rules already cover).
//!
//! When the guard holds, the nest runs with every such check left out and
//! the inner loops without guards; otherwise the nest runs as before, each
//! inner loop with its own guard. The copy gets `restrict` pointers and is
//! outlined like any other (noalias.rs, outline.rs).
//!
//! Debug builds keep `FC_PROVEN` on every index left unchecked and
//! `FC_PROVEN_OP` on every node, as in affine.rs; `all` leaves out the
//! corner test, for the sabotage test only.

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

/// How deep a bound or term may nest, binding values included.
const DEPTH: u32 = 24;

/// What the copy of a nest relies on.
pub(crate) struct Nest {
    pub(crate) outer: bounds::Hoist,
    inner: Vec<Inner>,
    /// The bodies of the loops directly inside, by address: in the copy
    /// they run without guards.
    pub(crate) bodies: Vec<usize>,
    var: LocalId,
    lets: HashMap<LocalId, HExpr>,
    /// The `+`, `-`, `*` nodes in the values the outer body binds to
    /// immutable ints (`row = k * n`), by address, each linear in the outer
    /// variable: checked at both ends, then computed without checks.
    let_ops: Vec<(usize, HExpr)>,
}

struct Inner {
    start: HExpr,
    end: HExpr,
    inclusive: bool,
    trusted: Vec<bounds::Trusted>,
    affine: Vec<affine::Proven>,
    /// What the guard evaluates at the corners: an index into an array
    /// (with its least and greatest literal offsets), or an arithmetic
    /// node (no array) that must not overflow.
    corners: Vec<(Option<LocalId>, affine::Affine)>,
}

/// The rules every term follows (see the module comment).
struct Ctx<'a> {
    var: LocalId,
    lets: &'a HashMap<LocalId, HExpr>,
    assigned: &'a [LocalId],
    changed: &'a [LocalId],
}

impl Gen<'_> {
    /// Whether `e` follows the term rules, and if so whether it depends
    /// on the outer loop's variable.
    fn linear_in(&self, e: &HExpr, c: &Ctx, depth: u32) -> Option<bool> {
        if e.ty != Ty::Int || depth > DEPTH {
            return None;
        }
        match &e.kind {
            HExprKind::Int(_) => Some(false),
            HExprKind::Local(id) if *id == c.var => Some(true),
            HExprKind::Local(id) => match c.lets.get(id) {
                Some(v) => self.linear_in(v, c, depth + 1),
                None => (*id < c.var && !c.assigned.contains(id) && self.local_tys[*id] == Ty::Int).then_some(false),
            },
            HExprKind::Builtin(Builtin::ArrCount, args) => match args.as_slice() {
                [HExpr { kind: HExprKind::Local(a), .. }] => {
                    (*a < c.var && matches!(self.local_tys[*a], Ty::Array(_)) && !c.changed.contains(a) && !c.assigned.contains(a)).then_some(false)
                }
                _ => None,
            },
            HExprKind::Arith(op @ (Arith::IntAdd | Arith::IntSub | Arith::IntMul), a, b) => {
                let (x, y) = (self.linear_in(a, c, depth + 1)?, self.linear_in(b, c, depth + 1)?);
                (*op != Arith::IntMul || !(x && y)).then_some(x || y)
            }
            HExprKind::IntNeg(a) => self.linear_in(a, c, depth + 1),
            _ => None,
        }
    }

    /// The form's terms follow the rules and its coefficient doesn't
    /// depend on the outer variable.
    fn nest_form(&self, f: &affine::Affine, c: &Ctx) -> bool {
        f.vterms.iter().all(|(_, t)| self.linear_in(t, c, 0) == Some(false)) && f.terms.iter().all(|(_, t)| self.linear_in(t, c, 0).is_some())
    }

    /// The facts the copy of the nest of the range loop over `var` relies
    /// on, or nothing if it isn't such a nest or nothing would be gained.
    pub(crate) fn nest_plan(&self, var: Option<LocalId>, body: &HBlock) -> Option<Nest> {
        if self.loop_nest == FactUse::Off || self.bounds_affine == FactUse::Off || self.in_resumable {
            return None;
        }
        let var = var.filter(|v| !self.local_mut[*v])?;
        let direct: Vec<&HStmt> = body.stmts.iter().filter(|s| matches!(s.kind, HStmtKind::ForRange { .. })).collect();
        if direct.is_empty() {
            return None;
        }
        let mut ok = true;
        let mut loops = 0;
        let mut lets: HashMap<LocalId, HExpr> = HashMap::new();
        let mut assigned: Vec<LocalId> = Vec::new();
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::Call(..) | HExprKind::ExternCall(..) | HExprKind::CallParam(..) | HExprKind::CallFn(..), .. }) => ok = false,
            Node::Stmt(HStmt { kind: HStmtKind::While { .. } | HStmtKind::ForArray { .. }, .. }) => ok = false,
            Node::Stmt(HStmt { kind: HStmtKind::ForRange { .. }, .. }) => loops += 1,
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => assigned.push(*local),
            Node::Stmt(HStmt { kind: HStmtKind::Let { local, value }, .. }) if !self.local_mut[*local] && self.local_tys[*local] == Ty::Int => {
                lets.insert(*local, value.clone());
            }
            _ => {}
        });
        // Every loop inside is a direct one, with no loop inside it.
        if !ok || loops != direct.len() {
            return None;
        }
        let (outer_plain, changed) = self.trusted_here(var, body);
        let outer_affine = self.affine_indices(var, body, &outer_plain, &changed);
        let ctx = Ctx { var, lets: &lets, assigned: &assigned, changed: &changed };
        let mut inner = Vec::new();
        let mut bodies = Vec::new();
        for s in direct {
            let HStmtKind::ForRange { var: j, start, end, inclusive, body: mb } = &s.kind else { unreachable!() };
            bodies.push(mb as *const HBlock as usize);
            let Some(j) = j.filter(|j| !self.local_mut[*j]) else { continue };
            if self.linear_in(start, &ctx, 0).is_none() || self.linear_in(end, &ctx, 0).is_none() {
                continue;
            }
            let (plain, inner_changed) = self.trusted_here(j, mb);
            if !self.masked_indices(j, mb, &inner_changed).is_empty() || !self.element_counters(j, mb, &inner_changed).is_empty() {
                // The inner loop's own copy would trust its masked indices
                // or element counters, which the nest can't: keep that copy.
                return None;
            }
            if plain.iter().any(|(a, _)| *a > var) || self.affine_indices(j, mb, &plain, &inner_changed).iter().any(|p| p.arr > var) {
                // The inner loop's own copy would trust an array the outer
                // body declares, which doesn't exist where the nest's guard
                // runs: keep that copy rather than check it at every index.
                return None;
            }
            let plain: Vec<bounds::Trusted> = plain.into_iter().filter(|(a, x)| {
                !changed.contains(a) && !assigned.contains(a) && (*x == j || self.linear_in(&local_expr(*x), &ctx, 0).is_some())
            }).collect();
            let mut affine = self.affine_indices(j, mb, &plain, &changed);
            affine.retain(|p| !assigned.contains(&p.arr) && self.nest_form(&p.form, &ctx));
            let mut corners = Vec::new();
            for &(a, x) in &plain {
                let form = if x == j {
                    affine::Affine { coeff: 1, ..affine::Affine::constant(0) }
                } else {
                    affine::Affine { terms: vec![(1, local_expr(x))], ..affine::Affine::constant(0) }
                };
                corners.push((Some(a), form));
            }
            for p in &mut affine {
                if !p.arith.iter().all(|(_, f)| self.nest_form(f, &ctx)) {
                    p.arith.clear();
                }
                corners.push((Some(p.arr), p.form.clone()));
                corners.extend(p.arith.iter().map(|(_, f)| (None, f.clone())));
            }
            if !corners.is_empty() {
                inner.push(Inner { start: start.clone(), end: end.clone(), inclusive: *inclusive, trusted: plain, affine, corners });
            }
        }
        if inner.is_empty() {
            return None;
        }
        let mut let_ops = Vec::new();
        for s in &body.stmts {
            let HStmtKind::Let { local, value } = &s.kind else { continue };
            if !lets.contains_key(local) {
                continue;
            }
            let mut nodes = Vec::new();
            let mut stack = vec![value];
            while let Some(e) = stack.pop() {
                if let HExprKind::Arith(Arith::IntAdd | Arith::IntSub | Arith::IntMul, a, b) = &e.kind {
                    nodes.push(e);
                    stack.extend([&**a, &**b]);
                }
            }
            if nodes.iter().all(|e| self.linear_in(e, &ctx, 0).is_some()) {
                let_ops.extend(nodes.into_iter().map(|e| (e as *const HExpr as usize, e.clone())));
            }
        }
        Some(Nest { outer: bounds::Hoist { trusted: outer_plain, counters: Vec::new(), affine: outer_affine, masked: Vec::new(), counts: Vec::new() }, inner, bodies, var, lets, let_ops })
    }

    /// C for an int expression following the term rules at the outer
    /// variable's value `at`, with checked arithmetic setting `bad`.
    fn value_at(&mut self, e: &HExpr, nest: &Nest, at: &str, bad: &str, lines: &mut Vec<String>) -> String {
        match &e.kind {
            HExprKind::Int(k) if *k == i64::MIN => "INT64_MIN".into(),
            HExprKind::Int(k) => format!("INT64_C({k})"),
            HExprKind::Local(id) if *id == nest.var => at.to_owned(),
            HExprKind::Local(id) => match nest.lets.get(id) {
                Some(v) => self.value_at(v, nest, at, bad, lines),
                None => self.read_local(*id),
            },
            HExprKind::Builtin(Builtin::ArrCount, args) => format!("((int64_t){}->len)", self.value_at(&args[0], nest, at, bad, lines)),
            HExprKind::Arith(op, a, b) => {
                let x = self.value_at(a, nest, at, bad, lines);
                let y = self.value_at(b, nest, at, bad, lines);
                let op = match op {
                    Arith::IntAdd => "add",
                    Arith::IntSub => "sub",
                    _ => "mul",
                };
                let t = self.tmp();
                lines.push(format!("int64_t {t}; if (__builtin_{op}_overflow({x}, {y}, &{t})) {bad} = true;"));
                t
            }
            HExprKind::IntNeg(a) => {
                let x = self.value_at(a, nest, at, bad, lines);
                let t = self.tmp();
                lines.push(format!("int64_t {t}; if (__builtin_sub_overflow(INT64_C(0), {x}, &{t})) {bad} = true;"));
                t
            }
            _ => unreachable!("nest_plan checked the term rules"),
        }
    }

    /// The corner test (see the module comment), or nothing (`all`).
    fn nest_guard(&mut self, nest: &Nest, ts: &str, te: &str, inclusive: bool) -> Option<String> {
        if self.loop_nest == FactUse::Unproven {
            return None;
        }
        let bad = self.tmp();
        let last = self.tmp();
        let mut lines = vec![format!("bool {bad} = false;")];
        if inclusive {
            lines.push(format!("int64_t {last} = {te};"));
        } else {
            lines.push(format!("int64_t {last}; if (__builtin_sub_overflow({te}, INT64_C(1), &{last})) {bad} = true;"));
        }
        let mut conds = Vec::new();
        for (_, e) in &nest.let_ops {
            for at in [ts.to_owned(), last.clone()] {
                self.value_at(e, nest, &at, &bad, &mut lines);
            }
        }
        for inner in &nest.inner {
            // Indices differing only in the literal share a test, as in affine.rs.
            let mut groups: Vec<(Option<LocalId>, String, &affine::Affine, i64, i64)> = Vec::new();
            for (arr, form) in &inner.corners {
                let key = if arr.is_some() { form.key() } else { format!("{} {}", form.key(), form.k) };
                match groups.iter_mut().find(|g| g.0 == *arr && g.1 == key) {
                    Some(g) => (g.3, g.4) = (g.3.min(form.k), g.4.max(form.k)),
                    None => groups.push((*arr, key, form, form.k, form.k)),
                }
            }
            for at in [ts.to_owned(), last.clone()] {
                let lo = self.value_at(&inner.start, nest, &at, &bad, &mut lines);
                let end = self.value_at(&inner.end, nest, &at, &bad, &mut lines);
                let hi = if inner.inclusive {
                    end
                } else {
                    let t = self.tmp();
                    lines.push(format!("int64_t {t}; if (__builtin_sub_overflow({end}, INT64_C(1), &{t})) {bad} = true;"));
                    t
                };
                for (arr, _, form, kmin, kmax) in &groups {
                    // The coefficient may be a binding made inside the outer
                    // loop, which doesn't exist yet here: take its value.
                    let slope = self.tmp();
                    lines.push(format!("int64_t {slope} = INT64_C({});", form.coeff));
                    for (m, term) in &form.vterms {
                        let x = self.value_at(term, nest, &at, &bad, &mut lines);
                        let scaled = self.tmp();
                        lines.push(format!("int64_t {scaled}; if (__builtin_mul_overflow({x}, INT64_C({m}), &{scaled}) || __builtin_add_overflow({slope}, {scaled}, &{slope})) {bad} = true;"));
                    }
                    let base = self.tmp();
                    lines.push(format!("int64_t {base} = INT64_C(0);"));
                    for (m, term) in &form.terms {
                        let x = self.value_at(term, nest, &at, &bad, &mut lines);
                        let scaled = self.tmp();
                        lines.push(format!("int64_t {scaled}; if (__builtin_mul_overflow({x}, INT64_C({m}), &{scaled}) || __builtin_add_overflow({base}, {scaled}, &{base})) {bad} = true;"));
                    }
                    for j in [&lo, &hi] {
                        let mut ends = Vec::new();
                        for k in [kmin, kmax] {
                            let v = self.tmp();
                            lines.push(format!("int64_t {v}; if (__builtin_mul_overflow({j}, {slope}, &{v}) || __builtin_add_overflow({v}, {base}, &{v}) || __builtin_add_overflow({v}, INT64_C({k}), &{v})) {bad} = true;"));
                            ends.push(v);
                        }
                        if let Some(a) = arr {
                            conds.push(format!("{} >= 0 && {} < (int64_t){}->len", ends[0], ends[1], self.read_local(*a)));
                        }
                    }
                }
            }
        }
        conds.insert(0, format!("!{bad}"));
        Some(format!("({{ {} {}; }})", lines.join(" "), conds.join(" && ")))
    }

    /// The nest's two copies: the whole nest without the checks its facts
    /// make redundant, behind the guard, else as before.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn nest_copies(&mut self, nest: Nest, var: Option<LocalId>, body: &HBlock, header: String, ts: &str, te: &str, inclusive: bool) {
        let mut conds: Vec<String> = Vec::new();
        let outer = self.guard(&nest.outer, var, ts, te, inclusive);
        if outer != "1" {
            conds.push(outer);
        }
        conds.extend(self.nest_guard(&nest, ts, te, inclusive));
        let noalias = self.noalias(var, body);
        if let Some(test) = noalias.as_ref().and_then(|n| self.noalias_guard(n)) {
            conds.push(test);
        }
        let guard = if conds.is_empty() { "1".to_owned() } else { conds.join(" && ") };
        self.line(format!("if ({guard}) {{"));
        self.indent += 1;
        let outline = noalias.as_ref().and_then(|n| self.outline_plan(var, body, n, true));
        let restrict = noalias.as_ref().map(|n| self.noalias_open(n, outline.is_none()));
        let redirect = outline.as_ref().map(|_| self.outline_begin());
        let marks = (self.trusted.len(), self.proven_idx.len(), self.proven_ops.len(), self.nest_ready.len());
        let facts = nest.inner.iter().map(|i| (&i.trusted, &i.affine));
        for (trusted, affine) in std::iter::once((&nest.outer.trusted, &nest.outer.affine)).chain(facts) {
            self.trusted.extend(trusted.iter().copied());
            self.proven_idx.extend(affine.iter().map(|p| (p.arr, p.index)));
            self.proven_ops.extend(affine.iter().flat_map(|p| p.arith.iter().map(|(a, _)| *a)));
        }
        self.proven_ops.extend(nest.let_ops.iter().map(|(a, _)| *a));
        self.nest_ready.extend(nest.bodies.iter().copied());
        self.line(header.clone());
        self.block(body, true);
        self.line("}");
        if let (Some(plan), Some(r), Some(mark)) = (&outline, redirect, restrict) {
            let pointers = self.restrict[mark..].to_vec();
            self.outline_end(plan, r, &pointers, &[ts, te]);
        }
        self.trusted.truncate(marks.0);
        self.proven_idx.truncate(marks.1);
        self.proven_ops.truncate(marks.2);
        self.nest_ready.truncate(marks.3);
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
}

fn local_expr(id: LocalId) -> HExpr {
    HExpr { kind: HExprKind::Local(id), ty: Ty::Int }
}
