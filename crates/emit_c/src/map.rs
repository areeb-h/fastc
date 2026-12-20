//! Maps (ADR 0013). Keys are passed by address and borrowed: the map
//! retains its own copy when it inserts one. Values read from a map are
//! borrowed from it, as array elements are.

use super::*;

impl Gen<'_> {
    /// The address of a value, through a temporary: `&t4`.
    pub(crate) fn addr(&mut self, t: &Ty, v: V) -> String {
        let n = self.tmp();
        self.line(format!("{} {n} = {};", self.ctype(t), v.c));
        format!("&{n}")
    }

    /// `{k: v, …}`: keys and values in source order. `{}` is its type's
    /// shared empty map, an immortal static, like a string literal: it
    /// allocates nothing, and the first change copies it (ADR 0098).
    pub(crate) fn map_value(&mut self, ty: &Ty, entries: &[(HExpr, HExpr)]) -> V {
        let Ty::Map(kt, vt) = ty else { unreachable!() };
        let (kd, vd) = (self.desc(kt), self.desc(vt));
        if entries.is_empty() {
            let e = match self.empty_maps.get(ty) {
                Some(e) => e.clone(),
                None => {
                    let name = format!("empty_map{}", self.empty_maps.len());
                    let _ = writeln!(self.statics, "static FcMap {name} = FC_MAP_EMPTY({kd}, {vd}); /* {} */", ty.name());
                    let e = format!("(&{name})");
                    self.empty_maps.insert(ty.clone(), e.clone());
                    e
                }
            };
            // Owned, as `fc_map_new`'s map was, so it moves where it goes
            // with no retain; releasing the static does nothing.
            return self.materialize(ty, e, true);
        }
        let m = self.materialize(ty, format!("fc_map_new({kd}, {vd})"), true);
        for (k, v) in entries {
            let kv = self.expr(k);
            // The key is borrowed: held when the value may change it.
            let kv = if self.changes_state(v) { self.snapshot(kv, k) } else { kv };
            let ka = self.addr(kt, kv);
            let vv = self.expr(v);
            let o = self.take(vv, vt);
            let va = self.addr(vt, V::plain(o));
            self.line(format!("fc_map_set(&{}, {ka}, {va}, FC_LOC);", m.c));
        }
        m
    }

    pub(crate) fn map_op(&mut self, op: MapOp, args: &[HExpr], ty: &Ty) -> V {
        let m = self.expr(&args[0]).c;
        let key = match args.get(1) {
            Some(k) => {
                let v = self.expr(k);
                self.addr(&k.ty, v)
            }
            None => String::new(),
        };
        match op {
            MapOp::Get => {
                let t = self.tmp();
                self.line(format!("{} {t} = {};", self.ctype(ty), self.zero(ty)));
                let fill = self.opt_fill(ty, &t, &format!("fc_map_get({m}, {key}, &{t}.v)"));
                self.line(fill);
                if ty.needs_drop() {
                    self.pend(&t, ty);
                }
                V { c: t, owned: ty.needs_drop() }
            }
            MapOp::Contains => V::plain(format!("fc_map_contains({m}, {key})")),
            MapOp::Count => V::plain(format!("((int64_t)({m})->len)")),
            MapOp::Keys => self.materialize(ty, format!("fc_map_keys({m})"), true),
            MapOp::Values => self.materialize(ty, format!("fc_map_values({m})"), true),
            MapOp::Pairs => {
                let Ty::Array(pair) = ty else { unreachable!() };
                let d = self.desc(pair);
                self.materialize(ty, format!("fc_map_pairs({m}, {d})"), true)
            }
        }
    }

    /// `m.remove(k)` on a place: the removed value, owned, as a `V?`.
    pub(crate) fn place_remove(&mut self, place: &Place, key: &HExpr, ty: &Ty) -> V {
        let idx = self.place_indices_before(place, &[key]);
        let k = self.expr(key);
        let k = self.addr(&key.ty, k);
        let (lv, _) = self.place_walk(place, &idx);
        let t = self.tmp();
        self.line(format!("{} {t} = {};", self.ctype(ty), self.zero(ty)));
        let fill = self.opt_fill(ty, &t, &format!("fc_map_remove(&({lv}), {k}, &{t}.v)"));
        self.line(fill);
        if ty.needs_drop() {
            self.pend(&t, ty);
        }
        V { c: t, owned: ty.needs_drop() }
    }

    /// `for k in m.keys()`, `for v in m.values()`, `for (k, v) in m.pairs()`:
    /// walks the entries without building the array. The loop holds a
    /// reference to the map, so changing the variable inside copies it
    /// first and the loop sees the map as it was.
    pub(crate) fn for_entries(&mut self, var: Option<LocalId>, op: MapOp, map: &HExpr, elem: &Ty, body: &HBlock) {
        self.begin_frame();
        let v = self.expr(map);
        let o = self.take(v, &map.ty);
        let tm = self.tmp();
        self.line(format!("FcMap *{tm} = {o};"));
        self.end_frame();
        self.scopes.push(vec![(tm.clone(), map.ty.clone())]);
        let (ti, te) = (self.tmp(), self.tmp());
        self.line(format!("usize {ti} = 0;"));
        self.line(format!("for (const char *{te}; ({te} = fc_map_next({tm}, &{ti}));) {{"));
        if let Some(id) = var {
            let n = self.names[id].clone();
            let ct = self.ctype(elem);
            let key = |g: &Self, t: &Ty| format!("*({} const *)({te} + 8)", g.ctype(t));
            let value = |g: &Self, t: &Ty| format!("*({} const *)({te} + {tm}->voff)", g.ctype(t));
            let init = match (op, elem) {
                (MapOp::Keys, t) => key(self, t),
                (MapOp::Values, t) => value(self, t),
                (MapOp::Pairs, Ty::Tuple(ts)) => format!("({ct}){{ .f0 = {}, .f1 = {} }}", key(self, &ts[0]), value(self, &ts[1])),
                _ => unreachable!("only keys, values and pairs are walked"),
            };
            self.line(format!("    {ct} {n} = {init};"));
        }
        self.block(body, true);
        self.line("}");
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.scopes.pop();
    }
}
