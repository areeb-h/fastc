//! Places: changing part of a variable (`p.x = v`, `xs[i] += 1`,
//! `p.tags.push(t)`).
//!
//! Order: index expressions in source order, then the value, then the walk.
//! The walk bounds-checks each index and makes each array on the path
//! unique (copy-on-write) before stepping into it. Records are held by
//! value, so stepping into a field needs no copy.

use super::*;

impl Gen<'_> {
    /// Evaluates the place's index expressions, in order, into temporaries.
    pub(crate) fn place_indices(&mut self, place: &Place) -> Vec<String> {
        let mut out = Vec::new();
        for step in &place.path {
            if let Step::Index { index, .. } = step {
                let v = self.expr(index);
                let t = self.tmp();
                self.line(format!("int64_t {t} = {};", v.c));
                out.push(t);
            }
        }
        out
    }

    /// Emits the walk to the place and returns its C lvalue and type.
    pub(crate) fn place_walk(&mut self, place: &Place, indices: &[String]) -> (String, Ty) {
        let mut lv = self.names[place.local].clone();
        let mut ty = self.local_tys[place.local].clone();
        let mut next = indices.iter();
        let mut root = true;
        for step in &place.path {
            match (step, &ty) {
                (Step::Field(i), Ty::Record(_) | Ty::Tuple(_)) => {
                    let (member, fty) = self.member(&ty, 0, *i);
                    lv = format!("({lv}).{member}");
                    ty = fty;
                }
                (Step::Index { from_end, .. }, Ty::Array(et)) => {
                    let et = (**et).clone();
                    let i = next.next().expect("one temporary per index");
                    let p = self.tmp();
                    self.line(format!("usize {p} = fc_idx({lv}, {i}, {from_end}, FC_LOC);"));
                    if !(root && self.unique.contains(&place.local)) {
                        self.line(format!("fc_arr_unique(&({lv}));"));
                    }
                    lv = format!("(({} *)({lv})->data)[{p}]", self.ctype(&et));
                    ty = et;
                }
                _ => unreachable!("checker builds paths that match their types"),
            }
            root = false;
        }
        (lv, ty)
    }

    pub(crate) fn place_set(&mut self, place: &Place, value: &HExpr) {
        self.begin_frame();
        let idx = self.place_indices(place);
        let v = self.expr(value);
        let o = self.take(v, &value.ty);
        let t = self.tmp();
        self.line(format!("{} {t} = {o};", self.ctype(&value.ty)));
        let (lv, _) = self.place_walk(place, &idx);
        if value.ty.needs_drop() {
            let r = self.release(&value.ty, &lv);
            self.line(r);
        }
        self.line(format!("{lv} = {t};"));
        self.end_frame();
    }

    pub(crate) fn place_compound(&mut self, place: &Place, op: Arith, value: &HExpr) {
        self.begin_frame();
        let idx = self.place_indices(place);
        let v = self.expr(value);
        let t = self.tmp();
        self.line(format!("{} {t} = {};", self.ctype(&value.ty), v.c));
        let (lv, slot) = self.place_walk(place, &idx);
        let e = arith(op, &slot, &value.ty, &lv, &t);
        self.line(format!("{lv} = {e};"));
        self.end_frame();
    }

    pub(crate) fn place_push(&mut self, place: &Place, x: &HExpr) -> V {
        let idx = self.place_indices(place);
        let v = self.expr(x);
        let o = self.take(v, &x.ty);
        let (lv, _) = self.place_walk(place, &idx);
        self.line(format!("FC_ARR_PUSH(&({lv}), {}, {o});", self.ctype(&x.ty)));
        V::plain("/* nothing */")
    }

    pub(crate) fn place_pop(&mut self, place: &Place, ty: &Ty) -> V {
        let idx = self.place_indices(place);
        let (lv, _) = self.place_walk(place, &idx);
        let t = self.tmp();
        self.line(format!("{} {t} = {};", self.ctype(ty), self.zero(ty)));
        self.line(format!("fc_arr_pop(&({lv}), &{t}, FC_LOC);"));
        if ty.needs_drop() {
            self.pend(&t, ty);
        }
        V { c: t, owned: ty.needs_drop() }
    }
}
