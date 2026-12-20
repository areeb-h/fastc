//! Operators for user types (ADR 0120, experimental): `a + b` on a
//! record or sum type is a call of the function `add` its module declares,
//! taking two values of the type and giving one; `-a` calls `neg`. The
//! constraints `Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg` are interfaces
//! the compiler declares, satisfied by those functions and, for numbers,
//! by the builtin operator, so a generic body's `a + b` compiles to the
//! function in one copy and to the machine operation in another.

use super::*;
use crate::interface::{Iface, IfaceFn};

/// An operator a user type can give itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Neg,
}

/// The interface numbers the operator constraints take: past any type's.
const BASE: usize = usize::MAX - 8;

impl Op {
    pub const ALL: [Op; 6] = [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Rem, Op::Neg];

    /// The function a type declares for it.
    pub fn function(self) -> &'static str {
        match self {
            Op::Add => "add",
            Op::Sub => "sub",
            Op::Mul => "mul",
            Op::Div => "div",
            Op::Rem => "rem",
            Op::Neg => "neg",
        }
    }

    /// The constraint naming it.
    pub fn constraint(self) -> &'static str {
        match self {
            Op::Add => "Add",
            Op::Sub => "Sub",
            Op::Mul => "Mul",
            Op::Div => "Div",
            Op::Rem => "Rem",
            Op::Neg => "Neg",
        }
    }

    /// As written.
    pub fn symbol(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub | Op::Neg => "-",
            Op::Mul => "*",
            Op::Div => "/",
            Op::Rem => "%",
        }
    }

    /// How many values it takes.
    pub fn arity(self) -> usize {
        if self == Op::Neg { 1 } else { 2 }
    }

    pub fn of_binary(op: BinOp) -> Option<Op> {
        Some(match op {
            BinOp::Add => Op::Add,
            BinOp::Sub => Op::Sub,
            BinOp::Mul => Op::Mul,
            BinOp::Div => Op::Div,
            BinOp::Mod => Op::Rem,
            _ => return None,
        })
    }

    /// The constraint named `name`.
    pub fn named(name: &str) -> Option<Op> {
        Op::ALL.into_iter().find(|o| o.constraint() == name)
    }

    /// Its interface number.
    pub fn id(self) -> usize {
        BASE + self as usize
    }

    /// The operator interface numbered `id`.
    pub fn of_id(id: usize) -> Option<Op> {
        Op::ALL.into_iter().find(|o| o.id() == id)
    }

    /// Whether numbers of type `t` have it: the builtin operator on two
    /// of them gives their type (so ints have no `Div`, `/` giving a
    /// float, and floats no `Rem`).
    pub fn on_number(self, t: &Ty) -> bool {
        match self {
            Op::Add | Op::Sub | Op::Mul => t.is_integer() || *t == Ty::Float,
            Op::Div => *t == Ty::Float,
            Op::Rem => t.is_integer(),
            Op::Neg => matches!(t, Ty::Int | Ty::Float) || matches!(t, Ty::Fixed(f) if f.signed()),
        }
    }

    /// The machine operation for numbers of type `t` (which have it).
    pub fn on_numbers(self, t: &Ty, mut args: Vec<HExpr>) -> HExprKind {
        let float = *t == Ty::Float;
        if self == Op::Neg {
            let x = Box::new(args.remove(0));
            return if float { HExprKind::FloatNeg(x) } else { HExprKind::IntNeg(x) };
        }
        let b = Box::new(args.remove(1));
        let a = Box::new(args.remove(0));
        let arith = match (self, float) {
            (Op::Add, false) => Arith::IntAdd,
            (Op::Sub, false) => Arith::IntSub,
            (Op::Mul, false) => Arith::IntMul,
            (Op::Rem, _) => Arith::IntMod,
            (Op::Add, true) => Arith::FloatAdd,
            (Op::Sub, true) => Arith::FloatSub,
            (Op::Mul, true) => Arith::FloatMul,
            (Op::Div, _) | (Op::Neg, _) => Arith::FloatDiv,
        };
        HExprKind::Arith(arith, a, b)
    }

    /// Its interface: one function, whose parameters and result are the
    /// type itself (`Iface::fn_for` puts the type in).
    pub(crate) fn iface(self) -> Iface {
        let f = IfaceFn { name: self.function().to_string(), params: vec![Ty::Error; self.arity() - 1], ret: Ty::Error, errs: None };
        Iface { name: self.constraint().to_string(), module: usize::MAX, fns: vec![f], op: Some(self) }
    }
}

/// Why a type has no function for an operator.
pub(crate) enum Missing {
    /// No function of the name takes the type first.
    None,
    /// Function `i` takes it first but isn't `fn add(T, T) -> T`.
    Shape(usize),
    /// The function is it, but isn't exported to this module.
    Private,
}

impl Checker<'_> {
    /// A value of type `t` takes its operators from functions: a record,
    /// a sum or a type parameter.
    pub(crate) fn takes_operator(t: &Ty) -> bool {
        matches!(t, Ty::Record(_) | Ty::Sum(_) | Ty::Param(_))
    }

    /// The function giving `t` operator `op`: named for it, in the module
    /// declaring `t`, taking `op.arity()` values of `t` and giving one,
    /// not generic and without `mut` parameters; exported, when used in
    /// another module. It may fail.
    pub(crate) fn find_operator(&self, t: &Ty, op: Op) -> Result<usize, Missing> {
        let (Ty::Record(r) | Ty::Sum(r)) = t else { return Err(Missing::None) };
        let Some(&module) = self.type_modules.get(r.id) else { return Err(Missing::None) };
        let name = op.function();
        let all = self.module_fns.get(module).and_then(|fs| fs.get(name)).map(|&i| self.members(i)).unwrap_or_default();
        let takes = |i: &usize| self.sigs[*i].params.first()
            .is_some_and(|(_, p)| p == t || generic::unify(p, t, &mut vec![None; self.sigs[*i].generics.len()]));
        let Some(i) = all.into_iter().find(takes) else { return Err(Missing::None) };
        let sig = &self.sigs[i];
        if !sig.generics.is_empty() || sig.params.len() != op.arity() || sig.params.iter().any(|(_, p)| p != t)
            || sig.ret != *t || sig.muts.iter().any(|&m| m) {
            return Err(Missing::Shape(i));
        }
        if module != self.current_module && !self.type_methods.get(&r.id).and_then(|m| m.get(name)).is_some_and(|&e| self.members(e).contains(&i)) {
            return Err(Missing::Private);
        }
        Ok(i)
    }

    /// `fn add(a: Complex, b: Complex) -> Complex`: what `t` declares for `op`.
    fn operator_wanted(&self, t: &Ty, op: Op) -> String {
        let ps = if op.arity() == 1 { format!("a: {}", t.name()) } else { format!("a: {0}, b: {0}", t.name()) };
        format!("fn {}({ps}) -> {}", op.function(), t.name())
    }

    /// What is wrong with `t`'s function for `op`, as (message tail, help).
    fn operator_problem(&self, t: &Ty, op: Op, why: &Missing) -> (String, String) {
        let name = op.function();
        let wanted = self.operator_wanted(t, op);
        match why {
            Missing::None => {
                let module = match t { Ty::Record(r) | Ty::Sum(r) => self.type_modules.get(r.id).copied(), _ => None };
                let help = match module {
                    Some(m) if self.std_modules.get(m).copied().unwrap_or(false) => String::new(),
                    Some(m) if m != self.current_module => format!("declare `export {wanted}` in the module that declares {}", t.name()),
                    Some(_) => format!("declare `{wanted}`"),
                    None if op == Op::Div && t.is_integer() => "`/` on two ints gives a float; `//` divides ints".to_string(),
                    None if op == Op::Rem && *t == Ty::Float => "`%` works on ints".to_string(),
                    None => format!("numbers have `{}`, and so does a record or sum type whose module declares `fn {name}`", op.symbol()),
                };
                let ts = vec![t.name(); op.arity()].join(", ");
                (format!("there's no `fn {name}({ts}) -> {}`", t.name()), help)
            }
            Missing::Shape(i) => {
                let sig = &self.sigs[*i];
                let help = if !sig.generics.is_empty() {
                    format!("an operator's function can't be generic: write `{wanted}`")
                } else if sig.muts.iter().any(|&m| m) {
                    format!("an operator's function can't take `mut` parameters: write `{wanted}`")
                } else {
                    format!("an operator takes and gives values of one type: write `{wanted}`, and give this function another name")
                };
                (format!("its `{name}` is `{}`", self.signature_text(*i, name)), help)
            }
            Missing::Private => (format!("its `{name}` isn't exported"), format!("write `export fn {name}` in the module that declares {}", t.name())),
        }
    }

    /// `a + b`, `-a` and the others on values of a record, sum or type
    /// parameter (`takes_operator`): a call of the type's function, or of
    /// the constraint's in a generic body. `span` is the whole expression.
    pub(crate) fn operator_call(&mut self, op: Op, args: Vec<HExpr>, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let t = args[0].ty.clone();
        if let Some(other) = args.get(1).map(|b| b.ty.clone()).filter(|o| *o != t) {
            let (own, them) = if Self::takes_operator(&t) { (&t, &other) } else { (&other, &t) };
            let f = format!("{}_by", op.function());
            self.err(span, format!("can't mix {} and {} in `{}`", t.name(), other.name(), op.symbol()),
                format!("an operator takes two values of one type: write a function for this one, like `fn {f}(a: {}, b: {}) -> {}`, called `a.{f}(b)`",
                    own.name(), them.name(), own.name()));
            return err;
        }
        match &t {
            Ty::Param(p) if p.ifaces.contains(&op.id()) => {
                let base = self.sigs.len();
                let id = self.instances.id(base, generic::Target::Method { iface: op.id(), method: 0 }, vec![t.clone()]);
                (HExprKind::Call(id, args), t)
            }
            Ty::Param(p) => {
                self.err(span, format!("{} has no `{}`: a type parameter here has no `{}`", p.name, op.symbol(), op.constraint()),
                    format!("add the constraint: `[{}: {}]`", p.name, op.constraint()));
                err
            }
            _ => match self.find_operator(&t, op) {
                Ok(i) => (HExprKind::Call(i, args), self.call_ty(i)),
                Err(why) => {
                    let (tail, help) = self.operator_problem(&t, op, &why);
                    self.err(span, format!("{} has no `{}`: {tail}", t.name(), op.symbol()), help);
                    err
                }
            },
        }
    }

    /// Whether `t` satisfies operator constraint `op`, recording the
    /// function it does it with; reports why not, as `iface` does.
    pub(crate) fn satisfies_op(&mut self, t: &Ty, op: Op, owner: &str, param: &str, span: Span) -> bool {
        let iname = op.constraint();
        if op.on_number(t) {
            return true;
        }
        let (tail, help) = match self.find_operator(t, op) {
            Ok(i) if self.sigs[i].errs.is_none() => {
                self.impls.insert((op.id(), 0, t.clone()), i);
                return true;
            }
            Ok(_) => (format!("its `{}` can fail, and `{iname}`'s can't", op.function()),
                format!("use `{}` outside generic code, with `?` or `catch`", op.symbol())),
            Err(why) => self.operator_problem(t, op, &why),
        };
        self.err(span, format!("`{owner}` needs `{param}` to be {iname}, and {} isn't: {tail}", t.name()), help);
        false
    }
}
