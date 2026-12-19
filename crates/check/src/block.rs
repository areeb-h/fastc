//! Owned blocks (ADR 0067 O6): std.memory's `Block[T]`, its functions,
//! and what can hold one. That each is consumed exactly once on every
//! path is `linear.rs`'s check, on the checked program.
use crate::builtins::{Known, KnownType};
use crate::hir::*;
use crate::*;

/// An element a block can hold: no part needs freeing or comparing by
/// reference, so the block can be freed without visiting its elements.
pub(crate) fn plain_element(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Param(_))
}

/// Whether `t` holds a block anywhere but at its top: in an array, a map,
/// an optional, a tuple, a function type or an error set.
pub(crate) fn holds_block(t: &Ty) -> bool {
    fn inside(t: &Ty) -> bool {
        match t {
            Ty::Block(_) => true,
            Ty::Array(e) | Ty::Opt(e) => inside(e),
            Ty::Map(k, v) => inside(k) || inside(v),
            Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(inside),
            Ty::Fn(ps, r) => ps.iter().any(inside) || inside(r),
            Ty::Fail(ok, es) => inside(ok) || es.iter().any(inside),
            Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(inside),
            _ => false,
        }
    }
    match t {
        Ty::Block(_) => false,
        Ty::Fail(ok, es) => holds_block(ok) || es.iter().any(inside),
        _ => inside(t),
    }
}

/// Why a function value can't hold a block, for the messages.
pub(crate) const FN_VALUE_BLOCK: &str = "a block has one owner, which the compiler follows through bindings and calls only, not through function values";

/// Whether a function value of type `t` would hold a block, as a written
/// function type that does is refused: "take" when a parameter is one,
/// "give" when the result is.
pub(crate) fn block_in_fn_value(t: &Ty) -> Option<&'static str> {
    let Ty::Fn(ps, r) = t else { return None };
    let ok = match &**r {
        Ty::Fail(ok, _) => &**ok,
        r => r,
    };
    if ps.iter().any(|p| matches!(p, Ty::Block(_)) || holds_block(p)) {
        Some("take")
    } else if matches!(ok, Ty::Block(_)) || holds_block(r) {
        Some("give")
    } else {
        None
    }
}

impl Checker<'_> {
    /// Whether type `id` is std.memory's `Block`.
    pub(crate) fn is_block_type(&self, id: usize) -> bool {
        self.known_type(KnownType::Block) == Some(id)
    }

    /// `Block[T]`, checking `T` is a plain element.
    pub(crate) fn block_type(&mut self, args: &[ast::TypeExpr], span: Span) -> Ty {
        let [arg] = args else {
            self.err(span, "`Block` takes one type argument, the element type", "like `Block[byte]`");
            return Ty::Error;
        };
        let elem = self.resolve_type(arg);
        if elem.has_error() {
            return Ty::Error;
        }
        if !plain_element(&elem) {
            self.err(arg.span(), format!("a block holds integers, `float` or `bool`, not `{}`", elem.name()),
                "use an array for values that are freed on their own");
            return Ty::Error;
        }
        Ty::Block(Box::new(elem))
    }

    /// Refuses a type that holds a block where its single owner can't be
    /// followed: in a field, a collection, an optional or a tuple.
    pub(crate) fn refuse_held_block(&mut self, t: &Ty, span: Span, what: &str) -> bool {
        if holds_block(t) {
            self.err(span, format!("{what} can't hold a block: a block has one owner, which the compiler follows through bindings and calls only"),
                "keep the block in a binding of its own, or copy it with `memory.to_array(b)`");
            return true;
        }
        false
    }

    /// The std.memory function `idx` is, if it is one.
    pub(crate) fn memory_fn(&self, idx: usize) -> Option<Known> {
        self.known_as(idx).filter(|k| matches!(k, Known::MemoryAlloc | Known::MemoryFree | Known::MemoryToArray | Known::MemorySize))
    }

    /// `memory.alloc(T, n)`, `memory.free(b)`, `memory.to_array(b)` and
    /// `memory.size(T)`.
    pub(crate) fn memory_call(&mut self, cx: &mut FnCx, k: Known, recv: Option<HExpr>, given: &args::Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if let Some(n) = given.named.first() {
            self.err(n.span, format!("std.memory's functions take their arguments by position, not `{}:`", n.label), "");
            return err;
        }
        if k == Known::MemorySize {
            let (None, [Expr { kind: ast::ExprKind::Name(name), span: tspan }]) = (&recv, given.positional.as_slice()) else {
                self.err(span, "`memory.size` takes one layout record type", "like `memory.size(Header)`");
                return err;
            };
            let ty = self.resolve_type(&ast::TypeExpr::Name(name.clone(), *tspan));
            let size = match &ty {
                Ty::Record(r) => self.layout_of(r.id).map(|l| l.size),
                _ => None,
            };
            return match size {
                Some(n) => (HExprKind::Int(n as i64), Ty::Int),
                None if ty.has_error() => err,
                None => {
                    self.err(*tspan, format!("`{}` has no layout, so it has no size in bytes", ty.name()), "`memory.size` takes a record with `layout(c)` or `layout(packed)`");
                    err
                }
            };
        }
        if k == Known::MemoryAlloc {
            let (None, [element, count]) = (&recv, given.positional.as_slice()) else {
                self.err(span, "`memory.alloc` takes the element type and the count", "like `memory.alloc(byte, 4096)`");
                return err;
            };
            let ast::ExprKind::Name(name) = &element.kind else {
                self.err(element.span, "`memory.alloc`'s first argument names the element type", "like `memory.alloc(byte, 4096)`");
                return err;
            };
            let elem = self.resolve_type(&ast::TypeExpr::Name(name.clone(), element.span));
            if elem.has_error() {
                return err;
            }
            if !plain_element(&elem) || matches!(elem, Ty::Param(_)) {
                self.err(element.span, format!("a block holds integers, `float` or `bool`, not `{}`", elem.name()),
                    "use an array for values that are freed on their own");
                return err;
            }
            let n = self.expr(cx, count, Some(&Ty::Int));
            if n.ty != Ty::Int && !n.ty.has_error() {
                self.err(count.span, format!("a block's count is an `int`, not `{}`", n.ty.name()), "");
                return err;
            }
            return (HExprKind::Builtin(Builtin::BlockAlloc, vec![n]), Ty::Block(Box::new(elem)));
        }
        let block = match (recv, given.positional.as_slice()) {
            (Some(r), []) => r,
            (None, [b]) => self.expr(cx, b, None),
            _ => {
                let name = if k == Known::MemoryFree { "free" } else { "to_array" };
                self.err(span, format!("`memory.{name}` takes one block"), format!("like `memory.{name}(b)`"));
                return err;
            }
        };
        let Ty::Block(elem) = block.ty.clone() else {
            if !block.ty.has_error() {
                self.err(span, format!("std.memory's functions take a `Block`, not `{}`", block.ty.name()), "");
            }
            return err;
        };
        if k == Known::MemoryFree {
            (HExprKind::Builtin(Builtin::BlockFree, vec![block]), Ty::Unit)
        } else {
            (HExprKind::Builtin(Builtin::BlockToArray, vec![block]), Ty::Array(elem))
        }
    }
}
