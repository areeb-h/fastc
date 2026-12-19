//! A range loop's copy without checks as a function of its own (ADR 0120,
//! `FASTC_LOOP_OUTLINE`).
//!
//! GCC honours `restrict` only on function parameters: the block-scope
//! `restrict` pointers noalias.rs declares are ignored, so rows of one
//! matrix are reloaded after each store, a loop nest isn't unrolled and
//! jammed, and in a large function the loop competes for registers with
//! everything around it. When a copy gets `restrict` pointers (noalias.rs)
//! and its body is made of the simple statements below, the copy is emitted
//! as a `static` function, never inlined, whose parameters are those
//! pointers, and the call takes its place.
//!
//! The function is the same C text the copy would have been, so its
//! meaning is unchanged as long as every name the text uses is a
//! parameter or declared in it:
//! - each array the loop names (int, float, bool or fixed-width elements,
//!   noalias.rs) is passed as its header, for counts and debug checks, and
//!   each one with a pointer also as `T *restrict`, the pointer noalias.rs
//!   would have declared, initialised by the call with the same value;
//! - each scalar local (int, fixed-width, float, bool) declared before the
//!   loop is passed by value if the loop doesn't assign it, otherwise by
//!   address: the function copies it into a local of the same name on
//!   entry and back on return (a panic ends the program, so a copy not
//!   written back is never seen); a `mut` parameter is passed as the
//!   pointer it already is;
//! - the loop's bounds are passed as the temporaries the loop header names.
//!
//! Anything else in the body (a call, a string, a record, a `return`, a
//! `match`, an `if let`, a `while`, a loop over an array, a region) leaves
//! the copy inline. A name the function doesn't declare would fail to
//! compile rather than mean something else: C names of locals end in their
//! number and temporaries are `tN`, which no file-scope name uses.
//!
//! The `restrict` promise is noalias.rs's, proven by the same test before
//! the call (and re-tested by debug builds at the call); every access the
//! function makes to a written array goes through its pointer.

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

fn scalar(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool)
}

/// What the function of an outlined copy takes.
pub(crate) struct Outline {
    /// Locals passed in, in order: each with whether the loop assigns it.
    params: Vec<(LocalId, bool)>,
}

/// The C text being redirected into a function, and where to go back.
pub(crate) struct Redirect {
    out: String,
    indent: usize,
}

impl Gen<'_> {
    /// The plan for emitting the copy without checks of the loop over
    /// `var` as a function, or nothing.
    pub(crate) fn outline_plan(&self, var: Option<LocalId>, body: &HBlock, n: &noalias::NoAlias, nest: bool) -> Option<Outline> {
        // A single array's pointer separates nothing; measured, such an
        // innermost copy ran slower as a function (tql2's column rotation),
        // while a nest's copy gains its own registers either way.
        if !self.loop_outline || self.in_resumable || self.frame_mode || !self.restrict.is_empty() || !(nest || n.separates(self.form_pointers)) {
            return None;
        }
        let mut ok = true;
        let mut declared: Vec<LocalId> = var.into_iter().collect();
        let mut used: Vec<LocalId> = Vec::new();
        let mut assigned: Vec<LocalId> = Vec::new();
        walk_block(body, &mut |node| match node {
            Node::Stmt(s) => match &s.kind {
                HStmtKind::Let { local, .. } => declared.push(*local),
                HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. } => {
                    assigned.push(*local);
                    used.push(*local);
                }
                HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } => {
                    ok &= matches!(place.path.as_slice(), [Step::Index { .. }]);
                    used.push(place.local);
                }
                HStmtKind::ForRange { var, .. } => declared.extend(*var),
                HStmtKind::Expr(_) | HStmtKind::If { .. } | HStmtKind::Seq(_) | HStmtKind::Break | HStmtKind::Continue => {}
                _ => ok = false,
            },
            Node::Expr(e) => match &e.kind {
                HExprKind::Local(id) => used.push(*id),
                HExprKind::Int(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::IntNeg(_) | HExprKind::FloatNeg(_)
                | HExprKind::BitNot(_) | HExprKind::Not(_) | HExprKind::Arith(..) | HExprKind::Cmp(..) | HExprKind::And(..)
                | HExprKind::Or(..) | HExprKind::IfElse(..) => {}
                HExprKind::Index { arr, .. } => ok &= matches!(arr.kind, HExprKind::Local(_)),
                HExprKind::Builtin(b, _) => ok &= scalar(&e.ty) && matches!(b,
                    Builtin::ArrCount | Builtin::IntToFloat | Builtin::FloatToInt | Builtin::IntAbs | Builtin::FloatAbs
                    | Builtin::Sqrt | Builtin::Trunc | Builtin::Ceil | Builtin::Floor | Builtin::Round | Builtin::IntTo
                    | Builtin::IntWrap | Builtin::Wrapping(_) | Builtin::Min | Builtin::Max),
                _ => ok = false,
            },
        });
        if !ok {
            return None;
        }
        used.sort_unstable();
        used.dedup();
        let mut params = Vec::new();
        for id in used {
            if declared.contains(&id) {
                continue;
            }
            let fits = match &self.local_tys[id] {
                t if scalar(t) => true,
                Ty::Array(et) => scalar(et) && n.names(id),
                _ => false,
            };
            let whole_array = assigned.contains(&id) && !scalar(&self.local_tys[id]);
            if !fits || whole_array || self.moved.contains(&id) || pointer_name(&self.names[id]).is_none() {
                return None;
            }
            params.push((id, assigned.contains(&id)));
        }
        Some(Outline { params })
    }

    /// Starts sending C text to the function's body.
    pub(crate) fn outline_begin(&mut self) -> Redirect {
        let r = Redirect { out: std::mem::take(&mut self.out), indent: self.indent };
        self.indent = 1;
        self.outlining = true;
        r
    }

    /// Ends the function's body: writes the function to the statics and
    /// its call where the copy would have been. `pointers` are the
    /// `restrict` pointers noalias.rs named, `bounds` the temporaries the
    /// loop header reads.
    pub(crate) fn outline_end(&mut self, plan: &Outline, r: Redirect, pointers: &[(LocalId, String)], bounds: &[&str]) {
        let text = std::mem::replace(&mut self.out, r.out);
        self.indent = r.indent;
        self.outlining = false;
        let extra = std::mem::take(&mut self.outline_extra);
        let (mut decls, mut args, mut enter, mut leave) = (Vec::new(), Vec::new(), String::new(), String::new());
        for &(id, assigned) in &plan.params {
            let ct = self.ctype(&self.local_tys[id]);
            let (ident, by_ref) = pointer_name(&self.names[id]).expect("outline_plan checked the name");
            if by_ref {
                decls.push(format!("{ct} *{ident}"));
                args.push(ident.to_owned());
            } else if assigned && scalar(&self.local_tys[id]) {
                decls.push(format!("{ct} *{ident}_io"));
                args.push(format!("&{ident}"));
                let _ = writeln!(enter, "    {ct} {ident} = *{ident}_io;");
                let _ = writeln!(leave, "    *{ident}_io = {ident};");
            } else {
                decls.push(format!("{ct} {ident}"));
                args.push(ident.to_owned());
            }
            // An array header may serve only debug builds' checks.
            let _ = writeln!(enter, "    (void){ident};");
        }
        for (a, p) in pointers.iter().chain(&extra) {
            let ct = self.element_c(*a);
            decls.push(format!("{ct} *restrict {p}"));
            args.push(format!("({ct} *){}->data", self.read_local(*a)));
        }
        for b in bounds {
            decls.push(format!("int64_t {b}"));
            args.push((*b).to_owned());
        }
        self.outlined += 1;
        let name = format!("fc_loop_{}", self.outlined);
        let _ = write!(self.statics, "FC_OUTLINED void {name}({}) {{\n{enter}{text}{leave}}}\n", decls.join(", "));
        self.line(format!("{name}({});", args.join(", ")));
    }
}

/// A local's C identifier, and whether the name is a dereferenced pointer
/// (`(*x)`, a `mut` parameter): nothing for any other shape.
fn pointer_name(c: &str) -> Option<(&str, bool)> {
    let (ident, by_ref) = match c.strip_prefix("(*").and_then(|s| s.strip_suffix(')')) {
        Some(inner) => (inner, true),
        None => (c, false),
    };
    let simple = !ident.is_empty() && ident.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !ident.as_bytes()[0].is_ascii_digit();
    simple.then_some((ident, by_ref))
}
