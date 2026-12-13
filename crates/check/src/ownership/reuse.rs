//! Reuse in place (ADR 0067, O4). A `map` or `filter` over an array of
//! plain elements may write its result into its source's storage when the
//! source's value is dead after the statement: the statement overwrites
//! the source (`x = x.map(f)`), or it is the source's proven last use (`y
//! = x.map(f)`). Whether the storage is unshared and not a view is checked
//! when the program runs, as copy-on-write checks it. Each candidate is a
//! fact: reused, or rejected with the reason.
use super::lower::Definition;
use super::{MoveFact, NoMove};
use crate::hir::*;
use crate::visit::by_ref::{walk_block, walk_expr, Node as Walked};

/// Why the source's value is dead after the statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// `x = x.map(f)`: the statement overwrites it.
    Reassign,
    /// `y = x.map(f)`, `return x.map(f)`: its last use.
    LastUse,
}

/// Why a candidate isn't reused. A `map` or `filter` lambda can't fail,
/// only panic, so no candidate is under `?` or `catch`, and a failure
/// ends whatever could read the half-written array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoReuse {
    /// The caller owns a parameter's storage.
    Parameter,
    /// Its elements need dropping.
    Drops,
    /// The result's element type isn't the source's.
    ElementType,
    /// Something other than `let` or an assignment gives it a value.
    Definition,
    /// The source occurs again in the statement.
    Occurrences,
    /// Not the source's last use, with O3's reason.
    NotLast(Option<NoMove>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReuseFact {
    /// The `map` or `filter`'s `HExpr`, in the analysed program.
    pub address: usize,
    pub line: usize,
    /// The source.
    pub local: LocalId,
    pub op: Each,
    pub form: Form,
    /// `None` when it is reused.
    pub rejected: Option<NoReuse>,
}

/// The `map` or `filter` over a local `e` is, if it is one.
pub fn candidate(e: &HExpr) -> Option<(LocalId, Each, &HExpr)> {
    match &e.kind {
        HExprKind::Each { op: op @ (Each::Map | Each::Filter), arr, init: None, .. } => match arr.kind {
            HExprKind::Local(id) => Some((id, *op, &**arr)),
            _ => None,
        },
        _ => None,
    }
}

fn plain(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool)
}

pub(super) fn facts(f: &HFn, moves: &[MoveFact], definitions: &[Definition]) -> Vec<ReuseFact> {
    let mut out = Vec::new();
    walk_block(&f.body, &mut |n| {
        let Walked::Stmt(s) = n else { return };
        let (target, value) = match &s.kind {
            HStmtKind::Assign { local, value } => (Some(*local), value),
            HStmtKind::Let { value, .. } | HStmtKind::Return(Some(value)) => (None, value),
            _ => return,
        };
        let e = value;
        let Some((x, op, read)) = candidate(e) else { return };
        let form = if target == Some(x) { Form::Reassign } else { Form::LastUse };
        let Ty::Array(source) = &f.locals[x].ty else { return };
        let Ty::Array(result) = &e.ty else { return };
        let mut occurrences = 0;
        walk_expr(value, &mut |n| {
            if let Walked::Expr(HExpr { kind: HExprKind::Local(id), .. }) = n {
                occurrences += usize::from(*id == x);
            }
        });
        let rejected = if f.params.contains(&x) {
            Some(NoReuse::Parameter)
        } else if !plain(source) {
            Some(NoReuse::Drops)
        } else if result != source {
            Some(NoReuse::ElementType)
        } else if definitions.iter().any(|d| d.local == x && !d.plain) {
            Some(NoReuse::Definition)
        } else if occurrences > 1 {
            Some(NoReuse::Occurrences)
        } else if form == Form::LastUse {
            match moves.iter().find(|m| m.address == read as *const HExpr as usize) {
                Some(m) if m.rejected.is_none() => None,
                Some(m) => Some(NoReuse::NotLast(m.rejected.clone())),
                None => Some(NoReuse::NotLast(None)),
            }
        } else {
            None
        };
        out.push(ReuseFact { address: e as *const HExpr as usize, line: s.line, local: x, op, form, rejected });
    });
    out
}
