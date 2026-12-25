//! The rule by which the checker's self-hosting dumps skip a whole file
//! (ADR 0097 section 5), shared by `decls_dump.rs` and `bodies_dump.rs`.

use fastc_syntax::ast::Program;

/// Why a file is outside SH4a, checked in this order.
pub fn skip(prog: &Program, imports: usize, exports: usize, diagnostics: usize) -> Option<&'static str> {
    if !prog.views.is_empty() {
        return Some("view");
    }
    if imports + exports > 0 {
        return Some("module");
    }
    if diagnostics > 0 {
        return Some("syntax");
    }
    if !prog.externs.is_empty() {
        return Some("extern");
    }
    if prog.database.is_some() || !prog.predicates.is_empty() {
        return Some("database");
    }
    // Constants (ADR 0116) are outside SH4 so far.
    if !prog.consts.is_empty() {
        return Some("constant");
    }
    if prog.types.iter().any(|t| matches!(t.body, fastc_syntax::ast::TypeBody::Interface(_))) {
        return Some("interface");
    }
    // Operator constraints (ADR 0120) are interfaces the compiler declares,
    // outside SH4 so far like the declared ones.
    let operator = |ps: &[fastc_syntax::ast::TypeParam]| ps.iter().flat_map(|p| &p.bounds)
        .any(|(b, _)| ["Add", "Sub", "Mul", "Div", "Rem", "Neg"].contains(&b.as_str()));
    if prog.fns.iter().any(|f| operator(&f.generics)) || prog.types.iter().any(|t| operator(&t.generics)) {
        return Some("operator");
    }
    if prog.fns.iter().any(|f| f.builtin.is_some()) || prog.types.iter().any(|t| t.builtin.is_some()) {
        return Some("builtin");
    }
    let a = |t: &fastc_syntax::ast::TypeDecl| {
        let x = &t.access;
        x.sealed.is_some() || x.opaque.is_some() || x.literal.is_some() || x.without.is_some() || x.layout.is_some() || x.table.is_some() || !t.json.is_empty()
    };
    if prog.types.iter().any(a) {
        return Some("clause");
    }
    None
}

/// Decimals (ADR 0086) are outside SH4 so far: any mention of the type,
/// `.to_decimal`, or a literal with a `d`. Checked after `skip`.
pub fn decimals(src: &str) -> Option<&'static str> {
    let literal = || fastc_syntax::lexer::lex(src, 0).0.iter().any(|t| matches!(t.tok, fastc_syntax::lexer::Tok::Float(_, x) if x.suffix));
    (src.contains("decimal") || literal()).then_some("decimal")
}
