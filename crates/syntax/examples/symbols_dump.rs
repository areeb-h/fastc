//! Self-hosting reference dump for declaration-level name resolution
//! (ADR 0091, SH3c), in the form `compiler/drivers/symbols_dump.fc` prints for
//! the port written in Fastc. `scripts/self-host-symbols.sh` compares the
//! two. Not a public command.
//!
//! For each file named, a small loader that both dumps share builds its
//! import graph: imports resolve from the file's folder, `std.X` to
//! `std/X.fc`, nothing else (no canonical paths, packages or overlays).
//! A graph with a missing module, a syntax error or a view (whose
//! expansion the Fastc parser does not port) prints `skip`. Otherwise:
//! `resolve`'s first error, or every module's tables in name order, then
//! `lookup` of each name under each qualifier and kind, and the stable
//! key of each local definition.

use fastc_syntax::module_decl::{DefinitionKind, ImportSelection};
use fastc_syntax::module_loader::{LoadedGraph, LoadedModule};
use fastc_syntax::module_symbols::{lookup, resolve, stable_definition_key, Binding, DefinitionId, LookupError, ModuleSymbols};
use fastc_syntax::parser::parse_module;
use std::path::{Path, PathBuf};

fn kind_code(k: DefinitionKind) -> usize {
    match k { DefinitionKind::Function => 0, DefinitionKind::Type => 1, DefinitionKind::Constant => 2 }
}

fn id(d: &DefinitionId) -> String {
    format!("{}:{}:{}", kind_code(d.kind), d.module, d.index)
}

fn key_of(real: &str) -> String {
    format!("/repo/{}", real.strip_prefix("./").unwrap_or(real))
}

/// The graph of `entry`, or why it was skipped.
fn load(entry: &str) -> Result<(Vec<LoadedModule>, String), String> {
    let dir = match entry.rfind('/') { Some(i) => &entry[..i], None => "." };
    let mut keys: Vec<String> = vec![key_of(entry)];
    let mut reals: Vec<String> = vec![entry.to_owned()];
    let mut modules: Vec<LoadedModule> = Vec::new();
    let mut index = 0;
    while index < keys.len() {
        let source = std::fs::read_to_string(&reals[index]).map_err(|_| format!("skip missing {}", reals[index]))?;
        let (program, declarations, diagnostics) = parse_module(&source);
        if !diagnostics.is_empty() || !program.views.is_empty() {
            return Err(format!("skip {}", keys[index]));
        }
        let from_std = keys[index].starts_with("<std>/");
        let mut dependencies = Vec::new();
        for import in &declarations.imports {
            let segs = import.path.segments();
            let (key, real) = if segs[0] == "std" {
                if segs.len() != 2 {
                    return Err(format!("skip std path {}", import.path.qualified()));
                }
                (format!("<std>/{}.fc", segs[1]), format!("std/{}.fc", segs[1]))
            } else {
                if from_std {
                    return Err(format!("skip std import {}", import.path.qualified()));
                }
                let real = format!("{dir}/{}.fc", segs.join("/"));
                (key_of(&real), real)
            };
            let target = match keys.iter().position(|k| *k == key) {
                Some(t) => t,
                None => {
                    if keys.len() >= 64 {
                        return Err("skip budget".into());
                    }
                    keys.push(key);
                    reals.push(real);
                    keys.len() - 1
                }
            };
            dependencies.push(target);
        }
        modules.push(LoadedModule { path: PathBuf::from(&keys[index]), source, program, declarations, dependencies });
        index += 1;
    }
    Ok((modules, key_of(dir)))
}

fn lookup_text(r: Result<DefinitionId, LookupError>) -> String {
    match r {
        Ok(d) => id(&d),
        Err(e) => format!("{e:?}"),
    }
}

fn table_lines(i: usize, t: &ModuleSymbols, out: &mut String) {
    out.push_str(&format!("table {i}\n"));
    for (n, d) in &t.local { out.push_str(&format!("local {n} {}\n", id(d))); }
    for (n, ds) in &t.overloads {
        out.push_str(&format!("overload {n} {}\n", ds.iter().map(id).collect::<Vec<_>>().join(" ")));
    }
    for (n, d) in &t.exports { out.push_str(&format!("export {n} {}\n", id(d))); }
    for (n, b) in &t.imports {
        match b {
            Binding::Definition(d) => out.push_str(&format!("import {n} def {}\n", id(d))),
            Binding::Module(m) => out.push_str(&format!("import {n} module {m}\n")),
        }
    }
}

fn main() {
    let mut out = String::new();
    for entry in std::env::args().skip(1) {
        out.push_str(&format!("== {entry}\n"));
        let (modules, root) = match load(&entry) {
            Ok(g) => g,
            Err(why) => {
                out.push_str(&format!("{why}\n"));
                continue;
            }
        };
        for (i, m) in modules.iter().enumerate() {
            let deps: Vec<String> = m.dependencies.iter().map(|d| d.to_string()).collect();
            let selections: Vec<String> = m.declarations.imports.iter().map(|d| match &d.selection {
                ImportSelection::Module => d.alias.as_ref().map_or("whole".to_owned(), |(a, _)| format!("whole:{a}")),
                ImportSelection::Names(ns) => ns.iter().map(|n| match &n.alias {
                    Some((a, _)) => format!("{}:{a}", n.name),
                    None => n.name.clone(),
                }).collect::<Vec<_>>().join(","),
            }).collect();
            out.push_str(&format!("module {i} {} deps [{}] imports [{}] fns {} types {}\n", m.path.display(),
                deps.join(" "), selections.join(" "), m.program.fns.len(), m.program.types.len()));
        }
        let graph = LoadedGraph { modules, order: Vec::new(), root: PathBuf::new() };
        let tables = match resolve(&graph) {
            Ok(t) => t,
            Err(e) => {
                out.push_str(&format!("error {} {} {} {} | {}\n", e.module, e.span.start, e.span.end, e.message,
                    e.help.as_deref().unwrap_or("-")));
                continue;
            }
        };
        let mut names: Vec<String> = Vec::new();
        for t in &tables {
            for n in t.local.keys().chain(t.exports.keys()).chain(t.imports.keys()) {
                if !names.contains(n) { names.push(n.clone()); }
            }
        }
        names.sort();
        names.truncate(25);
        names.push("nope".into());
        for (i, t) in tables.iter().enumerate() {
            table_lines(i, t, &mut out);
            let mut qualifiers: Vec<String> = vec![String::new()];
            qualifiers.extend(t.imports.keys().cloned());
            if let Some(n) = t.local.keys().next() { qualifiers.push(n.clone()); }
            qualifiers.push("zzz".into());
            for q in &qualifiers {
                for n in &names {
                    let q_opt = if q.is_empty() { None } else { Some(q.as_str()) };
                    let f = lookup_text(lookup(&tables, i, q_opt, n, DefinitionKind::Function));
                    let ty = lookup_text(lookup(&tables, i, q_opt, n, DefinitionKind::Type));
                    out.push_str(&format!("look {i} [{q}] {n} fn={f} type={ty}\n"));
                }
            }
            for (n, d) in &t.local {
                let k = stable_definition_key(Path::new(&root), &graph, *d)
                    .map_or("-".into(), |k| format!("{} {} {}", k.module.display(), kind_code(k.kind), k.name));
                out.push_str(&format!("key {n} {k}\n"));
            }
        }
        out.push_str(&format!("look bad {}\n", lookup_text(lookup(&tables, tables.len(), None, "x", DefinitionKind::Function))));
        let missing = DefinitionId { module: 0, kind: DefinitionKind::Function, index: 9999 };
        out.push_str(&format!("key bad {}\n", stable_definition_key(Path::new(&root), &graph, missing).is_none()));
    }
    print!("{out}");
}
