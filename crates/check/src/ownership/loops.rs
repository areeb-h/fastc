//! Loops that need no snapshot (ADR 0067, O2). `for x in e` snapshots
//! the array so the loop sees it as it was. The snapshot is unnecessary
//! when the block the loop reads provably stays live and unchanged: `e`
//! is a binding, or a field path from one, that holds a counted
//! reference (a local's own, a parameter's caller's); nothing in the body
//! writes that binding, which is the only way to drop its reference or to
//! change the block in place (any other holder has a count of its own and
//! copies first); and the body makes no call that may invalidate storage.
use crate::hir::*;
use crate::visit::by_ref::{walk_expr, Node as Walked};

/// Why a loop keeps its snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    /// It reads something other than a binding or a field path from one.
    NotABinding,
    /// The body writes the binding, at this line.
    Written(usize),
    /// The body calls C, at this line.
    CallsC(usize),
    /// The body calls this function, which may invalidate storage, at this line.
    MayInvalidate(String, usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopFact {
    /// The statement's position in a pre-order walk of the body.
    pub stmt: usize,
    pub line: usize,
    /// The statement's address in the analysed program. The emitter looks
    /// loops up by it, within the same borrow of that program, so a fact
    /// can't be applied to other HIR.
    pub address: usize,
    /// The binding the loop reads from.
    pub binding: Option<LocalId>,
    /// `None` when the snapshot is unnecessary.
    pub keep: Option<Keep>,
}

impl LoopFact {
    pub fn needs_snapshot(&self) -> bool {
        self.keep.is_some()
    }
}

/// The binding at the root of `e`, when `e` is one or a field path from one.
pub fn root_binding(e: &HExpr) -> Option<LocalId> {
    match &e.kind {
        HExprKind::Local(id) => Some(*id),
        HExprKind::Field(base, _) => root_binding(base),
        _ => None,
    }
}

pub(super) fn fact(prog: &HProgram, invalidates: &[bool], stmt: usize, s: &HStmt) -> LoopFact {
    let HStmtKind::ForArray { arr, body, .. } = &s.kind else { unreachable!("not an array loop") };
    let binding = root_binding(arr);
    let keep = match binding {
        None => Some(Keep::NotABinding),
        Some(b) => {
            let mut scan = Scan { prog, invalidates, binding: b, found: None };
            scan.block(body);
            scan.found
        }
    };
    LoopFact { stmt, line: s.line, address: s as *const HStmt as usize, binding, keep }
}

struct Scan<'a> {
    prog: &'a HProgram,
    invalidates: &'a [bool],
    binding: LocalId,
    /// The earliest reason found, by line.
    found: Option<Keep>,
}

fn line_of(k: &Keep) -> usize {
    match k {
        Keep::NotABinding => 0,
        Keep::Written(l) | Keep::CallsC(l) | Keep::MayInvalidate(_, l) => *l,
    }
}

impl Scan<'_> {
    fn note(&mut self, k: Keep) {
        if self.found.as_ref().is_none_or(|f| line_of(&k) < line_of(f)) {
            self.found = Some(k);
        }
    }

    fn block(&mut self, b: &HBlock) {
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    /// The statement itself, its own expressions at its line, then the
    /// statements nested in it.
    fn stmt(&mut self, s: &HStmt) {
        let b = self.binding;
        let writes = match &s.kind {
            HStmtKind::Let { local, .. } | HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }
            | HStmtKind::IfLet { local, .. } => *local == b,
            HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. } => place.local == b,
            HStmtKind::ForRange { var, .. } | HStmtKind::ForArray { var, .. } => *var == Some(b),
            _ => false,
        };
        if writes {
            self.note(Keep::Written(s.line));
        }
        let mut own: Vec<&HExpr> = Vec::new();
        let mut blocks: Vec<&HBlock> = Vec::new();
        match &s.kind {
            HStmtKind::Let { value, .. } | HStmtKind::Assign { value, .. } | HStmtKind::Compound { value, .. }
            | HStmtKind::Expr(value) | HStmtKind::Raise(value) | HStmtKind::Return(Some(value)) => own.push(value),
            HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
                own.push(value);
                own.extend(place.path.iter().filter_map(|step| match step {
                    Step::Index { index, .. } | Step::Key(index) => Some(index),
                    Step::Field(_) => None,
                }));
            }
            HStmtKind::If { cond, then, els } | HStmtKind::IfLet { value: cond, then, els, .. } => {
                own.push(cond);
                blocks.push(then);
                blocks.extend(els);
            }
            HStmtKind::While { cond, body } => {
                own.push(cond);
                blocks.push(body);
            }
            HStmtKind::ForRange { start, end, body, .. } => {
                own.extend([start, end]);
                blocks.push(body);
            }
            HStmtKind::ForArray { arr, body, .. } => {
                own.push(arr);
                blocks.push(body);
            }
            HStmtKind::Seq(ss) => ss.iter().for_each(|s| self.stmt(s)),
            HStmtKind::Region { body, .. } => blocks.push(body),
            HStmtKind::Return(None) | HStmtKind::Break | HStmtKind::Continue => {}
        }
        for e in own {
            self.expr(e, s.line);
        }
        for blk in blocks {
            self.block(blk);
        }
    }

    /// Everything inside one statement's expression. A statement nested in
    /// an expression (a `catch` that jumps) is checked at its own line.
    fn expr(&mut self, e: &HExpr, line: usize) {
        let b = self.binding;
        let mut found = Vec::new();
        walk_expr(e, &mut |n| match n {
            Walked::Expr(x) => match &x.kind {
                HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _) | HExprKind::Remove(p, _)
                | HExprKind::WriteBytes { place: p, .. } if p.local == b => {
                    found.push(Keep::Written(line));
                }
                HExprKind::Inline { binds, .. } if binds.iter().any(|(id, _)| *id == b) => found.push(Keep::Written(line)),
                HExprKind::Catch { bind: Some(id), .. } if *id == b => found.push(Keep::Written(line)),
                HExprKind::ExternCall(x, args) if !crate::hir::reaches_no_values(self.prog, *x, args) => found.push(Keep::CallsC(line)),
                HExprKind::CallFn(..) | HExprKind::CallParam(..) => found.push(Keep::MayInvalidate("a function value".into(), line)),
                HExprKind::Call(g, args) if crate::hir::mut_args(self.prog, *g, args).any(|(_, id)| id == b) => {
                    found.push(Keep::Written(line));
                }
                HExprKind::Call(g, _) if self.invalidates.get(*g).copied().unwrap_or(true) => {
                    found.push(Keep::MayInvalidate(super::dump::function_name(&self.prog.fns[*g]), line));
                }
                _ => {}
            },
            Walked::Stmt(s) => {
                let mut inner = Scan { prog: self.prog, invalidates: self.invalidates, binding: b, found: None };
                inner.stmt(s);
                found.extend(inner.found);
            }
        });
        for k in found {
            self.note(k);
        }
    }
}
