//! A test with parameters as functions (ADR 0101): the property, its body
//! with the parameters, and the test that calls it with each input's
//! arguments from std.property, which the parser imports for it.

use crate::ast::*;
use crate::diag::Span;
use crate::module_decl::{ImportDecl, ImportSelection, ModuleDeclarations};
use crate::module_path::ModulePath;

/// What the generated import binds std.property to: a name no program
/// writes, so `property` stays free for its variables and modules.
const MODULE: &str = "__std_property";
const PROPERTY: &str = "__property_";
const COUNT: &str = "__property_count";
const SKIPPED: &str = "__property_skipped";
const INPUT: &str = "__property_input";

pub fn property_function(test: usize) -> String {
    format!("{PROPERTY}{test}")
}

pub fn is_property_function(name: &str) -> bool {
    let name = match name.strip_prefix("fcmod_") {
        Some(rest) => rest.find('_').map_or(rest, |i| &rest[i + 1..]),
        None => name,
    };
    name.strip_prefix(PROPERTY).is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// Test `index`'s property: its body, then `property.completed()`, so a
/// `return` before the end is a skipped input. It may fail with any error.
pub fn property(index: usize, t: &TestDecl) -> FnDecl {
    let at = t.body.span;
    let mut stmts = t.body.stmts.clone();
    stmts.push(stmt(ExprKind::Method { recv: Box::new(name(MODULE, at)), name: "completed".into(), name_span: at, targs: Vec::new(), args: Vec::new(), named: Box::new([]) }, at));
    FnDecl {
        generics: Vec::new(),
        synchronous: false,
        asynchronous: false,
        name: property_function(index),
        name_span: t.name_span,
        params: t.params.clone(),
        ret: None,
        fails: Some(Fails { errs: Vec::new(), span: t.name_span }),
        body: FnBody::Block(Block { stmts, span: at }),
        builtin: None,
        span: t.span,
    }
}

/// The test's body: each input's arguments generated, shown when the
/// input is replayed, and the property called with them; skipped inputs
/// counted for `property.finish`.
///
/// ```text
/// __property_count = __std_property.inputs()
/// mut __property_skipped = 0
/// for __property_input in 0..__property_count {
///     if __std_property.runs(__property_input, __property_count) {
///         xs = __std_property.generate[[int]]()
///         if __std_property.replaying() { eprint("input: xs = {xs}") }
///         __property_3(xs)?
///         if __std_property.skipped() { __property_skipped += 1 }
///     }
/// }
/// __std_property.finish(__property_skipped, __property_count)
/// ```
pub fn driver(index: usize, t: &TestDecl) -> Block {
    let at = t.name_span;
    let call = |method: &str, args: Vec<Expr>, targs: Vec<TypeExpr>, span: Span| expr(ExprKind::Method {
        recv: Box::new(name(MODULE, span)), name: method.into(), name_span: span, targs, args, named: Box::new([]),
    }, span);
    let mut each = Vec::new();
    let mut shown = vec![StrPart::Lit("input: ".into())];
    for (k, p) in t.params.iter().enumerate() {
        let span = p.ty.span();
        let value = call("generate", Vec::new(), vec![p.ty.clone()], span);
        each.push(Stmt { kind: StmtKind::Set { name: p.name.clone(), name_span: p.span, value }, span });
        if k > 0 {
            shown.push(StrPart::Lit(", ".into()));
        }
        shown.push(StrPart::Lit(format!("{} = ", p.name)));
        let arg = name(&p.name, p.span);
        let text = match &p.ty {
            TypeExpr::Name(n, _) if n == "str" => call("quoted", vec![arg], Vec::new(), p.span),
            _ => expr(ExprKind::Shown { value: Box::new(arg), must_fail: false }, p.span),
        };
        shown.push(StrPart::Hole(Box::new(text), None));
    }
    let print = expr(ExprKind::Call { name: "eprint".into(), name_span: at, targs: Vec::new(), args: vec![arg(expr(ExprKind::Str(shown), at))] }, at);
    each.push(if_then(call("replaying", Vec::new(), Vec::new(), at), vec![stmt(print.kind, at)], at));
    let args = t.params.iter().map(|p| arg(name(&p.name, p.span))).collect();
    let run = expr(ExprKind::Call { name: property_function(index), name_span: at, targs: Vec::new(), args }, at);
    each.push(stmt(ExprKind::Try(Box::new(run)), at));
    let count = Stmt { kind: StmtKind::Assign { target: name(SKIPPED, at), op: Some(BinOp::Add), value: int(1, at) }, span: at };
    each.push(if_then(call("skipped", Vec::new(), Vec::new(), at), vec![count], at));
    let runs = call("runs", vec![name(INPUT, at), name(COUNT, at)], Vec::new(), at);
    let inputs = expr(ExprKind::Range { start: Box::new(int(0, at)), end: Box::new(name(COUNT, at)), inclusive: false }, at);
    let stmts = vec![
        Stmt { kind: StmtKind::Set { name: COUNT.into(), name_span: at, value: call("inputs", Vec::new(), Vec::new(), at) }, span: at },
        Stmt { kind: StmtKind::Let { name: SKIPPED.into(), name_span: at, mutable: true, ty: None, value: int(0, at) }, span: at },
        Stmt { kind: StmtKind::For { pat: Pat { kind: PatKind::Bind(INPUT.into()), span: at }, iter: inputs, body: Block { stmts: vec![if_then(runs, each, at)], span: at } }, span: at },
        stmt(call("finish", vec![name(SKIPPED, at), name(COUNT, at)], Vec::new(), at).kind, at),
    ];
    Block { stmts, span: t.body.span }
}

fn expr(kind: ExprKind, span: Span) -> Expr {
    Expr { kind, span }
}

fn stmt(kind: ExprKind, span: Span) -> Stmt {
    Stmt { kind: StmtKind::Expr(expr(kind, span)), span }
}

fn name(n: &str, span: Span) -> Expr {
    expr(ExprKind::Name(n.into()), span)
}

fn int(n: i128, span: Span) -> Expr {
    expr(ExprKind::Int(n), span)
}

fn arg(value: Expr) -> Arg {
    Arg { label: None, spread: false, value }
}

fn if_then(cond: Expr, stmts: Vec<Stmt>, span: Span) -> Stmt {
    Stmt { kind: StmtKind::If { cond, then: Block { stmts, span }, els: None }, span }
}

/// `import std.property` for a file whose tests have parameters (ADR
/// 0101): the generated tests call it. An empty span marks the import as
/// generated, as view expansion's `std.html` is.
pub fn property_import(prog: &Program, modules: &mut ModuleDeclarations) {
    let Some(t) = prog.tests.iter().find(|t| !t.params.is_empty()) else { return };
    let imported = modules.imports.iter().any(|i| match &i.selection {
        ImportSelection::Module => i.path.qualified() == "std.property",
        ImportSelection::Names(names) => i.path.qualified() == "std" && names.iter().any(|n| n.name == "property"),
    });
    if !imported {
        let at = t.span.start as usize;
        let path = ModulePath::parse("std.property").expect("valid std path");
        modules.imports.push(ImportDecl { path, selection: ImportSelection::Module, span: Span::new(at, at), alias: Some((MODULE.into(), Span::new(at, at))) });
    }
}
