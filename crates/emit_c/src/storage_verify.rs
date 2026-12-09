//! Restricted straight-line resource verifier. Not connected to lowering.
//! Control flow, aliases beyond a single borrow, and calls are not modeled.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Init,
    Read,
    Borrow,
    EndBorrow,
    Mutate,
    Move,
    Drop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Empty,
    Unique,
    Borrowed,
    Consumed,
}

fn verify(events: &[Event]) -> bool {
    use Event::*;
    use State::*;
    let mut state = Empty;
    for event in events {
        state = match (state, *event) {
            (Empty, Init) => Unique,
            (Unique, Read | Mutate) => Unique,
            (Unique, Borrow) => Borrowed,
            (Borrowed, Read) => Borrowed,
            (Borrowed, EndBorrow) => Unique,
            (Unique, Move | Drop) => Consumed,
            _ => return false,
        };
    }
    matches!(state, Empty | Consumed)
}

#[cfg(test)]
mod tests {
    use super::{Event::*, verify};

    #[test]
    fn accepts_complete_lifetimes() {
        assert!(verify(&[]));
        assert!(verify(&[Init, Borrow, Read, EndBorrow, Mutate, Drop]));
        assert!(verify(&[Init, Move]));
    }

    #[test]
    fn rejects_invalid_transitions() {
        for events in [
            &[Read][..],
            &[Init],
            &[Init, Drop, Drop],
            &[Init, Move, Read],
            &[Init, Borrow, Mutate, EndBorrow, Drop],
            &[Init, Borrow, Drop],
            &[Init, Borrow, Move],
            &[Init, Borrow, Borrow],
            &[Init, EndBorrow, Drop],
            &[Init, Init, Drop],
        ] {
            assert!(!verify(events), "{events:?}");
        }
    }
}

// A deliberately narrow HIR adapter: a freshly constructed scalar array
// immediately returned from a non-failing function. This is a candidate
// ownership transfer, not a proof of general uniqueness or a lowering.
fn fresh_array_return(f: &fastc_check::hir::HFn) -> Option<fastc_check::hir::LocalId> {
    use fastc_check::hir::{HExprKind, HStmtKind, LocalKind, Ty};
    if f.errs.is_some() {
        return None;
    }
    let [decl, ret] = f.body.stmts.as_slice() else {
        return None;
    };
    let HStmtKind::Let { local, value } = &decl.kind else {
        return None;
    };
    let HStmtKind::Return(Some(result)) = &ret.kind else {
        return None;
    };
    let binding = f.locals.get(*local)?;
    let Ty::Array(element) = &binding.ty else {
        return None;
    };
    let HExprKind::Array(items) = &value.kind else {
        return None;
    };
    if binding.kind != LocalKind::Var
        || binding.mutable
        || f.params.contains(local)
        || value.ty != binding.ty
        || result.ty != binding.ty
        || f.ret != binding.ty
        || **element != Ty::Int
        || !items.iter().all(|item| item.ty == Ty::Int && matches!(&item.kind, HExprKind::Int(_)))
        || !matches!(&result.kind, HExprKind::Local(id) if id == local)
    {
        return None;
    }
    verify(&[Event::Init, Event::Move]).then_some(*local)
}

#[test]
fn typed_return_candidate() {
    use fastc_check::hir::*;
    let ty = Ty::Array(Box::new(Ty::Int));
    let mut f = HFn {
        name: "candidate".into(),
        instance: 0,
        params: vec![],
        ret: ty.clone(),
        errs: None,
        locals: vec![Local {
            name: "xs".into(),
            ty: ty.clone(),
            kind: LocalKind::Var,
            mutable: false,
        }],
        body: HBlock {
            stmts: vec![
                HStmt {
                    line: 1,
                    kind: HStmtKind::Let {
                        local: 0,
                        value: HExpr {
                            ty: ty.clone(),
                            kind: HExprKind::Array(vec![HExpr {
                                ty: Ty::Int,
                                kind: HExprKind::Int(42),
                            }]),
                        },
                    },
                },
                HStmt {
                    line: 2,
                    kind: HStmtKind::Return(Some(HExpr {
                        ty,
                        kind: HExprKind::Local(0),
                    })),
                },
            ],
            end_line: 3,
        },
        line: 1,
    };
    assert_eq!(fresh_array_return(&f), Some(0));
    f.locals[0].mutable = true;
    assert_eq!(fresh_array_return(&f), None);
    f.locals[0].mutable = false;
    f.body.stmts.insert(1, f.body.stmts[0].clone());
    assert_eq!(fresh_array_return(&f), None);
}

// Exercise the existing scope ledger before any production lowering changes.
// A transfer must remove exactly one matching cleanup obligation.
fn transfer_cleanup(
    scopes: &mut [Vec<(String, fastc_check::hir::Ty)>],
    name: &str,
    ty: &fastc_check::hir::Ty,
) -> bool {
    let mut found = None;
    for (depth, scope) in scopes.iter().enumerate() {
        for (index, (candidate, candidate_ty)) in scope.iter().enumerate() {
            if candidate == name {
                if candidate_ty != ty || found.is_some() {
                    return false;
                }
                found = Some((depth, index));
            }
        }
    }
    let Some((depth, index)) = found else {
        return false;
    };
    scopes[depth].remove(index);
    true
}

#[test]
fn transfer_preserves_other_cleanup_obligations() {
    use fastc_check::hir::Ty;
    let ty = Ty::Array(Box::new(Ty::Int));
    let mut scopes = vec![
        vec![("other".into(), Ty::Str)],
        vec![("xs".into(), ty.clone()), ("later".into(), Ty::Str)],
    ];
    let original = scopes.clone();
    assert!(!transfer_cleanup(&mut scopes, "xs", &Ty::Str));
    assert_eq!(scopes, original);
    assert!(transfer_cleanup(&mut scopes, "xs", &ty));
    assert_eq!(scopes[0], original[0]);
    assert_eq!(scopes[1], vec![("later".into(), Ty::Str)]);
    assert!(!transfer_cleanup(&mut scopes, "xs", &ty));
    let mut duplicate = vec![vec![("xs".into(), ty.clone()), ("xs".into(), ty.clone())]];
    let before = duplicate.clone();
    assert!(!transfer_cleanup(&mut duplicate, "xs", &ty));
    assert_eq!(duplicate, before);
}
