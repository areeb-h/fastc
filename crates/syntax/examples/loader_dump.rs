//! Self-hosting reference dump for the module loader (ADR 0091, SH3c),
//! in the form `compiler/drivers/loader_dump.fc` prints for the port written in
//! Fastc. `scripts/self-host-loader.sh` compares the two. Not a public
//! command.
//!
//! A case is lines up to `end`: `case NAME`, `root DIR`, `entry PATH`,
//! `limits NODES EDGES DEPTH BYTES`, `stddir DIR` and `std NAME…` (read
//! only by the Fastc dump; this one serves the compiler's embedded std),
//! `dependencies NAME…`, `package NAME ROOT DEPENDENCY…` and
//! `overlay PATH FILE`, whose contents stand for PATH.
//!
//! View expansion is not ported, so a graph that loads with a view in
//! it, or an error located in a file with views, prints `skip view`.

use fastc_syntax::module_decl::ImportSelection;
use fastc_syntax::module_graph::GraphLimits;
use fastc_syntax::module_loader::{load_overlays, load_project, LoadError, LoadLimits, LoadedGraph};
use fastc_syntax::packages::{Package, Packages};
use fastc_syntax::parser::parse_module;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

struct Case {
    name: String,
    root: String,
    entry: String,
    limits: LoadLimits,
    packages: Packages,
    overlays: BTreeMap<PathBuf, String>,
}

fn blank() -> Case {
    Case {
        name: String::new(), root: ".".into(), entry: String::new(),
        limits: LoadLimits { graph: GraphLimits { nodes: 64, edges: 256, depth: 64 }, source_bytes: 16_777_216 },
        packages: Packages { dependencies: Vec::new(), list: Vec::new() }, overlays: BTreeMap::new(),
    }
}

fn graph_lines(g: &LoadedGraph, out: &mut Vec<String>) {
    if g.modules.iter().any(|m| !m.program.views.is_empty()) {
        out.push("skip view".into());
        return;
    }
    out.push("ok".into());
    for (i, m) in g.modules.iter().enumerate() {
        out.push(format!("module {i} {} bytes={}", esc(&m.path.display().to_string()), m.source.len()));
        for (k, imp) in m.declarations.imports.iter().enumerate() {
            let whole = if matches!(imp.selection, ImportSelection::Module) { "whole" } else { "names" };
            let alias = imp.alias.as_ref().map(|(a, _)| format!(" as {a}")).unwrap_or_default();
            let names: String = match &imp.selection {
                ImportSelection::Names(ns) => ns.iter().filter_map(|n| n.alias.as_ref().map(|(a, _)| format!(" {}={a}", n.name))).collect(),
                ImportSelection::Module => String::new(),
            };
            out.push(format!("  import {} {whole}{alias}{names} {} {} -> {}", imp.path.qualified(), imp.span.start, imp.span.end, m.dependencies[k]));
        }
    }
    let order: Vec<String> = g.order.iter().map(|o| o.to_string()).collect();
    out.push(format!("order {}", order.join(",")));
}

fn error_lines(e: &LoadError, out: &mut Vec<String>) {
    match e.located() {
        None => {
            out.push(format!("error {}", esc(&e.to_string())));
            out.push("located none".into());
        }
        Some((path, source, diagnostics)) => {
            if !parse_module(&source).0.views.is_empty() {
                out.push("skip view".into());
                return;
            }
            out.push(format!("error {}", esc(&e.to_string())));
            out.push(format!("located {}", esc(&path.display().to_string())));
            for d in diagnostics {
                out.push(format!("  diag {} {} {} | {}", d.span.start, d.span.end, esc(&d.message),
                    esc(d.help.as_deref().unwrap_or(""))));
            }
        }
    }
}

fn run(c: &Case, out: &mut Vec<String>) {
    out.push(format!("case {}", c.name));
    let packages = &c.packages;
    let root = Path::new(&c.root);
    let entry = Path::new(&c.entry);
    let result = if c.overlays.is_empty() {
        load_project(root, entry, c.limits, None, packages)
    } else {
        load_overlays(root, entry, c.limits, &c.overlays, packages)
    };
    match result {
        Ok(g) => graph_lines(&g, out),
        Err(e) => error_lines(&e, out),
    }
}

fn number(s: Option<&&str>) -> usize {
    s.and_then(|s| s.parse().ok()).unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [cases] = args.as_slice() else {
        eprintln!("usage: loader_dump CASES");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(cases).expect("cases");
    let mut out = Vec::new();
    let mut c = blank();
    for line in text.split('\n') {
        let words: Vec<&str> = line.split(' ').filter(|w| !w.is_empty()).collect();
        let Some((&first, rest)) = words.split_first() else { continue };
        let owned = || rest.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        match first {
            "case" => c.name = rest.join(" "),
            "root" => c.root = rest.join(" "),
            "entry" => c.entry = rest.join(" "),
            "limits" => c.limits = LoadLimits {
                graph: GraphLimits { nodes: number(rest.first()), edges: number(rest.get(1)), depth: number(rest.get(2)) },
                source_bytes: number(rest.get(3)),
            },
            "dependencies" => c.packages.dependencies = owned(),
            "package" => c.packages.list.push(Package {
                name: rest[0].into(), root: rest[1].into(), dependencies: rest[2..].iter().map(|s| s.to_string()).collect(),
            }),
            "overlay" => {
                let source = std::fs::read_to_string(rest[1]).unwrap_or_default();
                c.overlays.insert(PathBuf::from(rest[0]), source);
            }
            "end" => {
                run(&c, &mut out);
                c = blank();
            }
            _ => {}
        }
    }
    println!("{}", out.join("\n"));
}
