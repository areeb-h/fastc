//! Self-hosting reference dump for the checker's declarations (ADR 0097,
//! SH4a), in the form `compiler/decls_dump.fc` prints for the port
//! written in Fastc. `scripts/self-host-decls.sh` compares the two. Not
//! a public command.
//!
//! For each file named: `== PATH`, then `skip REASON` for a file outside
//! the sub-slice (decided from the parsed declarations, by the rule
//! `decls_dump.fc` also follows), or the type table, the signatures, the
//! overload groups and the collection diagnostics. A file with an import
//! or an export prints its graph's (`graph_declarations`), or the reason
//! the graph is skipped. `--std FILE… --` first serves those std
//! sources in place of the embedded ones, as `decls_dump.fc` does.

#[path = "shared/file_skip.rs"]
mod file_skip;

use fastc_syntax::parser::parse_module;
use fastc_syntax::SourceFile;

fn main() {
    let mut out = String::new();
    let (std, files) = file_skip::std_and_files(std::env::args().skip(1).collect());
    for path in files {
        out.push_str(&format!("== {path}\n"));
        let Ok(src) = std::fs::read_to_string(&path) else {
            out.push_str("skip unreadable\n");
            continue;
        };
        let (prog, decls, diags) = parse_module(&src);
        if diags.is_empty() && prog.views.is_empty() && decls.imports.len() + decls.exports.len() > 0 {
            // A module's graph (ADR 0097 section 19).
            match file_skip::load_graph(&path, &std) {
                None => out.push_str("skip load\n"),
                Some(g) => match file_skip::graph_skip(&g) {
                    Some(why) => out.push_str(&format!("skip {why}\n")),
                    None => out.push_str(&fastc_check::selfhost::graph_declarations(&g)),
                },
            }
            continue;
        }
        if let Some(why) = file_skip::skip(&prog, decls.imports.len(), decls.exports.len(), diags.len()).or_else(|| file_skip::decimals(&src)) {
            out.push_str(&format!("skip {why}\n"));
            continue;
        }
        let file = SourceFile::new(path.clone(), src.clone());
        out.push_str(&fastc_check::selfhost::declarations(&prog, &file));
    }
    print!("{out}");
}
