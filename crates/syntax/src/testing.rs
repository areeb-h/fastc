//! Tests as functions (ADR 0052). Programs leave tests out; `fastc test`
//! and `fastc check` add them to the entry file as functions no source can
//! name, in order, so run `i` of `runs` is the function `test_function(i)`.

use crate::ast::{Block, Expr, ExprKind, Fails, FnBody, FnDecl, PatKind, Program, Stmt, StmtKind, TestDecl};

const PREFIX: &str = "__test_";

pub fn test_function(index: usize) -> String {
    format!("{PREFIX}{index}")
}

/// What `fastc test` runs as one process each, in order: every test, and
/// a test with cases once per case (ADR 0093 T3), as (test, case) indexes.
pub fn runs(tests: &[TestDecl]) -> Vec<(usize, Option<usize>)> {
    tests.iter().enumerate().flat_map(|(i, t)| match &t.cases {
        None => vec![(i, None)],
        Some(c) => (0..c.items.len()).map(|k| (i, Some(k))).collect(),
    }).collect()
}

pub fn is_test_function(name: &str) -> bool {
    test_index(name).is_some()
}

/// Which test a function is, under its own name or the one module
/// compilation gives it (`fcmod_<path>___test_3`).
pub fn test_index(name: &str) -> Option<usize> {
    let name = match name.strip_prefix("fcmod_") {
        Some(rest) => &rest[rest.find('_')? + 1..],
        None => name,
    };
    let digits = name.strip_prefix(PREFIX)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Adds each run as a function that may fail with any error, and an empty
/// `main` to a file of only tests. A case's function binds the pattern to
/// its element, then runs the body; one function, never called, holds each
/// test's cases as the array they were written as, so they share a type.
pub fn include(prog: &mut Program) {
    if prog.tests.is_empty() {
        return;
    }
    for (i, (test, case)) in runs(&prog.tests).into_iter().enumerate() {
        let t = &prog.tests[test];
        let body = match (&t.cases, case) {
            (Some(c), Some(k)) => {
                let value = c.items[k].clone();
                let span = value.span;
                let bind = match &c.pat.kind {
                    PatKind::Bind(name) => StmtKind::Set { name: name.clone(), name_span: c.pat.span, value },
                    // As the parser reads `_ = value`.
                    PatKind::Wild => StmtKind::Set { name: "_".into(), name_span: c.pat.span, value },
                    _ => StmtKind::Destructure { pat: c.pat.clone(), value, mutable: false },
                };
                let mut stmts = vec![Stmt { kind: bind, span }];
                stmts.extend(t.body.stmts.iter().cloned());
                Block { stmts, span: t.body.span }
            }
            _ => t.body.clone(),
        };
        prog.fns.push(test_fn(test_function(i), t, body, true));
    }
    let lists: Vec<FnDecl> = prog.tests.iter().enumerate().filter_map(|(i, t)| {
        let c = t.cases.as_ref()?;
        let list = Expr { kind: ExprKind::Array(c.items.clone()), span: c.span };
        let keep = Stmt { kind: StmtKind::Set { name: "_cases".into(), name_span: c.span, value: list }, span: c.span };
        Some(test_fn(format!("__cases_{i}"), t, Block { stmts: vec![keep], span: c.span }, false))
    }).collect();
    prog.fns.extend(lists);
    if !prog.fns.iter().any(|f| f.name == "main") {
        let span = prog.tests[0].name_span;
        prog.fns.push(FnDecl {
            generics: Vec::new(),
            synchronous: false,
            asynchronous: false,
            name: "main".into(),
            name_span: span,
            params: Vec::new(),
            ret: None,
            fails: None,
            body: FnBody::Block(Block { stmts: Vec::new(), span }),
            builtin: None,
            span,
        });
    }
}

/// A function at the test's place; a test function may fail with any error.
fn test_fn(name: String, t: &TestDecl, body: Block, test: bool) -> FnDecl {
    FnDecl {
        generics: Vec::new(),
        synchronous: false,
        asynchronous: false,
        name,
        name_span: t.name_span,
        params: Vec::new(),
        ret: None,
        fails: test.then(|| Fails { errs: Vec::new(), span: t.name_span }),
        body: FnBody::Block(body),
        builtin: None,
        span: t.span,
    }
}
