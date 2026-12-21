//! The elements of an array literal with no expected type, typed together:
//! an empty `[]` in one element takes its type from another element, the
//! first that says it, as in `[([], 0), ([1, 2], 2)]`. A test's case rows
//! are typed the same way.

use super::*;

/// Where an empty `[]` sits in the elements' type.
#[derive(Clone, Copy)]
enum Step {
    Element,
    Field(usize),
}

/// An empty `[]`, and where its element type sits in the elements' type.
struct Hole {
    span: Span,
    path: Vec<Step>,
}

impl Checker<'_> {
    /// The elements and their one type, refusing each empty `[]` no other
    /// element gives a type.
    pub(crate) fn array_rows(&mut self, cx: &mut FnCx, items: &[Expr]) -> (Vec<HExpr>, Ty) {
        let mut holes = Vec::new();
        let (out, elem) = self.rows(cx, items, &mut holes, &[]);
        let array = Ty::Array(Box::new(elem));
        for h in holes {
            if at(&array, &h.path) == Some(&Ty::Error) {
                self.err(h.span, "can't tell the element type of `[]`", "give it a type in another element, like `[([1], 1), ([], 0)]`");
            }
        }
        let Ty::Array(elem) = array else { unreachable!() };
        (out, *elem)
    }

    /// Each element is checked against the elements' type once it is
    /// complete; until then elements are checked on their own, an empty
    /// `[]` standing for an array of a type still to be said.
    fn rows(&mut self, cx: &mut FnCx, items: &[Expr], holes: &mut Vec<Hole>, path: &[Step]) -> (Vec<HExpr>, Ty) {
        let inner = [path, &[Step::Element]].concat();
        let mut elem = Ty::Error;
        let mut out = Vec::new();
        let mut alone = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if !open(&elem) {
                let v = self.expr(cx, it, Some(&elem));
                out.push(self.fit(v, &elem, it.span, || "all elements of an array have one type".into()));
                continue;
            }
            let v = self.loose(cx, it, holes, &inner);
            if i == 0 && v.ty == Ty::Unit {
                self.err(it.span, "this returns nothing, so it can't be an array element", "");
            }
            elem = if i == 0 { v.ty.clone() } else { merge(elem, &v.ty) };
            alone.push(out.len());
            out.push(v);
        }
        for i in alone {
            let v = settle(std::mem::replace(&mut out[i], HExpr { kind: HExprKind::Int(0), ty: Ty::Error }), &elem);
            out[i] = self.fit(v, &elem, items[i].span, || "all elements of an array have one type".into());
        }
        (out, elem)
    }

    /// An element checked on its own, looking inside tuples and arrays for
    /// empty `[]`s.
    fn loose(&mut self, cx: &mut FnCx, e: &Expr, holes: &mut Vec<Hole>, path: &[Step]) -> HExpr {
        match &e.kind {
            ExprKind::Array(items) if items.is_empty() => {
                holes.push(Hole { span: e.span, path: [path, &[Step::Element]].concat() });
                HExpr { kind: HExprKind::Array(Vec::new()), ty: Ty::Array(Box::new(Ty::Error)) }
            }
            ExprKind::Array(items) => {
                let (out, elem) = self.rows(cx, items, holes, path);
                HExpr { kind: HExprKind::Array(out), ty: Ty::Array(Box::new(elem)) }
            }
            ExprKind::Tuple(items) if items.iter().any(empty_inside) => {
                let mut out = Vec::new();
                for (i, it) in items.iter().enumerate() {
                    let v = self.loose(cx, it, holes, &[path, &[Step::Field(i)]].concat());
                    if v.ty == Ty::Unit {
                        self.err(it.span, "this returns nothing, so it can't be part of a tuple", "");
                    }
                    out.push(v);
                }
                if crate::types::tuple_too_large(out.iter().map(|v| &v.ty)) {
                    return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
                }
                let ty = Ty::Tuple(out.iter().map(|v| v.ty.clone()).collect());
                HExpr { kind: HExprKind::Tuple(out), ty }
            }
            _ => self.expr(cx, e, None),
        }
    }
}

/// Whether an empty `[]` is written in `e`, through tuples and arrays.
fn empty_inside(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Array(items) => items.is_empty() || items.iter().any(empty_inside),
        ExprKind::Tuple(items) => items.iter().any(empty_inside),
        _ => false,
    }
}

/// Whether part of `t` is still to be said.
fn open(t: &Ty) -> bool {
    match t {
        Ty::Error => true,
        Ty::Array(e) => open(e),
        Ty::Tuple(ts) => ts.iter().any(open),
        _ => false,
    }
}

/// `known`, with what it leaves open taken from `more`.
fn merge(known: Ty, more: &Ty) -> Ty {
    match (known, more) {
        (Ty::Error, t) => t.clone(),
        (Ty::Array(a), Ty::Array(b)) => Ty::Array(Box::new(merge(*a, b))),
        (Ty::Tuple(a), Ty::Tuple(b)) if a.len() == b.len() => Ty::Tuple(a.into_iter().zip(b).map(|(x, y)| merge(x, y)).collect()),
        (t, _) => t,
    }
}

/// The type at `path` in `t`.
fn at<'t>(t: &'t Ty, path: &[Step]) -> Option<&'t Ty> {
    match (path.first(), t) {
        (None, _) => Some(t),
        (Some(Step::Element), Ty::Array(e)) => at(e, &path[1..]),
        (Some(Step::Field(i)), Ty::Tuple(ts)) => at(ts.get(*i)?, &path[1..]),
        _ => None,
    }
}

/// `v` with the types its empty `[]`s left open taken from `ty`.
fn settle(v: HExpr, ty: &Ty) -> HExpr {
    if !open(&v.ty) {
        return v;
    }
    match (v.kind, ty) {
        (HExprKind::Array(items), Ty::Array(e)) => {
            HExpr { kind: HExprKind::Array(items.into_iter().map(|x| settle(x, e)).collect()), ty: ty.clone() }
        }
        (HExprKind::Tuple(items), Ty::Tuple(ts)) if items.len() == ts.len() => {
            HExpr { kind: HExprKind::Tuple(items.into_iter().zip(ts).map(|(x, t)| settle(x, t)).collect()), ty: ty.clone() }
        }
        (kind, _) => HExpr { kind, ty: v.ty },
    }
}
