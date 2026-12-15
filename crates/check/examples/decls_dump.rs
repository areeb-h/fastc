//! Self-hosting reference dump for the checker's declarations (ADR 0096,
//! SH4a), in the form `compiler/decls_dump.fc` prints for the port
//! written in Fastc. `scripts/self-host-decls.sh` compares the two. Not
//! a public command.
//!
//! For each file named: `== PATH`, then `skip REASON` for a file outside
//! the sub-slice (decided from the parsed declarations, by the rule
//! `decls_dump.fc` also follows), or the type table, the signatures, the
//! overload groups and the collection diagnostics.

use fastc_syntax::ast::Program;
use fastc_syntax::parser::parse_module;
use fastc_syntax::SourceFile;

/// Why a file is outside SH4a, checked in this order.
fn skip(prog: &Program, imports: usize, exports: usize, diagnostics: usize) -> Option<&'static str> {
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
    if prog.types.iter().any(|t| matches!(t.body, fastc_syntax::ast::TypeBody::Interface(_))) {
        return Some("interface");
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

fn main() {
    let mut out = String::new();
    for path in std::env::args().skip(1) {
        out.push_str(&format!("== {path}\n"));
        let Ok(src) = std::fs::read_to_string(&path) else {
            out.push_str("skip unreadable\n");
            continue;
        };
        let (prog, decls, diags) = parse_module(&src);
        if let Some(why) = skip(&prog, decls.imports.len(), decls.exports.len(), diags.len()) {
            out.push_str(&format!("skip {why}\n"));
            continue;
        }
        let file = SourceFile::new(path.clone(), src.clone());
        out.push_str(&fastc_check::selfhost::declarations(&prog, &file));
    }
    print!("{out}");
}
