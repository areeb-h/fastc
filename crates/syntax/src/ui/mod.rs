//! Declarative views (docs/ui-design.md, docs/ui-grammar.md): syntax,
//! the versioned web schema, the typed UI IR, lowering to ordinary Fastc,
//! the page enhancement script and agent facts.

pub mod ast;
pub mod client;
pub mod exprs;
pub mod facts;
pub mod ir;
pub mod lower;
pub mod schema;

use std::collections::BTreeSet;

use crate::ast::Program;
use crate::diag::{Diagnostic, Span};
use crate::module_decl::{ImportDecl, ImportSelection, ModuleDeclarations};
use crate::module_path::ModulePath;

/// Resolve a parsed file's views into the UI IR, reporting resolution
/// diagnostics.
pub fn analyze(prog: &Program, diags: &mut Vec<Diagnostic>) -> ir::Module {
    // Functions lowered from these views carry the view's span; they are
    // not clashes when a parsed program is analyzed again.
    let generated = [ir::HANDLER_PREFIX, ir::CLIENT_PREFIX, ir::LOCAL_HANDLER_PREFIX];
    let lowered = |f: &crate::ast::FnDecl| generated.iter().any(|p| f.name.starts_with(p)) || prog.views.iter().any(|v| v.name == f.name && v.span == f.span);
    let taken: BTreeSet<String> = prog.fns.iter().filter(|f| !lowered(f)).map(|f| f.name.clone()).chain(prog.types.iter().map(|t| t.name.clone())).collect();
    ir::resolve(&prog.views, &taken, diags)
}

/// Lower views into functions and import std.html for them. Called by the
/// parser, so every compilation path sees ordinary functions.
pub(crate) fn expand(prog: &mut Program, modules: &mut ModuleDeclarations, diags: &mut Vec<Diagnostic>) {
    if prog.views.is_empty() {
        return;
    }
    let mut found = Vec::new();
    let module = analyze(prog, &mut found);
    let failed = !found.is_empty();
    diags.extend(found);
    if failed {
        return;
    }
    for v in &module.views {
        prog.fns.extend(lower::lower_view(v));
        prog.fns.extend(lower::lower_handlers(v));
    }
    // `import std.html`, or `std.html` in a group, `import std.{html, …}`
    // (ADR 0111: `std` is never a module, so the group lists modules).
    let imported = modules.imports.iter().any(|i| match &i.selection {
        ImportSelection::Module => i.path.qualified() == "std.html",
        ImportSelection::Names(names) => i.path.qualified() == "std" && names.iter().any(|n| n.name == "html"),
    });
    // Views reach std.html as `html`, so a file with views keeps that
    // name (ADR 0116).
    let renamed = modules.imports.iter().find_map(|i| match &i.selection {
        ImportSelection::Module if i.path.qualified() == "std.html" => i.alias.as_ref().map(|(_, s)| *s),
        ImportSelection::Names(names) if i.path.qualified() == "std" =>
            names.iter().find(|n| n.name == "html").and_then(|n| n.alias.as_ref().map(|(_, s)| *s)),
        _ => None,
    });
    if let Some(at) = renamed {
        diags.push(Diagnostic::new(at, "a file with views can't import `std.html` under another name")
            .help("remove the alias: views use the module as `html`"));
        return;
    }
    if !imported {
        let at = prog.views[0].span.start as usize;
        // An empty span marks the import as generated.
        let path = ModulePath::parse("std.html").expect("valid std path");
        modules.imports.push(ImportDecl { path, selection: ImportSelection::Module, span: Span::new(at, at), alias: None });
    }
}
