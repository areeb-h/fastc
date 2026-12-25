//! `read_le`, `read_be`, `write_le`, `write_be`, `push_le` and `push_be`
//! on `[byte]` and `Block[byte]` (ADR 0069): a sized value or a layout
//! record from or into bytes, in the order the name says.
use crate::hir::*;
use crate::*;

pub(crate) const READS: [&str; 2] = ["read_be", "read_le"];
pub(crate) const WRITES: [&str; 4] = ["push_be", "push_le", "write_be", "write_le"];

fn order(name: &str) -> ByteOrder {
    if name.ends_with("_le") { ByteOrder::Le } else { ByteOrder::Be }
}

fn bytes(t: &Ty) -> bool {
    matches!(t, Ty::Array(e) | Ty::Block(e) if **e == Ty::Fixed(Fixed::Byte))
}

impl Checker<'_> {
    /// Whether values of `t` can be read and written with `name`; an
    /// error naming what can, if not.
    fn byte_value(&mut self, t: &Ty, name: &str, span: Span) -> bool {
        if t.has_error() || layout::scalar_size(t).is_some_and(|s| s > 1) {
            return true;
        }
        let (msg, help) = match t {
            Ty::Record(r) if self.layout_kind(r.id).is_some() => {
                if order(name) == ByteOrder::Le {
                    return true;
                }
                (format!("a `{}`'s bytes are little-endian, so `.{name}()` can't read or write it", t.name()),
                    if name.starts_with("push") {
                        format!("write a big-endian format's fields one at a time: `data.{name}(header.field)`")
                    } else if name.starts_with("write") {
                        format!("write a big-endian format's fields one at a time: `data.{name}(at, header.field)`")
                    } else {
                        format!("read a big-endian format's fields one at a time: `data.{name}(u32, at)`")
                    })
            }
            Ty::Record(_) => (format!("`{}` has no layout, so it has no bytes to read or write", t.name()),
                format!("add `layout(c)` or `layout(packed)` to `{}`", t.name())),
            Ty::Fixed(Fixed::Byte | Fixed::I8) => (format!("`.{name}()` is for values of several bytes, not a `{}`", t.name()),
                "a single byte is `data[i]`".to_string()),
            _ => (format!("`.{name}()` can't read or write a `{}`", t.name()),
                "it takes `i16`, `u16`, `i32`, `u32`, `int`, `u64`, `float` or a layout record".to_string()),
        };
        self.err(span, msg, help);
        false
    }

    /// `data.read_le(T, at)`, when `r` is a `[byte]` or `Block[byte]`.
    pub(crate) fn byte_read(&mut self, cx: &mut FnCx, r: HExpr, name: &str, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        if !READS.contains(&name) || !bytes(&r.ty) {
            return None;
        }
        let err = (HExprKind::Int(0), Ty::Error);
        let [Expr { kind: ExprKind::Name(t), span: tspan }, at] = args else {
            for a in args {
                self.expr(cx, a, None);
            }
            self.err(span, format!("`.{name}()` takes the type to read and where it starts"), format!("like `data.{name}(u32, 0)`"));
            return Some(err);
        };
        let ty = self.resolve_type(&TypeExpr::Name(t.clone(), *tspan));
        let at = self.arg_for(cx, at, &Ty::Int, || format!("argument 2 of `.{name}()`"));
        if !self.byte_value(&ty, name, *tspan) || ty.has_error() {
            return Some(err);
        }
        Some((HExprKind::Builtin(Builtin::ReadBytes(order(name)), vec![r, at]), ty))
    }

    /// `data.write_le(at, v)` and `data.push_le(v)` on a place of a `mut`
    /// binding (`data`, `packet.data`, `rows[i]`) holding a `[byte]` or a
    /// `Block[byte]`; `None` when `recv` isn't one.
    pub(crate) fn byte_write(&mut self, cx: &mut FnCx, recv: &Expr, name: &str, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        let err = (HExprKind::Int(0), Ty::Error);
        if !Self::is_place(recv) {
            return None;
        }
        let Some((place, ty)) = self.place(cx, recv) else {
            for a in args {
                self.expr(cx, a, None);
            }
            return Some(err);
        };
        if !bytes(&ty) {
            return None;
        }
        let local = place.local;
        let push = name.starts_with("push");
        if push && matches!(ty, Ty::Block(_)) {
            self.err(span, format!("a block has a fixed size, so it has no `.{name}()`"), format!("write in place with `.write_{}(at, value)`", &name[5..]));
            return Some(err);
        }
        if !self.changeable(cx, local, recv.span, name) {
            for a in args {
                self.expr(cx, a, None);
            }
            return Some(err);
        }
        let (at, value) = match (push, args) {
            (true, [v]) => (None, v),
            (false, [a, v]) => (Some(a), v),
            _ => {
                for a in args {
                    self.expr(cx, a, None);
                }
                let like = if push { format!("`.{name}()` takes the value to append, like `data.{name}(x)`") } else { format!("`.{name}()` takes where to write and the value, like `data.{name}(0, x)`") };
                self.err(span, like, "");
                return Some(err);
            }
        };
        let at = at.map(|a| Box::new(self.arg_for(cx, a, &Ty::Int, || format!("argument 1 of `.{name}()`"))));
        let v = self.expr(cx, value, None);
        if !self.byte_value(&v.ty, name, value.span) || v.ty.has_error() {
            return Some(err);
        }
        Some((HExprKind::WriteBytes { place, order: order(name), at, value: Box::new(v) }, Ty::Unit))
    }
}
