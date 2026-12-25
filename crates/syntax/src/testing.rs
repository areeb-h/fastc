//! Tests as functions (ADR 0052). Programs leave tests out; `fastc test`
//! and `fastc check` add them to the entry file as functions no source can
//! name, in order, so run `i` of `runs` is the function `test_function(i)`.

use crate::ast::{Block, Expr, ExprKind, Fails, FnBody, FnDecl, PatKind, Program, Stmt, StmtKind, TestDecl};

mod property;
pub use property::{is_property_function, property_function, property_import};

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

/// Whether `name` is a function `include` adds: a test, or a property a
/// test calls.
pub fn is_test_function(name: &str) -> bool {
    test_index(name).is_some() || is_property_function(name)
}

/// Whether `name` is what an `assert` binds a side holding a call to.
pub fn is_assert_side(name: &str) -> bool {
    [crate::parser::ASSERT_LEFT, crate::parser::ASSERT_RIGHT].contains(&name)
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
/// its row, typed with all the test's rows, then runs the body; a test
/// with parameters calls its property with generated arguments.
pub fn include(prog: &mut Program) {
    if prog.tests.is_empty() {
        return;
    }
    for (i, (test, case)) in runs(&prog.tests).into_iter().enumerate() {
        let t = &prog.tests[test];
        let body = match (&t.cases, case) {
            (Some(c), Some(k)) => {
                let span = c.items[k].span;
                let value = Expr { kind: ExprKind::CaseRow { rows: c.items.clone(), index: k }, span };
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
            _ if !t.params.is_empty() => {
                prog.fns.push(property::property(test, t));
                property::driver(test, t)
            }
            _ => t.body.clone(),
        };
        prog.fns.push(test_fn(test_function(i), t, body));
    }
    let span = prog.tests[0].name_span;
    add_main(prog, span);
}

/// An empty `main`, at `span`, for a file of only tests.
pub fn add_main(prog: &mut Program, span: crate::diag::Span) {
    if !prog.fns.iter().any(|f| f.name == "main") {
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
fn test_fn(name: String, t: &TestDecl, body: Block) -> FnDecl {
    FnDecl {
        generics: Vec::new(),
        synchronous: false,
        asynchronous: false,
        name,
        name_span: t.name_span,
        params: Vec::new(),
        ret: None,
        fails: Some(Fails { errs: Vec::new(), span: t.name_span }),
        body: FnBody::Block(body),
        builtin: None,
        span: t.span,
    }
}
