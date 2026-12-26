//! Places: changing part of a variable (`p.x = v`, `xs[i] += 1`,
//! `p.tags.push(t)`).
//!
//! Order: index expressions and keys in source order, then the value, then
//! the walk. The walk bounds-checks each index, finds each key (panicking
//! if it's absent), and makes each array and map on the path unique
//! (copy-on-write) before stepping into it. Records are held by value, so
//! stepping into a field needs no copy. `m[k] = v` inserts: its last step
//! is the map, not a found entry.

use super::*;

impl Gen<'_> {
    /// Evaluates the place's index expressions and keys, in order, into
    /// temporaries.
    pub(crate) fn place_indices(&mut self, place: &Place) -> Vec<String> {
        self.step_indices(&place.path, &[])
    }

    /// `place_indices`, before `later` is evaluated: a key that `later`
    /// (or a later step) may change is held in a temporary of its own.
    pub(crate) fn place_indices_before(&mut self, place: &Place, later: &[&HExpr]) -> Vec<String> {
        self.step_indices(&place.path, later)
    }

    fn step_indices(&mut self, path: &[Step], later: &[&HExpr]) -> Vec<String> {
        let mut out = Vec::new();
        for (i, step) in path.iter().enumerate() {
            match step {
                Step::Index { index, .. } | Step::Key(index) => {
                    let v = self.expr(index);
                    // A counted key is borrowed: held when what follows may
                    // change the variable it was read from.
                    let follows = |g: &Self| later.iter().any(|l| g.changes_state(l))
                        || path[i + 1..].iter().any(|s| matches!(s, Step::Index { index: x, .. } | Step::Key(x) if g.changes_state(x)));
                    let v = if index.ty.needs_drop() && follows(self) { self.snapshot(v, index) } else { v };
                    let t = self.tmp();
                    self.line(format!("{} {t} = {};", self.ctype(&index.ty), v.c));
                    out.push(t);
                }
                Step::Field(_) => {}
            }
        }
        out
    }

    /// Emits the walk to the place and returns its C lvalue and type.
    pub(crate) fn place_walk(&mut self, place: &Place, indices: &[String]) -> (String, Ty) {
        self.walk_steps(place, place.path.len(), indices)
    }

    /// The walk through the first `n` steps of a place.
    fn walk_steps(&mut self, place: &Place, n: usize, indices: &[String]) -> (String, Ty) {
        let mut lv = match place.path.first() {
            Some(Step::Field(i)) if n > 0 => self.read_part(place.local, *i),
            _ => self.read_local(place.local),
        };
        let mut ty = self.local_tys[place.local].clone();
        let mut next = indices.iter();
        let mut root = true;
        for step in &place.path[..n] {
            match (step, &ty) {
                (Step::Field(i), Ty::Record(_) | Ty::Tuple(_)) => {
                    let (member, fty) = self.member(&ty, 0, *i);
                    lv = format!("({lv}).{member}");
                    ty = fty;
                }
                (Step::Index { index, from_end }, Ty::Array(et)) => {
                    let et = (**et).clone();
                    let i = next.next().expect("one temporary per index");
                    let p = self.tmp();
                    // In a range loop's copy without checks, the guard has
                    // already shown this index in bounds (see bounds.rs).
                    let proven = root && !*from_end && self.index_proven(place.local, index);
                    if proven {
                        let at = self.proven_position(&lv, i);
                        self.line(format!("usize {p} = {at};"));
                    } else {
                        self.line(format!("usize {p} = fc_idx({lv}, {i}, {from_end}, FC_LOC);"));
                    }
                    if !(root && self.unique.contains(&place.local)) {
                        self.line(format!("fc_arr_unique(&({lv}));"));
                    }
                    lv = match self.restrict_ptr(place.local, index).filter(|_| root) {
                        Some(elems) => format!("{elems}[{p}]"),
                        None => format!("(({} *)({lv})->data)[{p}]", self.ctype(&et)),
                    };
                    ty = et;
                }
                (Step::Index { from_end, .. }, Ty::Block(et)) => {
                    let et = (**et).clone();
                    let i = next.next().expect("one temporary per index");
                    lv = format!("(({} *)({lv}).ptr)[fc_block_idx({lv}, {i}, {from_end}, FC_LOC)]", self.ctype(&et));
                    ty = et;
                }
                (Step::Key(_), Ty::Map(_, vt)) => {
                    let vt = (**vt).clone();
                    let k = next.next().expect("one temporary per key");
                    let p = self.tmp();
                    let ct = self.ctype(&vt);
                    self.line(format!("{ct} *{p} = fc_map_at(&({lv}), &{k}, FC_LOC);"));
                    lv = format!("(*{p})");
                    ty = vt;
                }
                _ => unreachable!("checker builds paths that match their types"),
            }
            root = false;
        }
        (lv, ty)
    }

    /// `m[k] = v` handing the map the key's count when the key is a
    /// temporary or a moved local (ADR 0067, O3). The key stays in the
    /// statement's frame until the map has it, so a failure before then
    /// releases it; a borrowed key goes to `fc_map_set` as before. Same
    /// order as `place_set`: indices, the key, the value, the walk.
    fn map_set_owned_key(&mut self, place: &Place, key: &HExpr, value: &HExpr) {
        let n = place.path.len() - 1;
        let mut idx = self.step_indices(&place.path[..n], &[key, value]);
        let kv = self.expr(key);
        let kv = if self.changes_state(value) { self.snapshot(kv, key) } else { kv };
        let owned = if kv.owned {
            Some(kv.c.clone())
        } else if let Some(id) = self.pending_moves.remove(&kv.c) {
            let k = self.tmp();
            let moved = self.move_local(id, &key.ty);
            self.line(format!("{} {k} = {moved};", self.ctype(&key.ty)));
            self.frames.last_mut().expect("the statement's frame").push((k.clone(), key.ty.clone()));
            Some(k)
        } else {
            None
        };
        let k = self.tmp();
        self.line(format!("{} {k} = {};", self.ctype(&key.ty), owned.as_deref().unwrap_or(&kv.c)));
        idx.push(k.clone());
        let v = self.expr(value);
        let o = self.take(v, &value.ty);
        let t = self.tmp();
        self.line(format!("{} {t} = {o};", self.ctype(&value.ty)));
        if self.is_secret(&value.ty) {
            self.pend(&t, &Ty::Error);
        }
        let (m, _) = self.walk_steps(place, n, &idx);
        match owned {
            Some(held) => {
                self.line(format!("fc_map_set_owned_key(&({m}), &{k}, &{t}, FC_LOC);"));
                for frame in self.frames.iter_mut().rev() {
                    if let Some(i) = frame.iter().position(|(c, _)| *c == held) {
                        frame.remove(i);
                        break;
                    }
                }
            }
            None => self.line(format!("fc_map_set(&({m}), &{k}, &{t}, FC_LOC);")),
        }
        self.end_frame();
    }

    pub(crate) fn place_set(&mut self, place: &Place, value: &HExpr) {
        if self.try_map_accumulate(place, value) {
            return;
        }
        self.begin_frame();
        if let Some(Step::Key(key)) = place.path.last() {
            if self.ownership_move != FactUse::Off && key.ty.needs_drop() {
                return self.map_set_owned_key(place, key, value);
            }
        }
        let idx = self.place_indices_before(place, &[value]);
        let v = self.expr(value);
        let o = self.take(v, &value.ty);
        let t = self.tmp();
        self.line(format!("{} {t} = {o};", self.ctype(&value.ty)));
        if self.is_secret(&value.ty) {
            self.pend(&t, &Ty::Error);
        }
        if let Some(Step::Key(_)) = place.path.last() {
            let (m, _) = self.walk_steps(place, place.path.len() - 1, &idx);
            let k = idx.last().expect("the key's temporary");
            self.line(format!("fc_map_set(&({m}), &{k}, &{t}, FC_LOC);"));
            self.end_frame();
            return;
        }
        if let [Step::Field(i)] = place.path[..] {
            // A new value for a field that was moved: it may be read again.
            let flag = self.moved_parts.contains(&(place.local, i)).then(|| self.part_flag(place.local, i));
            self.clear_flags(flag.into_iter().collect());
        }
        let (lv, _) = self.place_walk(place, &idx);
        if value.ty.needs_drop() {
            let r = self.release(&value.ty, &lv);
            self.line(r);
        }
        self.line(format!("{lv} = {t};"));
        self.end_frame();
    }

    /// Fuse only identical local map/key reads with literal int operands.
    fn try_map_accumulate(&mut self, place: &Place, value: &HExpr) -> bool {
        let [Step::Key(key)] = place.path.as_slice() else { return false };
        let HExprKind::Local(k) = &key.kind else { return false };
        if value.ty != Ty::Int {
            return false;
        }
        let HExprKind::Arith(Arith::IntAdd, lhs, rhs) = &value.kind else { return false };
        let HExprKind::Int(_) = &rhs.kind else { return false };
        let HExprKind::Catch { value: get, bind: None, handler } = &lhs.kind else { return false };
        let HHandler::Value(fallback) = handler.as_ref() else { return false };
        let HExprKind::Int(_) = &fallback.kind else { return false };
        let HExprKind::Builtin(Builtin::Map(MapOp::Get), args) = &get.kind else { return false };
        let [map, read_key] = args.as_slice() else { return false };
        if !matches!(&map.kind, HExprKind::Local(id) if *id == place.local)
            || !matches!(&read_key.kind, HExprKind::Local(id) if id == k)
        {
            return false;
        }
        let m = self.read_local(place.local);
        let key = self.read_local(*k);
        let fallback = self.expr(fallback).c;
        let delta = self.expr(rhs).c;
        self.line(format!("fc_map_accumulate_int(&{m}, &{key}, {fallback}, {delta}, FC_LOC);"));
        true
    }

    /// `place op= value` is `place = place op value` (ADR 0133): the old
    /// value is read first, so a missing key or an index out of bounds
    /// panics before `value` runs.
    pub(crate) fn place_compound(&mut self, place: &Place, op: Arith, value: &HExpr) {
        self.begin_frame();
        let idx = self.place_indices_before(place, &[value]);
        if self.changes_state(value) {
            return self.place_compound_again(place, op, value, &idx);
        }
        // `value` changes no variable, so the place stays where it is.
        let (mut lv, slot) = self.place_walk(place, &idx);
        if matches!(self.local_tys[place.local], Ty::Block(_)) {
            // A block's index is checked where its element is named: now.
            let p = self.tmp();
            self.line(format!("{} *{p} = &{lv};", self.ctype(&slot)));
            lv = format!("(*{p})");
        }
        let v = self.expr(value);
        let t = self.tmp();
        self.line(format!("{} {t} = {};", self.ctype(&value.ty), v.c));
        // An element counter's addition, proven not to overflow (incr.rs).
        let e = match self.proven_ops.contains(&(value as *const HExpr as usize)) {
            true if op == Arith::IntAdd && slot == Ty::Int => {
                self.proven_helpers();
                format!("FC_PROVEN_OP(add, {lv}, {t}, FC_LOC)")
            }
            _ => arith(op, &slot, &value.ty, &lv, &t),
        };
        self.line(format!("{lv} = {e};"));
        self.end_frame();
    }

    /// `place_compound` when `value` may change the variable: the old value
    /// is held while it runs, then the place is found again and set as `=`
    /// sets it, adding a map's key again if it was removed.
    fn place_compound_again(&mut self, place: &Place, op: Arith, value: &HExpr, idx: &[String]) {
        let (lv, slot) = self.place_walk(place, idx);
        let ct = self.ctype(&slot);
        let old = self.tmp();
        self.line(format!("{ct} {old} = {lv};"));
        let v = self.expr(value);
        let t = self.tmp();
        self.line(format!("{ct} {t} = {};", arith(op, &slot, &value.ty, &old, &v.c)));
        if let Some(Step::Key(_)) = place.path.last() {
            let (m, _) = self.walk_steps(place, place.path.len() - 1, idx);
            let k = idx.last().expect("the key's temporary");
            self.line(format!("fc_map_set(&({m}), &{k}, &{t}, FC_LOC);"));
        } else {
            let (lv, _) = self.place_walk(place, idx);
            self.line(format!("{lv} = {t};"));
        }
        self.end_frame();
    }

    pub(crate) fn place_push(&mut self, place: &Place, x: &HExpr) -> V {
        if self.into == Some(writer::Writer::Accumulate(place.local)) && place.path.is_empty() {
            // The string an `__into` version writes is its caller's buffer.
            self.fmt_into(writer::OUT, x, None, true);
            return V::plain("/* nothing */");
        }
        let idx = self.place_indices_before(place, &[x]);
        let v = self.expr(x);
        if self.place_ty(place) == Ty::Str {
            // A string copies the text it's given, so `x` stays borrowed.
            let (lv, _) = self.place_walk(place, &idx);
            self.line(format!("fc_str_push(&({lv}), {});", v.c));
            return V::plain("/* nothing */");
        }
        let o = self.take(v, &x.ty);
        let (lv, _) = self.place_walk(place, &idx);
        let ct = if place.path.is_empty() { self.narrow_type(place.local).map(|(ct, _)| ct.to_owned()) } else { None };
        self.line(format!("FC_ARR_PUSH(&({lv}), {}, {o});", ct.unwrap_or_else(|| self.ctype(&x.ty))));
        V::plain("/* nothing */")
    }

    /// `xs.append(ys)`: ys stays borrowed, as the runtime retains what it
    /// copies.
    pub(crate) fn place_append(&mut self, place: &Place, xs: &HExpr) -> V {
        let idx = self.place_indices_before(place, &[xs]);
        let v = self.expr(xs);
        let (lv, _) = self.place_walk(place, &idx);
        self.line(format!("fc_arr_append(&({lv}), {});", v.c));
        V::plain("/* nothing */")
    }

    /// The type of the value a place names, without emitting anything.
    fn place_ty(&self, place: &Place) -> Ty {
        let mut ty = self.local_tys[place.local].clone();
        for step in &place.path {
            ty = match (step, &ty) {
                (Step::Field(i), Ty::Record(_) | Ty::Tuple(_)) => self.member(&ty, 0, *i).1,
                (Step::Index { .. }, Ty::Array(et)) => (**et).clone(),
                (Step::Key(_), Ty::Map(_, vt)) => (**vt).clone(),
                _ => unreachable!("checker builds paths that match their types"),
            };
        }
        ty
    }

    pub(crate) fn place_truncate(&mut self, place: &Place, n: &HExpr) -> V {
        let idx = self.place_indices_before(place, &[n]);
        let v = self.expr(n);
        let (lv, _) = self.place_walk(place, &idx);
        self.line(format!("fc_arr_truncate(&({lv}), {}, FC_LOC);", v.c));
        V::plain("/* nothing */")
    }

    /// `xs.sort()` or `xs.sort(lo..hi)` (ADR 0110): the range checked once,
    /// the array made unshared, then its elements sorted where they are.
    pub(crate) fn place_sort(&mut self, place: &Place, range: Option<&[HExpr; 2]>) -> V {
        let later: Vec<&HExpr> = range.iter().flat_map(|r| r.iter()).collect();
        let idx = self.place_indices_before(place, &later);
        let (lo, hi) = match range {
            Some([lo, hi]) => (self.expr(lo).c, self.expr(hi).c),
            None => ("0".to_string(), "0".to_string()),
        };
        let (lv, ty) = self.place_walk(place, &idx);
        let Ty::Array(elem) = &ty else { unreachable!("sort on an array") };
        let sort = self.sort_fn(elem);
        let (p, n) = (self.tmp(), self.tmp());
        self.line(format!("size_t {n};"));
        let whole = if range.is_none() { "true" } else { "false" };
        self.line(format!("void *{p} = fc_arr_sort_span(&({lv}), {lo}, {hi}, {whole}, &{n}, FC_LOC);"));
        self.line(format!("if ({p}) {sort}({p}, {n}, FC_LOC);"));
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

impl Gen<'_> {
    /// `for x in b` over a block (ADR 0067 O6): its elements in place. The
    /// block has one owner, so nothing else can free or replace it while
    /// the loop runs; each element is read when the loop reaches it.
    pub(crate) fn for_block(&mut self, var: Option<LocalId>, arr: &HExpr, body: &HBlock) {
        let Ty::Block(elem) = &arr.ty else { unreachable!("a block") };
        self.begin_frame();
        let a = self.expr(arr);
        let tb = self.tmp();
        self.line(format!("FcBlock {tb} = {};", a.c));
        self.end_frame();
        let ti = self.tmp();
        self.line(format!("for (size_t {ti} = 0; {ti} < {tb}.len; {ti}++) {{"));
        if let Some(id) = var {
            let n = self.names[id].clone();
            let ct = self.ctype(elem);
            self.line(format!("    {ct} {n} = (({ct} *){tb}.ptr)[{ti}];"));
        }
        self.block(body, true);
        self.line("}");
    }
}
