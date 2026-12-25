//! Byte order (ADR 0069): `read_le` and the rest on `[byte]` and
//! `Block[byte]`, and the functions reading and writing a layout record's
//! bytes, little-endian on any host. A packed field is read and written
//! through a temporary, never through its address.

use super::*;

/// The bits of a value of `t` read and written as bytes.
fn bits(t: &Ty) -> usize {
    match t {
        Ty::Int | Ty::Float | Ty::Fixed(Fixed::U64) => 64,
        Ty::Fixed(Fixed::I32 | Fixed::U32) => 32,
        Ty::Fixed(Fixed::I16 | Fixed::U16) => 16,
        _ => 8,
    }
}

fn order_name(order: ByteOrder) -> &'static str {
    match order {
        ByteOrder::Le => "LE",
        ByteOrder::Be => "BE",
    }
}

impl Gen<'_> {
    /// A value of scalar type `t` loaded from `p`, an `uint8_t *`.
    fn load(&self, t: &Ty, order: ByteOrder, p: &str) -> String {
        match (t, bits(t)) {
            (Ty::Bool, _) => format!("({p})[0] != 0"),
            (_, 8) => format!("(({})({p})[0])", self.ctype(t)),
            (Ty::Float, _) => format!("fc_f64_from_bits(fc_load_{}64({p}))", order_name(order)),
            (_, b) => format!("(({})fc_load_{}{b}({p}))", self.ctype(t), order_name(order)),
        }
    }

    /// The statement storing scalar `v` of type `t` at `p`.
    fn store(&self, t: &Ty, order: ByteOrder, p: &str, v: &str) -> String {
        match (t, bits(t)) {
            (Ty::Bool, _) => format!("({p})[0] = ({v}) ? 1 : 0;"),
            (_, 8) => format!("({p})[0] = (uint8_t)({v});"),
            (Ty::Float, _) => format!("fc_store_{}64({p}, fc_f64_bits({v}));", order_name(order)),
            (_, b) => format!("fc_store_{}{b}({p}, (uint{b}_t)({v}));", order_name(order)),
        }
    }

    /// The reads and writes of record `t`'s fields at `base` bytes in,
    /// with nested layout records flattened, so neither function needs
    /// another's declaration.
    fn field_codecs(&self, t: &HType, base: usize, path: &str, get: &mut Vec<String>, put: &mut Vec<String>) {
        let layout = t.layout.as_ref().expect("a layout record");
        for ((name, ty), &(offset, _)) in t.variants[0].fields.iter().zip(&layout.fields) {
            let member = format!("{path}.{}", field_c(name));
            let at = base + offset;
            if let Ty::Record(r) = ty {
                self.field_codecs(&self.prog.types[r.id], at, &member, get, put);
                continue;
            }
            let p = format!("p + {at}");
            get.push(format!("v{member} = {};", self.load(ty, ByteOrder::Le, &p)));
            put.push(self.store(ty, ByteOrder::Le, &p, &format!("v{member}")));
        }
    }

    /// `{T}_get_le` and `{T}_put_le` for a layout record: its bytes are
    /// its fields in its layout, each little-endian, with padding zero.
    pub(crate) fn layout_codecs(&mut self, t: &HType) {
        let Some(layout) = &t.layout else { return };
        let (mut get, mut put) = (Vec::new(), Vec::new());
        self.field_codecs(t, 0, "", &mut get, &mut put);
        let n = &t.c;
        let _ = writeln!(self.statics, "static inline __attribute__((unused)) {n}_t {n}_get_le(const uint8_t *p) {{ {n}_t v = {{ 0 }}; {} return v; }}", get.join(" "));
        let _ = writeln!(self.statics, "static inline __attribute__((unused)) void {n}_put_le(uint8_t *p, {n}_t v) {{ memset(p, 0, {}); {} }}", layout.size, put.join(" "));
    }

    /// The size in bytes of a value of `t` as the byte-order methods
    /// read and write it.
    fn byte_size(&self, t: &Ty) -> usize {
        match t {
            Ty::Record(r) => self.prog.types[r.id].layout.as_ref().expect("a layout record").size,
            t => bits(t) / 8,
        }
    }

    /// `data.read_le(T, at)`: one bounds check, then the load.
    pub(crate) fn read_bytes(&mut self, order: ByteOrder, args: &[HExpr], ty: &Ty) -> V {
        let data = self.expr(&args[0]).c;
        let at = self.expr(&args[1]).c;
        let n = self.byte_size(ty);
        let p = match &args[0].ty {
            Ty::Block(_) => format!("fc_block_bytes_at({data}, {at}, {n}, FC_LOC)"),
            _ => format!("fc_bytes_at({data}, {at}, {n}, FC_LOC)"),
        };
        match ty {
            Ty::Record(r) => V::plain(format!("{}_get_le({p})", self.prog.types[r.id].c)),
            _ => V::plain(self.load(ty, order, &p)),
        }
    }

    /// `data.write_le(at, v)` and `data.push_le(v)`: the position, then
    /// the value, then the array made unique and the bytes stored.
    pub(crate) fn write_bytes(&mut self, place: &Place, order: ByteOrder, at: Option<&HExpr>, value: &HExpr) -> V {
        self.begin_frame();
        // The place's indices first, then the position and the value,
        // as `place_push` does.
        let later: Vec<&HExpr> = at.into_iter().chain([value]).collect();
        let idx = self.place_indices_before(place, &later);
        let at = at.map(|a| {
            let v = self.expr(a).c;
            let t = self.tmp();
            self.line(format!("int64_t {t} = {v};"));
            t
        });
        let v = self.expr(value).c;
        let t = self.tmp();
        self.line(format!("{} {t} = {v};", self.ctype(&value.ty)));
        let n = self.byte_size(&value.ty);
        let (lv, ty) = self.place_walk(place, &idx);
        let p = self.tmp();
        match (&ty, at) {
            (Ty::Block(_), Some(at)) => self.line(format!("uint8_t *{p} = fc_block_bytes_at({lv}, {at}, {n}, FC_LOC);")),
            (_, Some(at)) => {
                // A unique binding says nothing of an array in one of its
                // fields or elements, which another value may share.
                if !(place.path.is_empty() && self.unique.contains(&place.local)) {
                    self.line(format!("fc_arr_unique(&({lv}));"));
                }
                self.line(format!("uint8_t *{p} = fc_bytes_at({lv}, {at}, {n}, FC_LOC);"));
            }
            (_, None) => self.line(format!("uint8_t *{p} = fc_arr_push_bytes(&({lv}), {n});")),
        }
        let store = match &value.ty {
            Ty::Record(r) => format!("{}_put_le({p}, {t});", self.prog.types[r.id].c),
            vt => self.store(vt, order, &p, &t),
        };
        self.line(store);
        self.end_frame();
        V::plain("/* nothing */")
    }
}
