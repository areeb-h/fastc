//! Restricted straight-line resource verifier and opt-in return-transfer proof.
//! Control flow, aliases beyond a single borrow, and calls are not modeled.

#[cfg(test)]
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

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Empty,
    Unique,
    Borrowed,
    Consumed,
}

#[cfg(test)]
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
// ownership transfer, not a proof of general uniqueness.
pub(crate) fn fresh_array_return(f: &fastc_check::hir::HFn) -> Option<fastc_check::hir::LocalId> {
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
    Some(*local)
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
    f.errs = Some(vec![]);
    assert_eq!(fresh_array_return(&f), None);
    f.errs = None;
    f.locals[0].mutable = true;
    assert_eq!(fresh_array_return(&f), None);
    f.locals[0].mutable = false;
    f.body.stmts.insert(1, f.body.stmts[0].clone());
    assert_eq!(fresh_array_return(&f), None);
}

// Use the existing scope ledger for the restricted return lowering.
// A transfer must remove exactly one matching cleanup obligation.
pub(crate) fn transfer_cleanup(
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
    assert!(!transfer_cleanup(&mut scopes, "missing", &ty));
    assert_eq!(scopes, original);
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

#[cfg(test)]
mod lowering_tests {
    use super::*;
    use fastc_check::hir::HProgram;
    use fastc_syntax::SourceFile;

    fn program(function: &str) -> HProgram {
        let source = format!("{function}\nfn main() {{}}\n");
        let file = SourceFile::new("transfer.fc", source.clone());
        let (ast, errors) = fastc_syntax::parse(&source);
        assert!(errors.is_empty(), "{errors:?}");
        fastc_check::check(&ast, &file).expect("valid test program")
    }

    #[test]
    fn lowering_removes_only_the_proven_return_pair() {
        for items in ["1, 2, 3", "", "9223372036854775807"] {
            let p = program(&format!("fn candidate() -> [int] {{\nxs: [int] = [{items}]\nreturn xs\n}}"));
            assert_eq!(fresh_array_return(&p.fns[0]), Some(0));
            let canonical = crate::emit(&p, "transfer.fc");
            assert_eq!(canonical, crate::emit_with_storage(&p, "transfer.fc", false, false));
            assert!(canonical.contains("fc_arr_retain(xs_0)"));
            assert!(canonical.contains("fc_arr_release(xs_0)"));
            for layout in [false, true] {
                let moved = crate::emit_with_storage(&p, "transfer.fc", layout, true);
                assert!(!moved.contains("fc_arr_retain(xs_0)"));
                assert!(!moved.contains("fc_arr_release(xs_0)"));
                // All other emitted operations, including allocation, are identical.
                let expected = canonical.replace("fc_arr_retain(xs_0)", "xs_0")
                    .replace("    fc_arr_release(xs_0);\n", "");
                assert_eq!(moved, expected);
            }
        }
    }

    #[test]
    fn unsupported_functions_keep_canonical_lowering() {
        for function in [
            "fn candidate() -> [int] {\nmut xs = [1]\nreturn xs\n}",
            "fn candidate(xs: [int]) -> [int] {\nreturn xs\n}",
            "fn candidate() -> [str] {\nxs = [\"a\"]\nreturn xs\n}",
            "fn candidate(n: int) -> [int] {\nxs = [n]\nreturn xs\n}",
            "fn candidate() -> [int] {\nxs = [1]\nys = xs\nreturn ys\n}",
            "fn candidate() -> [int] {\nxs = [1]\nprint(xs)\nreturn xs\n}",
            "fn candidate(flag: bool) -> [int] {\nxs = [1]\nif flag { return xs }\nreturn xs\n}",
            "fn candidate() -> [[int]] {\nxs = [[1]]\nreturn xs\n}",
        ] {
            let p = program(function);
            assert_eq!(fresh_array_return(&p.fns[0]), None, "{function}");
            for layout in [false, true] {
                assert_eq!(crate::emit_with_storage(&p, "transfer.fc", layout, true),
                    crate::emit_with_layout(&p, "transfer.fc", layout), "{function}");
            }
        }
    }
}
