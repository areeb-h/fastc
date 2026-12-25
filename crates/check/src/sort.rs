//! `xs.sort()` and `xs.sort(a..b)` (ADR 0110): an array place's elements,
//! or a range of them, sorted in place by `<`.

use super::*;

impl Checker<'_> {
    /// None when the receiver isn't an array place, or a function named
    /// `sort` takes it: a program's own `sort` is called, as UFCS calls it.
    pub(crate) fn array_sort(&mut self, cx: &mut FnCx, recv: &Expr, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        let err = (HExprKind::Int(0), Ty::Error);
        let Some((place, ty)) = self.place(cx, recv) else {
            for a in args {
                self.expr(cx, a, None);
            }
            return Some(err);
        };
        let Ty::Array(elem) = &ty else { return None };
        let takes = |c: &Self, i: usize| c.sigs[i].params.first().is_some_and(|(_, t)| generic::unify(t, &ty, &mut vec![None; c.sigs[i].generics.len()]));
        let visible = self.fn_index.get("sort").map(|&i| self.members(i)).unwrap_or_default().into_iter().any(|i| takes(self, i));
        let owned = self.owning_modules(&ty).iter().filter_map(|m| m.get("sort").copied()).flat_map(|i| self.members(i)).any(|i| takes(self, i));
        if visible || owned {
            return None;
        }
        // Named once here, so a refusal below isn't also reported as an
        // unused variable.
        cx.locals[place.local].used = true;
        if !elem.ordered_in(&self.types) {
            self.err(recv.span, format!("`.sort()` orders elements with `<`, and {} can't be compared that way", elem.name()),
                "ints, floats, decimals, strs and tuples of them can; for others, sort a copy by a key: `xs = xs.sort_by(x => key)`");
            for a in args {
                self.expr(cx, a, None);
            }
            return Some(err);
        }
        let range = match args {
            [] => None,
            [Expr { kind: ExprKind::Range { start, end, inclusive: false }, .. }] => {
                let lo = self.expr(cx, start, Some(&Ty::Int));
                let lo = self.fit(lo, &Ty::Int, start.span, || "the start of the range to sort".into());
                let hi = self.expr(cx, end, Some(&Ty::Int));
                let hi = self.fit(hi, &Ty::Int, end.span, || "the end of the range to sort".into());
                Some(Box::new([lo, hi]))
            }
            [Expr { kind: ExprKind::Range { inclusive: true, .. }, span: rspan }] => {
                self.err(*rspan, "`.sort()` takes a range that leaves out its end", "write `xs.sort(a..b)`, which sorts the elements at a up to b - 1");
                return Some(err);
            }
            _ => {
                self.err(span, "`.sort()` takes nothing, or the range of elements to sort", "like `xs.sort()`, or `xs.sort(2..5)` for the elements at 2, 3 and 4");
                for a in args {
                    self.expr(cx, a, None);
                }
                return Some(err);
            }
        };
        if !self.changeable(cx, place.local, recv.span, "sort") {
            return Some(err);
        }
        Some((HExprKind::Sort(place, range), Ty::Unit))
    }
}
