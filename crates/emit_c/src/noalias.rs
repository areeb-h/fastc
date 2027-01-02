//! `restrict` element pointers in a range loop's copy without checks
//! (ADR 0118, `FASTC_NOALIAS`).
//!
//! C compilers can't tell that a loop writing one array's elements doesn't
//! change the elements it reads from another: GCC versions such a loop with
//! a run-time overlap test per pair of accesses and gives up past
//! `--param vect-max-version-for-alias-checks` (10) of them. Fastc's
//! arrays rarely share elements (copy-on-write makes a written array
//! unique first), but "rarely" isn't a proof: a slice of 64 bytes or more
//! shares its root's elements (ADR 0049), and borrowed arguments are not
//! counted. So the proof is a run-time test, made once before the loop.
//!
//! When the loop gets a copy without checks (bounds.rs), and
//! - every array the copy writes is written only as `xs[e] = v` or
//!   `xs[e] op= v` (one index step), was made unique before the loop
//!   (`Gen::unique`, so no store inside reallocates it), holds ints,
//!   floats, bools or fixed-width ints, and is otherwise only read as
//!   `xs[e]` or counted;
//! - every array the loop touches is a local declared before it, and no
//!   other local could reach an array (only scalars, strings and arrays
//!   of scalars), with no call, lambda or pipeline in the loop;
//!
//! then the guard also requires each written array's elements not to
//! overlap the elements of any other array the loop names. Inside the
//! copy each such array's elements are read and written through a
//! `restrict` pointer loaded once before the loop. Every access to a
//! written array in the copy goes through its pointer, and no array the
//! loop reads overlaps one it writes, which is what C requires of
//! `restrict`. When the test fails, the copy with every check runs.
//!
//! For GCC, which ignores `restrict` on block-scope pointers, the copy's
//! loop also gets `#pragma GCC ivdep` when no memory location is touched
//! by two iterations unless only read: each written array is accessed at
//! indices with nonzero literal steps, the loop changes no `mut` parameter
//! and holds no inner loop. A written array accessed at several indices
//! (the rows of a matrix) needs their ranges over the loop apart; that is
//! tested before the loop, which is emitted twice, with and without the
//! pragma.
//!
//! Debug builds check the same disjointness at the top of the copy and
//! report a violation as a compiler bug; `all` (research builds) leaves
//! the test out of the guard, for the sabotage test only.

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};
use std::collections::{BTreeSet, HashSet};

fn scalar(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool)
}

/// The arrays of a loop given `restrict` pointers.
pub(crate) struct NoAlias {
    /// Each array with a pointer, and whether the loop writes it.
    arrays: Vec<(LocalId, bool)>,
    /// Every array local the loop names (all checked against the written ones).
    named: Vec<LocalId>,
    /// Whether GCC may also be told the loop has no memory dependence
    /// between iterations (`#pragma GCC ivdep`): each written array is
    /// read and written at indices whose steps per iteration are nonzero
    /// literals (so one index never meets itself on two iterations; `apart`
    /// covers two indices), and the loop changes no other memory (no inner
    /// loop, no `mut` parameter).
    ivdep: bool,
    /// The distinct indices of each written array accessed at more than
    /// one: `ivdep` holds only if their ranges over the loop are apart,
    /// which the guard tests.
    apart: Vec<(LocalId, Vec<HExpr>)>,
    var: LocalId,
}

impl NoAlias {
    /// Whether the loop names array `a`.
    pub(crate) fn names(&self, a: LocalId) -> bool {
        self.named.contains(&a)
    }

    /// Whether `restrict` tells the C compiler anything: two arrays with
    /// pointers, or one array's rows given a pointer each.
    pub(crate) fn separates(&self, form_pointers: bool) -> bool {
        self.arrays.len() >= 2 || (form_pointers && self.ivdep && !self.apart.is_empty())
    }
}

impl Gen<'_> {
    /// The arrays of the loop over `var` whose elements can go through
    /// `restrict` pointers, or nothing.
    pub(crate) fn noalias(&self, var: Option<LocalId>, body: &HBlock) -> Option<NoAlias> {
        let var = var?;
        // Inside a loop that already reaches arrays through `restrict`
        // pointers, a second pointer to the same elements would break
        // C's rule that a restrict object is reached through one
        // pointer while it is live; the outer pointers serve the loop.
        if self.noalias == FactUse::Off || self.in_resumable || !self.restrict.is_empty() {
            return None;
        }
        let mut ivdep = true;
        let mut sites: HashMap<LocalId, Vec<(String, HExpr)>> = HashMap::new();
        let mut opaque = false;
        let mut total: HashMap<LocalId, usize> = HashMap::new();
        let mut allowed: HashMap<LocalId, usize> = HashMap::new();
        let mut written: BTreeSet<LocalId> = BTreeSet::new();
        let mut bad: HashSet<LocalId> = HashSet::new();
        let mut named: Vec<LocalId> = Vec::new();
        let tys = &self.local_tys;
        let name = |a: LocalId, named: &mut Vec<LocalId>| {
            if matches!(tys[a], Ty::Array(_)) && !named.contains(&a) {
                named.push(a);
            }
        };
        walk_block(body, &mut |n| match n {
            Node::Expr(e) => match &e.kind {
                HExprKind::Local(a) => {
                    match &tys[*a] {
                        Ty::Array(et) if scalar(et) => *total.entry(*a).or_default() += 1,
                        t if scalar(t) || matches!(t, Ty::Str | Ty::Unit) => {}
                        _ => opaque = true,
                    }
                    name(*a, &mut named);
                }
                HExprKind::Index { arr, index, .. } => match arr.kind {
                    HExprKind::Local(a) => {
                        *allowed.entry(a).or_default() += 1;
                        sites.entry(a).or_default().push((format!("{index:?}"), (**index).clone()));
                    }
                    _ => opaque = true,
                },
                HExprKind::Builtin(Builtin::ArrCount, args) => {
                    if let [HExpr { kind: HExprKind::Local(a), .. }] = args.as_slice() {
                        *allowed.entry(*a).or_default() += 1;
                    }
                }
                HExprKind::Call(..) | HExprKind::ExternCall(..) | HExprKind::CallParam(..) | HExprKind::CallFn(..) | HExprKind::Lambda(..)
                | HExprKind::MakeFn(..) | HExprKind::Inline { .. } | HExprKind::Each { .. } | HExprKind::Fallible { .. } | HExprKind::Catch { .. } => opaque = true,
                HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _)
                | HExprKind::Remove(p, _) | HExprKind::WriteBytes { place: p, .. } => {
                    bad.insert(p.local);
                    name(p.local, &mut named);
                    ivdep = false;
                }
                _ => {}
            },
            Node::Stmt(s) => match &s.kind {
                HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } => {
                    match (place.path.as_slice(), &tys[place.local]) {
                        ([Step::Index { index, .. }], Ty::Array(et)) if scalar(et) => {
                            written.insert(place.local);
                            sites.entry(place.local).or_default().push((format!("{index:?}"), index.clone()));
                        }
                        // A field, a nested array or a `mut` record: what
                        // iterations touch there isn't followed, so they
                        // may depend on each other.
                        _ => {
                            bad.insert(place.local);
                            ivdep = false;
                        }
                    }
                    name(place.local, &mut named);
                }
                HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. } => {
                    bad.insert(*local);
                    name(*local, &mut named);
                    // A `mut` parameter is memory the caller owns.
                    if self.read_local(*local).starts_with("(*") {
                        ivdep = false;
                    }
                }
                HStmtKind::While { .. } | HStmtKind::ForRange { .. } | HStmtKind::ForArray { .. } => ivdep = false,
                HStmtKind::IfLet { .. } | HStmtKind::Region { .. } | HStmtKind::Raise(_) => opaque = true,
                _ => {}
            },
        });
        if opaque || written.is_empty() {
            return None;
        }
        let fits = |a: LocalId| a < var && !bad.contains(&a) && total.get(&a) == allowed.get(&a);
        for &w in &written {
            if !fits(w) || !self.unique.contains(&w) || self.narrow_type(w).is_some() {
                return None;
            }
        }
        if named.iter().any(|&a| a >= var) {
            return None;
        }
        named.sort_unstable();
        let mut arrays: Vec<(LocalId, bool)> = named.iter().filter(|&&a| fits(a) && total.contains_key(&a) || written.contains(&a)).map(|&a| (a, written.contains(&a))).collect();
        arrays.dedup();
        let mut apart = Vec::new();
        for w in &written {
            let mut forms: Vec<&(String, HExpr)> = Vec::new();
            for site in &sites[w] {
                if !forms.iter().any(|f| f.0 == site.0) {
                    forms.push(site);
                }
            }
            if !forms.iter().all(|f| matches!(self.index_step(var, body, &f.1), Some(c) if c != 0)) {
                ivdep = false;
            } else if forms.len() > 1 {
                apart.push((*w, forms.iter().map(|f| f.1.clone()).collect()));
            }
        }
        if !ivdep {
            apart.clear();
        }
        Some(NoAlias { arrays, named, ivdep, apart, var })
    }

    /// The element type of array `a` as the copy reads it.
    pub(crate) fn element_c(&self, a: LocalId) -> String {
        match (&self.local_tys[a], self.narrow_type(a)) {
            (_, Some((ct, _))) => ct.to_owned(),
            (Ty::Array(et), None) => self.ctype(et),
            _ => unreachable!("only arrays get restrict pointers"),
        }
    }

    /// The pairs of arrays whose elements must not overlap: each written
    /// array against every other array the loop names.
    fn disjoint_pairs(&self, n: &NoAlias) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for &(w, writes) in &n.arrays {
            if !writes {
                continue;
            }
            for &a in &n.named {
                if a == w || (a < w && n.arrays.contains(&(a, true))) {
                    continue;
                }
                let elems = |id: LocalId| format!("{}, sizeof({})", self.read_local(id), self.element_c(id));
                out.push((elems(w), elems(a)));
            }
        }
        out
    }

    fn noalias_helpers(&mut self) {
        if self.noalias_helper {
            return;
        }
        self.noalias_helper = true;
        self.statics.push_str(concat!(
            "static inline __attribute__((unused)) bool fc_disjoint(const FcArr *a, size_t ea, const FcArr *b, size_t eb) {\n",
            "    uintptr_t x = (uintptr_t)a->data, y = (uintptr_t)b->data;\n",
            "    return a->len == 0 || b->len == 0 || x + a->len * ea <= y || y + b->len * eb <= x;\n",
            "}\n",
            "#if defined(__GNUC__) && !defined(__clang__)\n",
            "#define FC_IVDEP _Pragma(\"GCC ivdep\")\n",
            "#define FC_OUTLINED static __attribute__((noinline, unused))\n",
            // One array's elements passed as several `restrict` pointers,
            // each used only at indices proven apart from the others'
            // (noalias.rs's split_pointers), is defined C that GCC's
            // -Wrestrict, matching arguments only, warns about.
            "#pragma GCC diagnostic ignored \"-Wrestrict\"\n",
            "#else\n",
            "#define FC_IVDEP\n",
            "#define FC_OUTLINED static inline __attribute__((always_inline, unused))\n",
            "#endif\n",
        ));
    }

    /// The tests the facts rest on: written arrays apart from the other
    /// arrays, and each written array's distinct indices apart.
    fn noalias_tests(&mut self, n: &NoAlias) -> Vec<String> {
        self.noalias_helpers();
        self.disjoint_pairs(n).iter().map(|(w, a)| format!("fc_disjoint({w}, {a})")).collect()
    }

    /// The guard's tests, or nothing (`all`).
    pub(crate) fn noalias_guard(&mut self, n: &NoAlias) -> Option<String> {
        if self.noalias == FactUse::Unproven {
            return None;
        }
        let tests = self.noalias_tests(n);
        (!tests.is_empty()).then(|| tests.join(" && "))
    }

    fn debug_check(&mut self, tests: &[String]) {
        if !tests.is_empty() {
            let line = self.cur_line;
            self.line("#ifdef FC_DEBUG");
            self.line(format!("if (!({})) fc_panic(__FILE__, {line}, \"noalias fact violated (compiler bug): arrays proven not to overlap overlap\");", tests.join(" && ")));
            self.line("#endif");
        }
    }

    /// At the top of the copy without checks: the debug check and the
    /// pointers, declared unless the copy is outlined (outline.rs), whose
    /// function takes them as parameters. Returns how many entries of
    /// `self.restrict` to drop after.
    pub(crate) fn noalias_open(&mut self, n: &NoAlias, declare: bool) -> usize {
        let tests = self.noalias_tests(n);
        self.debug_check(&tests);
        let mark = self.restrict.len();
        for &(a, _) in &n.arrays {
            let ct = self.element_c(a);
            let p = self.tmp();
            if declare {
                self.line(format!("{ct} *restrict {p} = ({ct} *){}->data;", self.read_local(a)));
            }
            self.restrict.push((a, p));
        }
        mark
    }

    /// The copy's loop: with GCC's pragma when the loop qualifies. When a
    /// written array is accessed at several indices, the pragma holds only
    /// if their ranges are apart, so the loop is emitted twice behind that
    /// test (`all`: the pragma without the test).
    pub(crate) fn noalias_loop(&mut self, n: &NoAlias, body: &HBlock, header: &str, ts: &str, te: &str, inclusive: bool) {
        let mut tests = Vec::new();
        // Every set of indices needs its test: without one the pragma
        // isn't proven, so the loop goes without it.
        let mut ivdep = n.ivdep;
        if ivdep {
            for (_, idx) in &n.apart {
                match self.ranges_apart(n.var, body, idx, ts, te, inclusive) {
                    Some(t) => tests.push(t),
                    None => ivdep = false,
                }
            }
            if !ivdep {
                tests.clear();
            }
        }
        let tested = !tests.is_empty() && self.noalias != FactUse::Unproven;
        if tested {
            self.line(format!("if ({}) {{", tests.join(" && ")));
            self.indent += 1;
        }
        let forms = self.form_ptrs.len();
        if ivdep {
            self.debug_check(&tests);
            if tested && self.form_pointers {
                self.split_pointers(n);
            }
        }
        // GCC wants its ivdep pragma right before the `for`: an inclusive
        // range's header starts with the `if` that skips an empty range,
        // so that `if` opens a block of its own around the pragma.
        let guard = header.strip_prefix("if (").and_then(|_| header.find(") for (")).filter(|_| ivdep);
        if let Some(at) = guard {
            self.line(format!("{} {{", &header[..=at]));
            self.indent += 1;
            self.line("FC_IVDEP");
            self.line(&header[at + 2..]);
        } else {
            if ivdep {
                self.line("FC_IVDEP");
            }
            self.line(header);
        }
        self.block(body, true);
        self.line("}");
        if guard.is_some() {
            self.indent -= 1;
            self.line("}");
        }
        self.form_ptrs.truncate(forms);
        if tested {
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

    /// One `restrict` pointer per index form of each written array whose
    /// forms the test before this loop found apart (ADR 0124,
    /// `FASTC_FORM_POINTERS`): every pointer holds the array's data
    /// pointer, and each element the loop touches is reached through the
    /// pointer of the one form whose range holds it, so no element is
    /// reached through two of them, which is all C asks of `restrict`. C
    /// compilers then know a store through one row's pointer leaves the
    /// other rows' elements unchanged. In an outlined copy (outline.rs)
    /// they are parameters of its function, the only place GCC honours them.
    fn split_pointers(&mut self, n: &NoAlias) {
        for (a, forms) in &n.apart {
            let ct = self.element_c(*a);
            let mut keys: Vec<String> = Vec::new();
            for form in forms {
                let key = format!("{form:?}");
                if keys.contains(&key) {
                    continue;
                }
                keys.push(key.clone());
                let p = self.tmp();
                if self.outlining {
                    self.outline_extra.push((*a, p.clone()));
                } else {
                    self.line(format!("{ct} *restrict {p} = ({ct} *){}->data;", self.read_local(*a)));
                }
                self.form_ptrs.push((*a, key, p));
            }
        }
    }

    /// The `restrict` pointer through which the current copy reaches
    /// `a[index]`, if any: the pointer of the index's form where the forms
    /// are apart, else the array's.
    pub(crate) fn restrict_ptr(&self, a: LocalId, index: &HExpr) -> Option<String> {
        if self.form_ptrs.iter().any(|(x, _, _)| *x == a) {
            let key = format!("{index:?}");
            let found = self.form_ptrs.iter().rev().find(|(x, k, _)| *x == a && *k == key).map(|(_, _, p)| p.clone());
            // Every index of the array was a form the test covered.
            assert!(found.is_some(), "an index form of a split array has its pointer");
            return found;
        }
        self.restrict.iter().rev().find(|(x, _)| *x == a).map(|(_, p)| p.clone())
    }
}
