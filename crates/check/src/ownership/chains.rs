//! Fusion over pipelines (ADR 0067, RI1). A chain is a source array, one
//! or more `filter` and `map` stages and a terminal reduction. Run stage
//! by stage it builds a temporary array per stage; run element by element
//! it builds none. The two orders can't be told apart when every stage is
//! pure and only the terminal can fail. Each chain is a fact: fused, or
//! kept with the reason.
use crate::hir::*;
use crate::visit::by_ref::{walk_expr, Node as Walked};

/// What consumes the chain's elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terminal {
    /// `sum()` over ints or floats.
    Sum,
    /// `count()`.
    Count,
    /// `reduce`, `any`, `all` or `find`.
    Each(Each),
}

/// Why a stage isn't pure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Impure {
    /// An operation that can fail or panic, named as in the source.
    Fails(&'static str),
    /// A call, of a function or of C.
    Calls,
    /// Something that allocates, or another loop.
    Allocates,
    /// A form RI1 doesn't prove pure: a match, a `catch`, an optional.
    Unproven,
    /// A map whose value needs its own count.
    Counted,
}

/// Why a chain isn't fused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Stage `stage` (0 is the first after the source) isn't pure.
    Stage { stage: usize, why: Impure },
    /// ADR 0018's integer fusion takes it.
    Integer,
    /// The `reduce`'s starting value changes a variable: the source and
    /// the stages are read before it, as written, not in one loop after.
    Start,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainFact {
    /// The terminal `HExpr`, in the analysed program. The emitter looks
    /// chains up by it, so a fact can't be applied to other HIR.
    pub address: usize,
    pub line: usize,
    /// The stages, first to last.
    pub stages: Vec<Each>,
    /// Each stage's `HExpr`, first to last.
    pub stage_addresses: Vec<usize>,
    pub terminal: Terminal,
    /// `None` when the chain is fused.
    pub kept: Option<Kept>,
}

impl ChainFact {
    /// Whether the only reason to keep it is a stage that can fail: the
    /// chains the unsound `all` setting fuses for the sabotage test.
    pub fn kept_only_for_failure(&self) -> bool {
        matches!(self.kept, Some(Kept::Stage { why: Impure::Fails(_), .. }))
    }
}

/// A chain's parts, as written.
pub struct Chain<'a> {
    pub source: &'a HExpr,
    /// First to last.
    pub stages: Vec<(Each, &'a HLambda)>,
    pub terminal: Terminal,
}

/// The chain `e` ends, if it is a terminal over at least one stage.
pub fn chain(e: &HExpr) -> Option<Chain<'_>> {
    let (inner, terminal) = match &e.kind {
        HExprKind::Builtin(Builtin::SumInt | Builtin::SumFloat, args) => (&args[0], Terminal::Sum),
        HExprKind::Builtin(Builtin::ArrCount, args) => (&args[0], Terminal::Count),
        HExprKind::Each { op: op @ (Each::Reduce | Each::Any | Each::All | Each::Find), arr, .. } => (&**arr, Terminal::Each(*op)),
        _ => return None,
    };
    let mut source = inner;
    let mut stages = Vec::new();
    while let HExprKind::Each { op: op @ (Each::Filter | Each::Map), arr, init: None, lambda } = &source.kind {
        if lambda.params.len() != 1 {
            return None;
        }
        stages.push((*op, &**lambda));
        source = arr;
    }
    if stages.is_empty() {
        return None;
    }
    stages.reverse();
    Some(Chain { source, stages, terminal })
}

pub(super) fn facts(prog: &HProgram, f: &HFn) -> Vec<ChainFact> {
    let mut out = Vec::new();
    block(&f.body, &mut out);
    // The reductions whose starting value changes a variable.
    let mut changing = Vec::new();
    if out.iter().any(|c| c.terminal == Terminal::Each(Each::Reduce)) {
        crate::visit::by_ref::walk_block(&f.body, &mut |n| {
            if let Walked::Expr(e @ HExpr { kind: HExprKind::Each { op: Each::Reduce, init: Some(v), .. }, .. }) = n {
                if changes_state(prog, v) {
                    changing.push(e as *const HExpr as usize);
                }
            }
        });
    }
    for c in out.iter_mut().filter(|c| c.kept.is_none() && changing.contains(&c.address)) {
        c.kept = Some(Kept::Start);
    }
    out
}

/// The chains in each statement's own expressions, at its line, then those
/// in its nested statements, in program order.
fn block(b: &HBlock, out: &mut Vec<ChainFact>) {
    for s in &b.stmts {
        stmt(s, out);
    }
}

fn stmt(s: &HStmt, out: &mut Vec<ChainFact>) {
    let own = |e: &HExpr, out: &mut Vec<ChainFact>| {
        // Statements inside an expression (a handler's block) claim the
        // chains before them; the rest are the statement's own.
        let mut pending = Vec::new();
        walk_expr(e, &mut |n| match n {
            Walked::Expr(e) => pending.extend(fact(e)),
            Walked::Stmt(inner) => out.extend(pending.drain(..).map(|c| ChainFact { line: inner.line, ..c })),
        });
        out.extend(pending.into_iter().map(|c| ChainFact { line: s.line, ..c }));
    };
    match &s.kind {
        HStmtKind::Let { value, .. } | HStmtKind::Assign { value, .. } | HStmtKind::Compound { value, .. }
        | HStmtKind::Expr(value) | HStmtKind::Raise(value) | HStmtKind::Return(Some(value)) => own(value, out),
        HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
            for step in &place.path {
                if let Step::Index { index, .. } | Step::Key(index) = step {
                    own(index, out);
                }
            }
            own(value, out);
        }
        HStmtKind::If { cond, then, els } => {
            own(cond, out);
            block(then, out);
            if let Some(b) = els {
                block(b, out);
            }
        }
        HStmtKind::While { cond, body } => {
            own(cond, out);
            block(body, out);
        }
        HStmtKind::ForRange { start, end, body, .. } => {
            own(start, out);
            own(end, out);
            block(body, out);
        }
        HStmtKind::ForArray { arr, body, .. } => {
            own(arr, out);
            block(body, out);
        }
        HStmtKind::IfLet { value, then, els, .. } => {
            own(value, out);
            block(then, out);
            if let Some(b) = els {
                block(b, out);
            }
        }
        HStmtKind::Seq(ss) => ss.iter().for_each(|s| stmt(s, out)),
        HStmtKind::Region { body, .. } => block(body, out),
        HStmtKind::Return(None) | HStmtKind::Break | HStmtKind::Continue => {}
    }
}

fn fact(e: &HExpr) -> Option<ChainFact> {
    let Chain { stages, terminal, .. } = chain(e)?;
    let integer = match &e.kind {
        HExprKind::Each { op: Each::Reduce, arr, init: Some(init), lambda } =>
            e.ty == Ty::Int && crate::semantic::pipeline_reduce(arr, init, lambda).is_some(),
        _ => false,
    };
    let kept = if integer {
        Some(Kept::Integer)
    } else {
        let why_kept = |i: usize, op: &Each, l: &HLambda, nan_ok: bool| {
            let why = pure_in(&l.body, nan_ok).err().or_else(|| (*op == Each::Map && l.body.ty.needs_drop() && !borrowed(&l.body)).then_some(Impure::Counted));
            why.map(|why| Kept::Stage { stage: i, why })
        };
        let strict = stages.iter().enumerate().find_map(|(i, (op, l))| why_kept(i, op, l, false));
        // One loop keeps the stages' failures in order when only one part
        // can fail and every element reaches the end. So a single stage
        // whose only failure is a float comparison meeting NaN can join
        // the loop before `count()` or a float `sum()`, which visit every
        // element and can't fail; never before `any`, `all` or `find`,
        // which stop early and would skip the failure.
        let visits_all_infallibly = matches!(terminal, Terminal::Count) || (matches!(terminal, Terminal::Sum) && e.ty == Ty::Float);
        let nan_only: Vec<usize> = stages.iter().enumerate()
            .filter(|(i, (op, l))| why_kept(*i, op, l, false).is_some() && why_kept(*i, op, l, true).is_none())
            .map(|(i, _)| i).collect();
        let others_pure = stages.iter().enumerate().all(|(i, (op, l))| nan_only.contains(&i) || why_kept(i, op, l, false).is_none());
        if strict.is_some() && visits_all_infallibly && nan_only.len() == 1 && others_pure { None } else { strict }
    };
    Some(ChainFact {
        address: e as *const HExpr as usize, line: 0, stages: stages.iter().map(|(op, _)| *op).collect(),
        stage_addresses: stage_addresses(e), terminal, kept,
    })
}

/// The addresses of the stages under the terminal `e`, first to last.
fn stage_addresses(e: &HExpr) -> Vec<usize> {
    let mut source = match &e.kind {
        HExprKind::Builtin(_, args) => &args[0],
        HExprKind::Each { arr, .. } => &**arr,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    while let HExprKind::Each { op: Each::Filter | Each::Map, arr, init: None, .. } = &source.kind {
        out.push(source as *const HExpr as usize);
        source = arr;
    }
    out.reverse();
    out
}

/// A value read from a binding, or a literal: it needs no count of its own.
fn borrowed(e: &HExpr) -> bool {
    match &e.kind {
        HExprKind::Local(_) | HExprKind::Str(_) => true,
        HExprKind::Field(x, _) => borrowed(x),
        _ => false,
    }
}

fn scalar(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Str)
}

/// Whether evaluating `e` can't fail, panic, allocate, call or change
/// anything; float ordering comparisons, which panic on NaN, are taken as
/// pure when `nan_ok`.
fn pure_in(e: &HExpr, nan_ok: bool) -> Result<(), Impure> {
    let pure = |x: &HExpr| pure_in(x, nan_ok);
    match &e.kind {
        HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_) | HExprKind::Local(_) => Ok(()),
        HExprKind::Field(x, _) | HExprKind::Not(x) | HExprKind::FloatNeg(x) | HExprKind::BitNot(x) => pure(x),
        HExprKind::And(a, b) | HExprKind::Or(a, b) => pure(a).and(pure(b)),
        // An ordering comparison of floats panics on NaN (`fc_flt` and the
        // rest); `==` and `!=` don't.
        HExprKind::Cmp(Cmp::Lt | Cmp::Le | Cmp::Gt | Cmp::Ge, a, _) if matches!(a.ty, Ty::Float) && !nan_ok => Err(Impure::Fails("a float comparison")),
        HExprKind::Cmp(_, a, b) if scalar(&a.ty) => pure(a).and(pure(b)),
        HExprKind::Cmp(..) => Err(Impure::Calls),
        HExprKind::IfElse(c, a, b) => pure(c).and(pure(a)).and(pure(b)),
        HExprKind::Arith(op, a, b) => {
            match op {
                Arith::FloatAdd | Arith::FloatSub | Arith::FloatMul | Arith::FloatDiv
                | Arith::BitAnd | Arith::BitOr | Arith::BitXor => {}
                Arith::IntAdd => return Err(Impure::Fails("+")),
                Arith::IntSub => return Err(Impure::Fails("-")),
                Arith::IntMul => return Err(Impure::Fails("*")),
                Arith::IntDivFloat => return Err(Impure::Fails("/")),
                Arith::IntDiv => return Err(Impure::Fails("//")),
                Arith::IntMod => return Err(Impure::Fails("%")),
                Arith::Shl => return Err(Impure::Fails("<<")),
                Arith::Shr => return Err(Impure::Fails(">>")),
            }
            pure(a).and(pure(b))
        }
        HExprKind::IntNeg(_) => Err(Impure::Fails("-")),
        HExprKind::Index { .. } => Err(Impure::Fails("an index")),
        HExprKind::Key { .. } => Err(Impure::Fails("a key lookup")),
        HExprKind::Try(_) => Err(Impure::Fails("`?`")),
        HExprKind::Builtin(Builtin::Panic, _) => Err(Impure::Fails("`panic`")),
        HExprKind::Builtin(Builtin::ArrCount, args) => pure(&args[0]),
        HExprKind::Builtin(Builtin::IntTo, _) => Err(Impure::Fails("a conversion")),
        HExprKind::Call(..) | HExprKind::ExternCall(..) | HExprKind::CallParam(..) | HExprKind::CallFn(..)
        | HExprKind::Inline { .. } => Err(Impure::Calls),
        HExprKind::Interp(_) | HExprKind::Array(_) | HExprKind::Map(_) | HExprKind::Tuple(_) | HExprKind::Record { .. }
        | HExprKind::Variant { .. } | HExprKind::Each { .. } | HExprKind::Builtin(..) | HExprKind::Push(..)
        | HExprKind::Append(..) | HExprKind::Pop(_) | HExprKind::Truncate(..) | HExprKind::Sort(..) | HExprKind::Remove(..) | HExprKind::WriteBytes { .. } | HExprKind::Lambda(_) | HExprKind::MakeFn(..)
        | HExprKind::LogWrite(_) | HExprKind::ApiDoc(_) => Err(Impure::Allocates),
        _ => Err(Impure::Unproven),
    }
}
