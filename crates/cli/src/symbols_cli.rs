//! Read-only semantic projection from checked HIR, not source heuristics.
use fastc_check::hir::{HProgram, Ty};

pub(crate) fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                use std::fmt::Write;
                write!(out, "\\u{:04x}", c as u32).unwrap();
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fields<'a>(items: impl Iterator<Item = (&'a str, &'a Ty)>) -> String {
    items.map(|(name, ty)| format!("{{\"name\":{},\"type\":{}}}", quote(name), quote(&ty.name())))
        .collect::<Vec<_>>().join(",")
}

fn projection(p: &HProgram, include_locals: bool, tests: &str) -> String {
    let functions = p.fns.iter().filter(|f| f.instance == 0 && !fastc_syntax::testing::is_test_function(&f.name) && !fastc_syntax::defaults::is_default_function(&f.name)).map(|f| {
        let params = f.params.iter().map(|&i| format!("{{\"name\":{},\"type\":{},\"borrow\":{},\"mut\":{}}}",
            quote(&f.locals[i].name), quote(&f.locals[i].ty.name()), f.locals[i].borrow.is_some(), f.locals[i].by_ref)).collect::<Vec<_>>().join(",");
        let errors = f.errs.as_ref().map_or_else(|| "null".into(), |es| format!("[{}]", es.iter().map(|e| quote(&e.name())).collect::<Vec<_>>().join(",")));
        let locals = if include_locals {
            let regions = region_of_locals(f);
            let entries = f.locals.iter().enumerate().map(|(id, l)| {
                let kind = match l.kind {
                    fastc_check::hir::LocalKind::Param => "parameter",
                    fastc_check::hir::LocalKind::Var => "variable",
                    fastc_check::hir::LocalKind::LoopVar => "loop",
                    fastc_check::hir::LocalKind::Pattern => "pattern",
                    fastc_check::hir::LocalKind::Caught => "caught",
                };
                let region = regions.get(&id).map_or_else(|| "null".to_string(), |r| quote(r));
                format!("{{\"id\":{id},\"name\":{},\"type\":{},\"kind\":{},\"mutable\":{},\"region\":{region}}}", quote(&l.name), quote(&l.ty.name()), quote(kind), l.mutable)
            }).collect::<Vec<_>>().join(",");
            format!(",\"locals\":[{entries}]")
        } else { String::new() };
        format!("{{\"name\":{},\"line\":{},\"parameters\":[{}],\"return\":{},\"errors\":{}{locals}}}", quote(&f.name), f.line, params, quote(&f.ret.name()), errors)
    }).collect::<Vec<_>>().join(",");
    let types = p.types.iter().map(|t| {
        let variants = t.variants.iter().map(|v| format!("{{\"name\":{},\"fields\":[{}]}}", quote(&v.name), fields(v.fields.iter().map(|(n,t)| (n.as_str(),t))))).collect::<Vec<_>>().join(",");
        format!("{{\"name\":{},\"sum\":{},\"variants\":[{}]}}", quote(&t.name), t.sum, variants)
    }).collect::<Vec<_>>().join(",");
    format!("{{\"schema\":\"fastc.symbols.v1\",\"functions\":[{functions}],\"types\":[{types}],\"tests\":[{tests}]}}")
}

// A portable change detector, not a cryptographic identity or authorization token.
fn revision(src: &str) -> String {
    let hash = src.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{hash:016x}:{}", src.len())
}

fn failure(status: &str, code: &str) {
    println!("{{\"schema\":\"fastc.symbols.v1\",\"status\":{},\"error_code\":{}}}", quote(status), quote(code));
}

pub fn run(args: &[String]) -> i32 {
    let (file, flag, include_locals) = match args {
        [file, flag] => (file, flag, false),
        [file, flag, locals] if locals == "--locals" => (file, flag, true),
        _ => { failure("invocation_error", "FC_INVALID_SYMBOLS_ARGUMENTS"); return 2; }
    };
    if flag != "--json" || file.starts_with('-') {
        failure("invocation_error", "FC_INVALID_SYMBOLS_ARGUMENTS"); return 2;
    }
    let (path, src) = match super::read_source(file) {
        Ok(x) => x,
        Err(_) => { failure("io_error", "FC_SOURCE_READ_FAILED"); return 3; }
    };
    let rev = revision(&src);
    let mut parsed = fastc_syntax::parser::parse_module(&src);
    let tests = parsed.0.tests.iter().map(|t| format!("{{\"name\":{},\"line\":{},\"panics\":{}}}",
        quote(&t.name), 1 + src[..t.name_span.start as usize].matches('\n').count(),
        t.panics.as_deref().map_or_else(|| "null".into(), quote))).collect::<Vec<_>>().join(",");
    fastc_syntax::testing::include(&mut parsed.0);
    if super::has_modules(&parsed) {
        failure("invocation_error", "FC_SYMBOLS_MODULES_UNSUPPORTED"); return 2;
    }
    let sf = fastc_syntax::SourceFile::new(path, src);
    match super::check_parsed(&sf, parsed) {
        Ok(p) => {
            let body = projection(&p, include_locals, &tests);
            println!("{{\"status\":\"ok\",\"revision\":{},{}", quote(&rev), &body[1..]);
            0
        }
        Err(d) => {
            println!("{{\"schema\":\"fastc.symbols.v1\",\"status\":\"source_error\",\"revision\":{},\"diagnostics\":{}}}", quote(&rev), sf.to_json(&d));
            1
        }
    }
}

#[test]
fn revision_detects_source_changes() {
    assert_eq!(revision(""), "fnv1a64:cbf29ce484222325:0");
    assert_eq!(revision("a"), "fnv1a64:af63dc4c8601ec8c:1");
    assert_ne!(revision("a"), revision("b"));
    assert_ne!(revision("a"), revision("a\n"));
}

#[test]
fn symbols_project_checked_types() {
    let src = "type Expense(amount: int)\nfn twice(x: int) -> int = x * 2\nfn main() { print(twice(2)) }\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, false, "");
    assert!(out.contains("\"name\":\"twice\""));
    assert!(out.contains("\"parameters\":[{\"name\":\"x\",\"type\":\"int\",\"borrow\":false,\"mut\":false}]"));
    assert!(out.contains("\"name\":\"Expense\""));
    assert!(out.contains("\"name\":\"amount\",\"type\":\"int\""));
}

/// The innermost region each local is declared in (ADR 0067 O5). The walk
/// reaches inner regions first.
fn region_of_locals(f: &fastc_check::hir::HFn) -> std::collections::HashMap<usize, String> {
    use fastc_check::hir::{HStmt, HStmtKind};
    use fastc_check::visit::by_ref::{walk_block, Node};
    let mut out = std::collections::HashMap::new();
    walk_block(&f.body, &mut |n| {
        let Node::Stmt(HStmt { kind: HStmtKind::Region { name, body, .. }, .. }) = n else { return };
        walk_block(body, &mut |n| match n {
            Node::Stmt(HStmt { kind: HStmtKind::Let { local, .. } | HStmtKind::IfLet { local, .. }, .. })
            | Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(local), .. } | HStmtKind::ForArray { var: Some(local), .. }, .. }) => {
                out.entry(*local).or_insert_with(|| name.clone());
            }
            _ => {}
        });
    });
    out
}

#[test]
fn symbols_mark_locals_declared_in_a_region() {
    let src = "fn main() {\n    mut n = 0\n    region outer {\n        a = [1]\n        region inner {\n            b = [2]\n            n = a.count() + b.count()\n        }\n    }\n    print(n)\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    let out = projection(&p, true, "");
    assert!(out.contains("\"name\":\"n\",\"type\":\"int\",\"kind\":\"variable\",\"mutable\":true,\"region\":null"), "{out}");
    assert!(out.contains("\"name\":\"a\",\"type\":\"[int]\",\"kind\":\"variable\",\"mutable\":false,\"region\":\"outer\""), "{out}");
    assert!(out.contains("\"name\":\"b\",\"type\":\"[int]\",\"kind\":\"variable\",\"mutable\":false,\"region\":\"inner\""), "{out}");
}

#[test]
fn symbols_include_inferred_locals_only_when_requested() {
    let src = "fn main() {\n values = [1, 2]\n mut total = 0\n for x in values { total = total + x }\n print(total)\n}\n";
    let sf = fastc_syntax::SourceFile::new("test.fc", src);
    let p = super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).unwrap_or_else(|_| panic!("fixture must check"));
    assert!(!projection(&p, false, "").contains("\"locals\""));
    let out = projection(&p, true, "");
    assert!(out.contains("\"name\":\"values\",\"type\":\"[int]\",\"kind\":\"variable\",\"mutable\":false"));
    assert!(out.contains("\"name\":\"total\",\"type\":\"int\",\"kind\":\"variable\",\"mutable\":true"));
    assert!(out.contains("\"name\":\"x\",\"type\":\"int\",\"kind\":\"loop\""));
}
