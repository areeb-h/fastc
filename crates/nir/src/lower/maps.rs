//! Maps ([`NTy::Map`]): literals, reads, stores and the map builtins,
//! each as the C backend writes it (`fastc_emit_c`'s `map.rs` and
//! `place.rs`), with the canonical profile's borrowed keys.

use super::*;
use fastc_check::hir::MapOp;

impl Lower<'_> {
    /// A key, evaluated: a scalar, or a string borrowed for the operation
    /// (a temporary is released after it, by [`Self::done`]).
    fn key(&mut self, k: &HExpr) -> R<(Reg, Option<ArrVal>)> {
        if self.is_ref(&k.ty) {
            let v = self.arr_expr(k)?;
            Ok((v.reg, Some(v)))
        } else {
            Ok((self.expr(k)?, None))
        }
    }

    fn key_done(&mut self, k: Option<ArrVal>) {
        if let Some(v) = k {
            self.done(v);
        }
    }

    /// `{}`, the type's shared empty map, or `{k: v, …}`: a new map, then
    /// each key and value in source order, set.
    pub(super) fn map_value(&mut self, entries: &[(HExpr, HExpr)], t: NTy) -> R<Reg> {
        if entries.is_empty() {
            return Ok(self.def(t, Op::MapEmpty));
        }
        let m = self.def(t, Op::MapNew);
        for (k, v) in entries {
            let (kr, held) = self.key(k)?;
            let vr = self.elem(v)?;
            self.emit(None, Op::MapSet(m, kr, vr));
            self.key_done(held);
        }
        Ok(m)
    }

    /// `m[k]` as a value: panics if `k` is absent.
    pub(super) fn key_read(&mut self, map: &HExpr, key: &HExpr, t: NTy) -> R<Reg> {
        let m = self.arr_expr(map)?;
        let (k, held) = self.key(key)?;
        let r = self.def(t, Op::MapKey(m.reg, k));
        self.key_done(held);
        self.done(m);
        Ok(r)
    }

    /// `m.get(k)`, `k in m`, `m.count()`, `m.keys()`, `m.values()` and
    /// `m.pairs()`.
    pub(super) fn map_builtin(&mut self, op: MapOp, args: &[HExpr], t: NTy) -> R<Reg> {
        let (m, rest) = args.split_first().ok_or_else(|| Unsupported("a map builtin without its map".into()))?;
        let mv = self.arr_expr(m)?;
        let r = match (op, rest) {
            (MapOp::Get | MapOp::Contains, [k]) => {
                let (kr, held) = self.key(k)?;
                let r = self.def(t, if op == MapOp::Get { Op::MapGet(mv.reg, kr) } else { Op::MapHas(mv.reg, kr) });
                self.key_done(held);
                r
            }
            (MapOp::Count, []) => self.def(t, Op::MapLen(mv.reg)),
            (MapOp::Keys | MapOp::Values, []) => self.def(t, Op::MapList(mv.reg, op == MapOp::Values)),
            (MapOp::Pairs, []) => self.def(t, Op::MapPairs(mv.reg)),
            _ => return no(format!("the map builtin {op:?}")),
        };
        self.done(mv);
        Ok(r)
    }

    /// The optional `m.get(k)` or `m.remove(k)` gives, for `catch` (or a
    /// remove whose value is dropped), and its value type. A string value
    /// would be owned by the optional, which NIR doesn't model.
    pub(super) fn map_optional(&mut self, e: &HExpr) -> R<(Reg, NTy)> {
        let Ty::Opt(inner) = &e.ty else { return no("a map optional of a non-optional type") };
        let Some(v) = nir_ty(self.prog, inner).and_then(Scalar::of) else { return no(format!("an optional {inner:?}")) };
        if v == Scalar::Str {
            return no("an optional string from a map");
        }
        let t = NTy::Opt(v);
        let r = match &e.kind {
            HExprKind::Builtin(Builtin::Map(MapOp::Get), args) => self.map_builtin(MapOp::Get, args, t)?,
            HExprKind::Remove(place, key) => {
                if !place.path.is_empty() {
                    return no("a remove from a map inside another value");
                }
                let m = self.local(place.local)?;
                if self.is_param(m) {
                    return no("a remove from a parameter");
                }
                let (k, held) = self.key(key)?;
                let r = self.def(t, Op::MapRemove(m, k));
                self.key_done(held);
                r
            }
            _ => unreachable!("called for gets and removes"),
        };
        Ok((r, v.ty()))
    }

    /// `m[k] = v` or `m[k] op= v` on an owned map local: the key, then the
    /// value, then the store (`m[k] op= v` reads the old value first,
    /// panicking if it is absent). `m[k] = (m.get(k) catch a) + b` with
    /// int literals is the C backend's `fc_map_accumulate_int`.
    pub(super) fn map_store(&mut self, m: Reg, key: &HExpr, op: Option<Arith>, value: &HExpr) -> R<()> {
        let NTy::Map(_, vt) = self.out.ty(m) else { return no("a key into a non-map") };
        if op.is_none() {
            if let Some((a, b)) = self.accumulation(m, key, value) {
                let k = self.local(a)?;
                let (fb, d) = (self.def(NTy::I64, Op::Const(b.0)), self.def(NTy::I64, Op::Const(b.1)));
                self.emit(None, Op::MapAccumulate(m, k, fb, d));
                return Ok(());
            }
        }
        if vt == Scalar::Str && op.is_some() {
            return no("a compound store of a string");
        }
        let (k, held) = self.key(key)?;
        let mut v = self.elem(value)?;
        if let Some(op) = op {
            let old = self.def(vt.ty(), Op::MapAt(m, k));
            v = self.arith(op, old, v, &value.ty)?;
        }
        self.emit(None, Op::MapSet(m, k, v));
        self.key_done(held);
        Ok(())
    }

    /// The key local and the two int literals of `m[k] = (m.get(k) catch
    /// a) + b`, the shape the C backend's `try_map_accumulate` fuses.
    fn accumulation(&self, m: Reg, key: &HExpr, value: &HExpr) -> Option<(LocalId, (i64, i64))> {
        let HExprKind::Local(k) = key.kind else { return None };
        if value.ty != Ty::Int {
            return None;
        }
        let HExprKind::Arith(Arith::IntAdd, lhs, rhs) = &value.kind else { return None };
        let HExprKind::Int(delta) = rhs.kind else { return None };
        let HExprKind::Catch { value: get, bind: None, handler } = &lhs.kind else { return None };
        let HHandler::Value(fallback) = handler.as_ref() else { return None };
        let HExprKind::Int(fallback) = fallback.kind else { return None };
        let HExprKind::Builtin(Builtin::Map(MapOp::Get), args) = &get.kind else { return None };
        let [map, read_key] = args.as_slice() else { return None };
        let same_map = matches!(map.kind, HExprKind::Local(id) if self.locals.get(&id) == Some(&m));
        let same_key = matches!(read_key.kind, HExprKind::Local(id) if id == k);
        (same_map && same_key).then_some((k, (fallback, delta)))
    }
}
