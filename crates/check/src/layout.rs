//! Record layouts (ADR 0069): `layout(c)` and `layout(packed)`, which
//! fields a layout record may have, and the offsets the checker computes
//! for `memory.size`, the emitter's static assertions and `fastc explain
//! layout`.
use crate::hir::*;
use crate::*;
use fastc_syntax::ast::Layout;

/// The size and alignment of a field of type `t` in a layout record, if
/// such a field may have that type; `layout_of` gives a nested record's.
pub fn scalar_size(t: &Ty) -> Option<usize> {
    match t {
        Ty::Int | Ty::Float | Ty::Fixed(Fixed::U64) => Some(8),
        Ty::Fixed(Fixed::I32 | Fixed::U32) => Some(4),
        Ty::Fixed(Fixed::I16 | Fixed::U16) => Some(2),
        Ty::Fixed(Fixed::I8 | Fixed::Byte) | Ty::Bool => Some(1),
        _ => None,
    }
}

/// The layout of a record whose fields have these sizes and alignments.
pub fn place_fields(kind: Layout, fields: &[(usize, usize)]) -> RecordLayout {
    let mut offset = 0usize;
    let mut align = 1usize;
    let mut out = Vec::with_capacity(fields.len());
    for &(size, a) in fields {
        let a = if kind == Layout::Packed { 1 } else { a };
        offset = offset.next_multiple_of(a);
        out.push((offset, size));
        offset += size;
        align = align.max(a);
    }
    RecordLayout { kind, size: offset.next_multiple_of(align), align, fields: out }
}

impl Checker<'_> {
    /// The layout type `id` asks for, if any.
    pub(crate) fn layout_kind(&self, id: usize) -> Option<Layout> {
        self.type_access.get(id).and_then(|a| a.layout).map(|(k, _)| k)
    }

    /// Type `id`'s `layout(…)`, checked: only on a record that isn't
    /// generic, whose fields are numbers, `bool` or layout records.
    pub(crate) fn declare_layout(&mut self, id: usize, t: &ast::TypeDecl) {
        let Some((_, span)) = t.access.layout else { return };
        let ast::TypeBody::Record(params) = &t.body else {
            self.err(span, "only a record has a `layout`", "a sum type's tag and variants have no fixed bytes: read each variant's fields with `read_le`");
            return;
        };
        if !t.generics.is_empty() {
            self.err(span, "a generic record has no one `layout`", "give it its fields' types, or declare a record for each");
            return;
        }
        let fields = self.types[id].variants.first().map(|v| v.fields.clone()).unwrap_or_default();
        for ((name, ty), p) in fields.iter().zip(params) {
            let fine = scalar_size(ty).is_some() || matches!(ty, Ty::Record(r) if self.layout_kind(r.id).is_some()) || ty.has_error();
            if fine {
                continue;
            }
            let (why, help) = match ty {
                Ty::Record(_) => (format!("`{}` has no layout", ty.name()), format!("add `layout(c)` or `layout(packed)` to `{}` too", ty.name())),
                Ty::Decimal(_) => ("its bytes aren't fixed yet".to_string(), "store its `.units()`, an `int`".to_string()),
                _ => (format!("a `{}` is a reference or a tag, with no meaning as bytes", ty.name()),
                    "a layout record's fields are integers, `float`, `bool` or layout records".to_string()),
            };
            self.err(p.ty.span(), format!("field `{name}` of a layout record can't be a `{}`: {why}", ty.name()), help);
        }
    }

    /// Type `id`'s bytes, if it is a layout record.
    pub(crate) fn layout_of(&self, id: usize) -> Option<RecordLayout> {
        self.nested_layout(id, 0)
    }

    /// `depth` stops a record holding itself, which is refused elsewhere.
    fn nested_layout(&self, id: usize, depth: usize) -> Option<RecordLayout> {
        let kind = self.layout_kind(id).filter(|_| depth < 64)?;
        let fields = &self.types.get(id)?.variants.first()?.fields;
        let mut sized = Vec::with_capacity(fields.len());
        for (_, ty) in fields {
            sized.push(match ty {
                Ty::Record(r) => {
                    let inner = self.nested_layout(r.id, depth + 1)?;
                    (inner.size, inner.align)
                }
                t => {
                    let s = scalar_size(t)?;
                    (s, s)
                }
            });
        }
        Some(place_fields(kind, &sized))
    }

    /// Each layout record's bytes, kept on its `HType` for the emitter.
    pub(crate) fn record_layouts(&mut self) {
        for id in 0..self.types.len() {
            if let Some(l) = self.layout_of(id) {
                self.types[id].layout = Some(l);
            }
        }
    }
}
