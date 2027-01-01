//! Self-hosting reference dump for module paths, the import graph and
//! where std and package modules sit (ADR 0091, SH3c's pure part), in the
//! form `compiler/drivers/modules_dump.fc` prints for the port written in Fastc.
//! `scripts/self-host-modules.sh` compares the two. Not a public command.
//!
//! Per file: `== PATH`, then each distinct candidate module path (each
//! line, and each space-separated word of it, without surrounding spaces,
//! tabs and `\r`; at most 400) parsed, with its file, std and package
//! answers. Then `== generated`: edge-case paths, and 3000 graphs from a
//! fixed pseudo-random sequence, ordered and invalidated. Both dumps
//! build the same candidates, graphs and std names.

use fastc_syntax::module_graph::{affected_modules, dependency_order, GraphError, GraphLimits};
use fastc_syntax::module_path::{ModulePath, PathError};
use fastc_syntax::packages::{is_package, package_of, package_path, source_name, ROOT_MODULE};
use fastc_syntax::std_library::{is_std, missing_help, module_key, std_import, std_path, StdSource};
use std::path::Path;

const STD: [&str; 14] = ["action", "auth", "crypto", "fs", "html", "http", "io", "json", "log",
    "memory", "net", "process", "secret", "sqlite"];
const ROOT: &str = "/home/project";

fn trim(s: &str) -> &str {
    s.trim_matches(|c| matches!(c, ' ' | '\t' | '\r'))
}

fn opt(p: Option<&Path>) -> String {
    p.map_or("-".into(), |p| format!("[{}]", p.display()))
}

fn describe(c: &str, std: &[StdSource], out: &mut String) {
    let path = match ModulePath::parse(c) {
        Err(e) => {
            let kind = match e { PathError::Empty => "Empty", PathError::TooLong => "TooLong", PathError::InvalidSegment => "InvalidSegment" };
            out.push_str(&format!("bad [{c}] {kind}\n"));
            return;
        }
        Ok(p) => p,
    };
    let q = path.qualified();
    let file = path.relative_file();
    out.push_str(&format!("ok {q} {}\n", file.display()));
    match std_import(&path) {
        Some(Some(name)) => out.push_str(&format!("std {name} {} help={} none={}\n",
            std_path(name).display(), missing_help(name, std), missing_help(name, &[]))),
        Some(None) => out.push_str("std none\n"),
        None => out.push_str("std -\n"),
    }
    let segs = path.segments();
    let inside = if segs.len() == 1 {
        Path::new(ROOT_MODULE).to_path_buf()
    } else {
        ModulePath::parse(&segs[1..].join(".")).unwrap().relative_file()
    };
    let pkg = package_path(&segs[0], &inside);
    let project = Path::new(ROOT).join(&file);
    let last = segs.last().unwrap();
    let elsewhere = Path::new("/elsewhere").join(&file);
    out.push_str(&format!("pkg {} of={} src={} proj={} key={} keystd={} keyout={} isstd={} ispkg={}\n",
        pkg.display(), package_of(&pkg).unwrap_or("-"), source_name(&q, &pkg), source_name(&q, &project),
        opt(module_key(Path::new(ROOT), &project)), opt(module_key(Path::new(ROOT), &std_path(last))),
        opt(module_key(Path::new(ROOT), &elsewhere)), is_std(&pkg), is_package(&pkg)));
}

struct Rng(usize);
impl Rng {
    fn next(&mut self) -> usize {
        self.0 = (self.0 * 1103515245 + 12345) % 2147483648;
        self.0 / 65536
    }
}

fn graph_error(e: GraphError) -> String {
    match e {
        GraphError::Budget => "budget".into(),
        GraphError::InvalidTarget { from, to } => format!("invalid {from} {to}"),
        GraphError::Cycle(nodes) => format!("cycle {}", nodes.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")),
    }
}

fn graphs(out: &mut String) {
    let mut r = Rng(1);
    for g in 0..3000usize {
        let n = r.next() % 9;
        let acyclic = g % 3 != 0;
        let m = n + usize::from(g % 7 == 0);
        let mut edges = Vec::new();
        for node in 0..n {
            let deg = r.next() % 4;
            let mut deps = Vec::new();
            for _ in 0..deg {
                let t = r.next();
                if acyclic {
                    if node > 0 { deps.push(t % node); }
                } else {
                    deps.push(t % m);
                }
            }
            edges.push(deps);
        }
        let limits = GraphLimits { nodes: 3 + r.next() % 8, edges: r.next() % 20, depth: r.next() % 9 };
        let mut changed: Vec<bool> = (0..n).map(|_| r.next().is_multiple_of(3)).collect();
        if g % 11 == 0 { changed.push(false); }
        let shown: Vec<String> = edges.iter().map(|d| d.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")).collect();
        out.push_str(&format!("graph {g} limits {} {} {} edges [{}]\n", limits.nodes, limits.edges, limits.depth, shown.join("|")));
        match dependency_order(&edges, limits) {
            Ok(order) => out.push_str(&format!("order {}\n", order.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" "))),
            Err(e) => out.push_str(&format!("{}\n", graph_error(e))),
        }
        match affected_modules(&edges, &changed, limits) {
            Ok(a) => out.push_str(&format!("affected {}\n", a.iter().map(|&b| if b { "1" } else { "0" }).collect::<String>())),
            Err(e) => out.push_str(&format!("affected {}\n", graph_error(e))),
        }
    }
}

fn main() {
    let std: Vec<StdSource> = STD.iter().map(|n| (*n, "")).collect();
    let mut out = String::new();
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).expect("readable UTF-8 source");
        out.push_str(&format!("== {path}\n"));
        let mut seen: Vec<&str> = Vec::new();
        for line in src.split('\n') {
            let mut candidates = vec![trim(line)];
            candidates.extend(line.split(' ').map(trim));
            for c in candidates {
                if seen.len() < 400 && !seen.contains(&c) {
                    seen.push(c);
                }
            }
        }
        for c in seen {
            describe(c, &std, &mut out);
        }
    }
    out.push_str("== generated\n");
    let mut edge: Vec<String> = ["", ".", "..", "a..b", ".a", "a.", "/a", "a/b", "a\\b", "C:a", "a.2b",
        "a.fn", "a.import", "a.export", "a.é", "a\0b", "std", "std.net", "std.net.tcp", "geo.std",
        "std.gret", "std.sqlit", "std.zzzz", "std.htm", "std.htmp", "std.lo", "std.nett", "_", "_9", "9a", "A_b.C9", "fn", "type", "mut", "if", "then",
        "else", "match", "catch", "none", "while", "for", "in", "return", "fail", "break", "continue",
        "true", "false", "and", "or", "not", "assert", "import", "export", "sql", "region"]
        .iter().map(|s| s.to_string()).collect();
    edge.push("a.".repeat(64));
    edge.push("a.".repeat(63) + "a");
    edge.push("a.".repeat(64) + "a");
    edge.push("a".repeat(4096));
    edge.push("a".repeat(4097));
    for c in &edge {
        describe(c, &std, &mut out);
    }
    for p in ["<std>", "<std>x", "<std>/", "<pkg>", "<pkg>x", "<pkg>/", "<pkg>/a", "<pkg>/a/b.fc", ROOT, "/home/projectx/a.fc", "/home"] {
        let path = Path::new(p);
        out.push_str(&format!("path [{p}] std={} pkg={} of={} key={}\n", is_std(path), is_package(path),
            package_of(path).unwrap_or("-"), opt(module_key(Path::new(ROOT), path))));
    }
    graphs(&mut out);
    print!("{out}");
}
