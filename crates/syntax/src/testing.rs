//! Tests as functions (ADR 0052). Programs leave tests out; `fastc test`
//! and `fastc check` add them to the entry file as functions no source can
//! name, in order, so test `i` is the function `test_function(i)`.

use crate::ast::{Block, Fails, FnBody, FnDecl, Program};

const PREFIX: &str = "__test_";

pub fn test_function(index: usize) -> String {
    format!("{PREFIX}{index}")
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

/// Adds each test as a function that may fail with any error, and an empty
/// `main` to a file of only tests.
pub fn include(prog: &mut Program) {
    if prog.tests.is_empty() {
        return;
    }
    for (i, t) in prog.tests.iter().enumerate() {
        prog.fns.push(FnDecl {
            generics: Vec::new(),
            synchronous: false,
            asynchronous: false,
            name: test_function(i),
            name_span: t.name_span,
            params: Vec::new(),
            ret: None,
            fails: Some(Fails { errs: Vec::new(), span: t.name_span }),
            body: FnBody::Block(t.body.clone()),
            builtin: None,
            span: t.span,
        });
    }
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
