//! Affine indices in range loops (ADR 0118, `FASTC_BOUNDS_AFFINE`).
//!
//! bounds.rs trusts `xs[i]` where `i` is the loop variable or an immutable
//! int declared before the loop. This extends it to an index that is an
//! affine function of the loop variable:
//!
//! ```text
//! index = C * var + t1 + t2 + ... + k
//! ```
//!
//! where `k` is a literal, `C` is a literal or an invariant expression
//! (`k * n`), and each `t` is an invariant expression: int literals and
//! ints declared before the loop that nothing in the loop assigns, under
//! `+`, `-` and `*` (its value is the same on every iteration). Immutable
//! ints declared inside the body by `name = expr` stand for their (affine)
//! value, so `i = y * w + x` then `g[i - 1]` and `g[i + w]` qualify.
//!
//! For each fixed run of the loop such an index is a linear function of
//! the loop variable, so its values lie between those at the first and
//! the last iteration: it is in bounds on every iteration if it is at both
//! ends. The guard computes both ends with checked arithmetic (an overflow
//! makes the guard fail) before the loop and requires `0 <= end <
//! xs.count()` for each; `xs` must be an array declared before the loop
//! that nothing in it grows, shrinks or reassigns (bounds.rs's rule). When
//! the guard fails the copy with every check runs, so behaviour is
//! unchanged.
//!
//! The additions, subtractions and multiplications written in the index
//! itself are affine too. When every one of them is, the guard also
//! computes each at both ends with checked arithmetic, which proves none
//! overflows on any iteration, and the copy computes them without the
//! overflow check (`FC_PROVEN_ADD` and its kin, wrapping in unsigned so a
//! wrong proof is never undefined behaviour). Arithmetic elsewhere (a
//! name bound in the body, for instance) keeps its check.
//!
//! Debug builds keep checks that report a violated fact as a compiler bug
//! (`FC_PROVEN`, `FC_PROVEN_ADD`…).

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

/// `(coeff + Σ vm * vterm) * var + Σ mult * term + k`.
#[derive(Clone)]
pub(crate) struct Affine {
    pub(crate) coeff: i64,
    pub(crate) vterms: Vec<(i64, HExpr)>,
    pub(crate) terms: Vec<(i64, HExpr)>,
    pub(crate) k: i64,
}

fn product(a: &HExpr, b: &HExpr) -> HExpr {
    HExpr { kind: HExprKind::Arith(Arith::IntMul, Box::new(a.clone()), Box::new(b.clone())), ty: Ty::Int }
}

impl Affine {
    pub(crate) fn constant(k: i64) -> Self {
        Affine { coeff: 0, vterms: Vec::new(), terms: Vec::new(), k }
    }

    fn add(mut self, other: Affine) -> Option<Self> {
        self.coeff = self.coeff.checked_add(other.coeff)?;
        self.k = self.k.checked_add(other.k)?;
        self.vterms.extend(other.vterms);
        self.terms.extend(other.terms);
        Some(self)
    }

    fn scale(mut self, by: i64) -> Option<Self> {
        self.coeff = self.coeff.checked_mul(by)?;
        self.k = self.k.checked_mul(by)?;
        for (m, _) in self.vterms.iter_mut().chain(self.terms.iter_mut()) {
            *m = m.checked_mul(by)?;
        }
        Some(self)
    }

    /// Times an invariant expression `e`.
    fn times(self, e: &HExpr) -> Self {
        let mut vterms: Vec<(i64, HExpr)> = self.vterms.iter().map(|(m, t)| (*m, product(t, e))).collect();
        if self.coeff != 0 {
            vterms.push((self.coeff, e.clone()));
        }
        let mut terms: Vec<(i64, HExpr)> = self.terms.iter().map(|(m, t)| (*m, product(t, e))).collect();
        if self.k != 0 {
            terms.push((self.k, e.clone()));
        }
        Affine { coeff: 0, vterms, terms, k: 0 }
    }

    /// Structural key of everything but `k` (printed HIR is structural).
    pub(crate) fn key(&self) -> String {
        format!("{} {:?} {:?}", self.coeff, self.vterms, self.terms)
    }
}

/// An index the copy without checks can trust once the guard holds.
pub(crate) struct Proven {
    pub(crate) arr: LocalId,
    /// The index expression's address: the emitter recognises it by that.
    pub(crate) index: usize,
    pub(crate) form: Affine,
    /// The arithmetic nodes written in the index, by address, with their
    /// forms; empty if any of them isn't affine.
    pub(crate) arith: Vec<(usize, Affine)>,
}

/// What the analysis of one loop knows.
struct Scope {
    var: LocalId,
    lets: HashMap<LocalId, HExpr>,
    assigned: Vec<LocalId>,
}

/// How deep an index may nest (let-bound locals included) and still be
/// analysed; beyond that the index is simply checked.
const DEPTH: u32 = 24;

impl Gen<'_> {
    /// An int that has one value for the whole loop.
    fn invariant_local(&self, id: LocalId, s: &Scope) -> bool {
        id < s.var && self.local_tys[id] == Ty::Int && (!self.local_mut[id] || !s.assigned.contains(&id))
    }

    /// An expression of literals and invariant ints under `+`, `-`, `*`.
    fn invariant_expr(&self, e: &HExpr, s: &Scope, depth: u32) -> bool {
        if e.ty != Ty::Int || depth > DEPTH {
            return false;
        }
        match &e.kind {
            HExprKind::Int(_) => true,
            HExprKind::Local(id) => self.invariant_local(*id, s),
            HExprKind::Arith(Arith::IntAdd | Arith::IntSub | Arith::IntMul, a, b) => {
                self.invariant_expr(a, s, depth + 1) && self.invariant_expr(b, s, depth + 1)
            }
            _ => false,
        }
    }

    fn affine(&self, e: &HExpr, s: &Scope, depth: u32) -> Option<Affine> {
        if e.ty != Ty::Int || depth > DEPTH {
            return None;
        }
        match &e.kind {
            HExprKind::Int(k) => return Some(Affine::constant(*k)),
            HExprKind::Local(id) if *id == s.var => return Some(Affine { coeff: 1, ..Affine::constant(0) }),
            _ => {}
        }
        if self.invariant_expr(e, s, depth) {
            return Some(Affine { terms: vec![(1, e.clone())], ..Affine::constant(0) });
        }
        match &e.kind {
            HExprKind::Local(id) => self.affine(s.lets.get(id)?, s, depth + 1),
            HExprKind::Arith(Arith::IntAdd, a, b) => self.affine(a, s, depth + 1)?.add(self.affine(b, s, depth + 1)?),
            HExprKind::Arith(Arith::IntSub, a, b) => self.affine(a, s, depth + 1)?.add(self.affine(b, s, depth + 1)?.scale(-1)?),
            HExprKind::Arith(Arith::IntMul, a, b) => match (&a.kind, &b.kind) {
                (HExprKind::Int(c), _) => self.affine(b, s, depth + 1)?.scale(*c),
                (_, HExprKind::Int(c)) => self.affine(a, s, depth + 1)?.scale(*c),
                // One side invariant: `k * n`, `(k + 1) * w`.
                _ if self.invariant_expr(b, s, depth + 1) => Some(self.affine(a, s, depth + 1)?.times(b)),
                _ if self.invariant_expr(a, s, depth + 1) => Some(self.affine(b, s, depth + 1)?.times(a)),
                _ => None,
            },
            HExprKind::IntNeg(a) => self.affine(a, s, depth + 1)?.scale(-1),
            _ => None,
        }
    }

    /// The forms of the `+`, `-` and `*` written in `e` (not in names it
    /// reads), or nothing if one isn't affine.
    fn index_arith(&self, e: &HExpr, s: &Scope) -> Option<Vec<(usize, Affine)>> {
        let mut nodes: Vec<&HExpr> = Vec::new();
        let mut stack = vec![e];
        while let Some(n) = stack.pop() {
            if let HExprKind::Arith(op, a, b) = &n.kind {
                if !matches!(op, Arith::IntAdd | Arith::IntSub | Arith::IntMul) {
                    return None;
                }
                nodes.push(n);
                stack.extend([&**a, &**b]);
            }
        }
        nodes.iter().map(|n| Some((*n as *const HExpr as usize, self.affine(n, s, 0)?))).collect()
    }

    /// The affine indices of arrays in `body` other than those `plain`
    /// already trusts, for a loop over `var`. `changed` are the arrays the
    /// loop may resize or reassign. Empty when the switch is off.
    pub(crate) fn affine_indices(&self, var: LocalId, body: &HBlock, plain: &[bounds::Trusted], changed: &[LocalId]) -> Vec<Proven> {
        if self.bounds_affine == FactUse::Off || self.local_mut[var] {
            return Vec::new();
        }
        let mut scope = Scope { var, lets: HashMap::new(), assigned: Vec::new() };
        let mut sites: Vec<(LocalId, HExpr, usize)> = Vec::new();
        // bounds.rs refuses loops with direct calls; a call of a function
        // value is refused here too, so nothing unseen runs in the loop.
        let mut opaque = false;
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::CallParam(..) | HExprKind::CallFn(..), .. }) => opaque = true,
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => scope.assigned.push(*local),
            Node::Stmt(HStmt { kind: HStmtKind::Let { local, value }, .. }) if !self.local_mut[*local] && self.local_tys[*local] == Ty::Int => {
                scope.lets.insert(*local, value.clone());
            }
            Node::Expr(HExpr { kind: HExprKind::Index { arr, index, from_end: false }, .. }) => {
                if let HExprKind::Local(a) = arr.kind {
                    sites.push((a, (**index).clone(), &**index as *const HExpr as usize));
                }
            }
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => {
                if let Some(Step::Index { index, from_end: false }) = place.path.first() {
                    sites.push((place.local, index.clone(), index as *const HExpr as usize));
                }
            }
            _ => {}
        });
        let mut out = Vec::new();
        if opaque {
            return out;
        }
        for (a, index, address) in sites {
            if a >= var || !matches!(self.local_tys[a], Ty::Array(_)) || changed.contains(&a) {
                continue;
            }
            if let HExprKind::Local(x) = index.kind {
                if plain.contains(&(a, x)) {
                    continue;
                }
            }
            if let Some(form) = self.affine(&index, &scope, 0) {
                // The copy computes from the original nodes: their
                // addresses, not the clone's.
                let arith = self.index_arith(&index, &scope).unwrap_or_default();
                let originals = original_arith(body, address);
                let arith = if arith.len() == originals.len() { originals.into_iter().zip(arith).map(|(o, (_, f))| (o, f)).collect() } else { Vec::new() };
                out.push(Proven { arr: a, index: address, form, arith });
            }
        }
        out
    }

    /// What the loop over `var` binds and assigns, for `affine`.
    fn scope_of(&self, var: LocalId, body: &HBlock) -> Scope {
        let mut scope = Scope { var, lets: HashMap::new(), assigned: Vec::new() };
        walk_block(body, &mut |n| match n {
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => scope.assigned.push(*local),
            Node::Stmt(HStmt { kind: HStmtKind::Let { local, value }, .. }) if !self.local_mut[*local] && self.local_tys[*local] == Ty::Int => {
                scope.lets.insert(*local, value.clone());
            }
            _ => {}
        });
        scope
    }

    /// The step of index `e` per iteration of the loop over `var` when it
    /// is affine with a literal coefficient (noalias.rs), or nothing.
    pub(crate) fn index_step(&self, var: LocalId, body: &HBlock, e: &HExpr) -> Option<i64> {
        let form = self.affine(e, &self.scope_of(var, body), 0)?;
        form.vterms.is_empty().then_some(form.coeff)
    }

    /// A test that the values the indices `idx` take over the loop from
    /// `ts` to `te` lie in pairwise disjoint ranges (noalias.rs), each
    /// index affine with a nonzero literal step; nothing if one isn't. An
    /// overflow computing the ends makes the test false.
    pub(crate) fn ranges_apart(&mut self, var: LocalId, body: &HBlock, idx: &[HExpr], ts: &str, te: &str, inclusive: bool) -> Option<String> {
        let scope = self.scope_of(var, body);
        let forms: Vec<Affine> = idx.iter().map(|e| self.affine(e, &scope, 0).filter(|f| f.vterms.is_empty() && f.coeff != 0)).collect::<Option<_>>()?;
        let bad = self.tmp();
        let last = self.tmp();
        let mut lines = vec![format!("bool {bad} = false;")];
        if inclusive {
            lines.push(format!("int64_t {last} = {te};"));
        } else {
            lines.push(format!("int64_t {last}; if (__builtin_sub_overflow({te}, INT64_C(1), &{last})) {bad} = true;"));
        }
        let mut ends = Vec::new();
        for form in &forms {
            let base = self.sum_c(&form.terms, 0, &bad, &mut lines);
            let slope = format!("INT64_C({})", form.coeff);
            let a = self.at_c(&slope, &base, ts, form.k, &bad, &mut lines);
            let b = self.at_c(&slope, &base, &last, form.k, &bad, &mut lines);
            let (lo, hi) = (self.tmp(), self.tmp());
            lines.push(format!("int64_t {lo} = {a} < {b} ? {a} : {b}, {hi} = {a} < {b} ? {b} : {a};"));
            ends.push((lo, hi));
        }
        let mut conds = vec![format!("!{bad}")];
        for (i, (lo, hi)) in ends.iter().enumerate() {
            for (lo2, hi2) in &ends[i + 1..] {
                conds.push(format!("({hi} < {lo2} || {hi2} < {lo})"));
            }
        }
        Some(format!("({{ {} {}; }})", lines.join(" "), conds.join(" && ")))
    }

    /// C for an invariant term, with checked arithmetic setting `bad`.
    pub(crate) fn term_c(&mut self, e: &HExpr, bad: &str, lines: &mut Vec<String>) -> String {
        match &e.kind {
            HExprKind::Int(k) if *k == i64::MIN => "INT64_MIN".into(),
            HExprKind::Int(k) => format!("INT64_C({k})"),
            HExprKind::Local(id) => self.read_local(*id),
            HExprKind::Arith(op, a, b) => {
                let x = self.term_c(a, bad, lines);
                let y = self.term_c(b, bad, lines);
                let op = match op {
                    Arith::IntAdd => "add",
                    Arith::IntSub => "sub",
                    _ => "mul",
                };
                let t = self.tmp();
                lines.push(format!("int64_t {t}; if (__builtin_{op}_overflow({x}, {y}, &{t})) {bad} = true;"));
                t
            }
            _ => unreachable!("affine terms are invariant expressions"),
        }
    }

    /// `Σ m * t` over `terms`, checked; the temporary holding it.
    pub(crate) fn sum_c(&mut self, terms: &[(i64, HExpr)], start: i64, bad: &str, lines: &mut Vec<String>) -> String {
        let sum = self.tmp();
        lines.push(format!("int64_t {sum} = INT64_C({start});"));
        for (m, term) in terms {
            let x = self.term_c(term, bad, lines);
            let scaled = self.tmp();
            lines.push(format!("int64_t {scaled}; if (__builtin_mul_overflow({x}, INT64_C({m}), &{scaled}) || __builtin_add_overflow({sum}, {scaled}, &{sum})) {bad} = true;"));
        }
        sum
    }

    /// The form's value at the loop variable `end`, plus `k` (checked).
    fn at_c(&mut self, slope: &str, base: &str, end: &str, k: i64, bad: &str, lines: &mut Vec<String>) -> String {
        let at = self.tmp();
        lines.push(format!("int64_t {at}; if (__builtin_mul_overflow({end}, {slope}, &{at}) || __builtin_add_overflow({at}, {base}, &{at}) || __builtin_add_overflow({at}, INT64_C({k}), &{at})) {bad} = true;"));
        at
    }

    /// The guard's test that every proven index is in bounds at both ends
    /// of a loop from `ts` to `te`, and that the arithmetic written in each
    /// fully affine index doesn't overflow at either end: a GNU statement
    /// expression, so its temporaries live only inside the test.
    pub(crate) fn affine_guard(&mut self, proven: &[Proven], ts: &str, te: &str, inclusive: bool) -> Option<String> {
        if proven.is_empty() || self.bounds_affine == FactUse::Unproven {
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
        // Indices differing only in `k` share a test: the least `k` and
        // the greatest, at both ends of the loop.
        let mut groups: Vec<(LocalId, String, &Affine, i64, i64)> = Vec::new();
        for p in proven {
            let key = p.form.key();
            match groups.iter_mut().find(|g| g.0 == p.arr && g.1 == key) {
                Some(g) => (g.3, g.4) = (g.3.min(p.form.k), g.4.max(p.form.k)),
                None => groups.push((p.arr, key, &p.form, p.form.k, p.form.k)),
            }
        }
        let mut conds = Vec::new();
        for (arr, _, form, kmin, kmax) in groups {
            let len = format!("(int64_t){}->len", self.read_local(arr));
            let slope = self.sum_c(&form.vterms, form.coeff, &bad, &mut lines);
            let base = self.sum_c(&form.terms, 0, &bad, &mut lines);
            for end in [ts, last.as_str()] {
                let lo = self.at_c(&slope, &base, end, kmin, &bad, &mut lines);
                let hi = self.at_c(&slope, &base, end, kmax, &bad, &mut lines);
                conds.push(format!("{lo} >= 0 && {hi} < {len}"));
            }
        }
        // Each `+`, `-`, `*` written in a fully affine index, at both
        // ends: any overflow fails the guard.
        let mut seen: Vec<String> = Vec::new();
        for p in proven {
            for (_, form) in &p.arith {
                let key = format!("{} {}", form.key(), form.k);
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let slope = self.sum_c(&form.vterms, form.coeff, &bad, &mut lines);
                let base = self.sum_c(&form.terms, 0, &bad, &mut lines);
                for end in [ts, last.as_str()] {
                    self.at_c(&slope, &base, end, form.k, &bad, &mut lines);
                }
            }
        }
        Some(format!("({{ {} !{bad} && {}; }})", lines.join(" "), conds.join(" && ")))
    }
}

/// The addresses of the `+`, `-`, `*` nodes written in the index at
/// `address` in `body`, in the order `index_arith` visits a clone of it.
fn original_arith(body: &HBlock, address: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut done = false;
    let mut visit = |e: &HExpr| {
        if done || e as *const HExpr as usize != address {
            return;
        }
        done = true;
        let mut stack = vec![e];
        while let Some(n) = stack.pop() {
            if let HExprKind::Arith(_, a, b) = &n.kind {
                out.push(n as *const HExpr as usize);
                stack.extend([&**a, &**b]);
            }
        }
    };
    walk_block(body, &mut |n| match n {
        Node::Expr(e) => visit(e),
        Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => {
            if let Some(Step::Index { index, .. }) = place.path.first() {
                visit(index)
            }
        }
        _ => {}
    });
    out
}

impl Gen<'_> {
    /// Whether the copy without checks has proven `arr[index]` in bounds:
    /// a plain index (bounds.rs) or an affine one.
    pub(crate) fn index_proven(&self, arr: LocalId, index: &HExpr) -> bool {
        match index.kind {
            HExprKind::Local(x) if self.trusted.contains(&(arr, x)) => true,
            _ => self.proven_idx.contains(&(arr, index as *const HExpr as usize)),
        }
    }

    pub(crate) fn proven_helpers(&mut self) {
        if self.proven_helper {
            return;
        }
        self.proven_helper = true;
        self.statics.push_str(concat!(
            "#ifdef FC_DEBUG\n",
            "static inline __attribute__((unused)) usize fc_proven_idx(const FcArr *a, int64_t i, const char *f, int l) {\n",
            "    if (i < 0 || (uint64_t)i >= a->len) fc_panic(f, l, \"bounds fact violated (compiler bug): index %lld was proven in bounds (count %zu)\", (long long)i, (size_t)a->len);\n",
            "    return (usize)i;\n",
            "}\n",
            "static inline __attribute__((unused)) int64_t fc_proven_arith(bool over, int64_t r, const char *f, int l) {\n",
            "    if (over) fc_panic(f, l, \"overflow fact violated (compiler bug): arithmetic proven not to overflow overflowed\");\n",
            "    return r;\n",
            "}\n",
            "#define FC_PROVEN(a, i, f, l) fc_proven_idx((a), (i), (f), (l))\n",
            "#define FC_PROVEN_OP(op, a, b, f, l) ({ int64_t fc_r_; bool fc_o_ = __builtin_##op##_overflow((int64_t)(a), (int64_t)(b), &fc_r_); fc_proven_arith(fc_o_, fc_r_, (f), (l)); })\n",
            "#else\n",
            "#define FC_PROVEN(a, i, f, l) ((usize)(i))\n",
            "#define FC_PROVEN_OP(op, a, b, f, l) FC_PROVEN_##op((uint64_t)(int64_t)(a), (uint64_t)(int64_t)(b))\n",
            "#endif\n",
            "#define FC_PROVEN_add(a, b) ((int64_t)((a) + (b)))\n",
            "#define FC_PROVEN_sub(a, b) ((int64_t)((a) - (b)))\n",
            "#define FC_PROVEN_mul(a, b) ((int64_t)((a) * (b)))\n",
        ));
    }

    /// The position of a proven index into array `a` (C), `i` (C): the
    /// index itself in release builds; debug builds check it and report a
    /// violated fact as a compiler bug.
    pub(crate) fn proven_position(&mut self, a: &str, i: &str) -> String {
        self.proven_helpers();
        format!("FC_PROVEN({a}, {i}, FC_LOC)")
    }

    /// `x op y` for an int `+`, `-` or `*` node `e` the guard proved can't
    /// overflow, or nothing.
    pub(crate) fn proven_arith(&mut self, e: &HExpr, op: Arith, x: &str, y: &str) -> Option<String> {
        if e.ty != Ty::Int || !self.proven_ops.contains(&(e as *const HExpr as usize)) {
            return None;
        }
        let op = match op {
            Arith::IntAdd => "add",
            Arith::IntSub => "sub",
            Arith::IntMul => "mul",
            _ => return None,
        };
        self.proven_helpers();
        Some(format!("FC_PROVEN_OP({op}, {x}, {y}, FC_LOC)"))
    }
}
