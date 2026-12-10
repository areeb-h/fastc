//! Development migration tool for checked standalone Fastc sources.
//! Every edit must preserve typed HIR; comments/string contents are never searched.
use fastc_syntax::{ast::Program, lexer::{lex, Kw, Sym, Tok}, parse, SourceFile};
use std::{env, fs, path::PathBuf, process::ExitCode};
fn checked(source: &str) -> Option<(Program, String)> {
    let (ast, errors) = parse(source);
    if !errors.is_empty() { return None; }
    let hir = fastc_check::check(&ast, &SourceFile::new("migration.fc", source.to_owned())).ok()?;
    Some((ast, format!("{hir:?}")))
}
fn migrate(source: &str) -> Option<String> {
    let (ast, baseline) = checked(source)?;
    let (tokens, _) = lex(source, 0);
    let mut edits = vec![];
    for f in &ast.fns {
        if let Some(fails) = &f.fails {
            let start = fails.span.start as usize;
            if source.as_bytes().get(start) == Some(&b'!') {
                let before = f.ret.is_some() && start > 0 && !source.as_bytes()[start - 1].is_ascii_whitespace();
                let after = source.as_bytes().get(start + 1).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
                let spelling = match (before, after) { (true,true) => " fails ", (true,false) => " fails", (false,true) => "fails ", _ => "fails" };
                edits.push((start, start + 1, spelling));
                if f.ret.is_none() {
                    if let Some(token) = tokens.iter().rev().find(|t| t.span.end as usize <= start && t.tok != Tok::Newline) {
                        if token.tok == Tok::Sym(Sym::Arrow) {
                            let mut end = token.span.end as usize;
                            while end < start && matches!(source.as_bytes()[end], b' ' | b'\t') { end += 1; }
                            edits.push((token.span.start as usize, end, ""));
                        }
                    }
                }
            }
        }
    }
    edits.sort_by_key(|e| e.0);
    let mut result = source.to_owned();
    for (start, end, text) in edits.into_iter().rev() { result.replace_range(start..end, text); }
    if checked(&result)?.1 != baseline { return None; }
    let (tokens, _) = lex(&result, 0);
    for token in tokens.iter().rev().filter(|t| t.tok == Tok::Kw(Kw::Return)) {
        let mut candidate = result.clone();
        candidate.replace_range(token.span.start as usize..token.span.end as usize, "fail");
        if checked(&candidate).is_some_and(|(_, hir)| hir == baseline) { result = candidate; }
    }
    Some(result)
}
fn main() -> ExitCode {
    let mut write = false;
    let mut paths = vec![];
    for arg in env::args().skip(1) { if arg == "--write" { write = true; } else { paths.push(PathBuf::from(arg)); } }
    if paths.is_empty() { eprintln!("usage: sc1_fail_migrate [--write] source.fc ..."); return ExitCode::FAILURE; }
    let mut changed = 0;
    let mut skipped = 0;
    for path in paths {
        let source = match fs::read_to_string(&path) { Ok(s) => s, Err(e) => { eprintln!("{}: {e}", path.display()); return ExitCode::FAILURE; } };
        let Some(result) = migrate(&source) else { skipped += 1; continue; };
        if result != source {
            if write { if let Err(e) = fs::write(&path, result) { eprintln!("{}: {e}", path.display()); return ExitCode::FAILURE; } }
            changed += 1;
            println!("{}", path.display());
        }
    }
    eprintln!("changed={changed}; skipped_unchecked_or_module={skipped}; write={write}");
    ExitCode::SUCCESS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_and_unit_signatures_keep_token_boundaries() {
        for source in [
            "type E(text: str)\nfn main() -> ! E { return E(\"x\") }",
            "type E(text: str)\nfn main()->!E{return E(\"x\")}",
            "type E(text: str)\nfn work()->int!E{return E(\"x\")}\nfn main(){print(work() catch 0)}",
        ] {
            let result = migrate(source).unwrap();
            assert!(result.contains("fails E"), "{result}");
            assert!(!result.contains(" !"), "{result}");
            assert_eq!(checked(source).unwrap().1, checked(&result).unwrap().1);
        }
    }
    #[test]
    fn migration_is_semantic_and_ignores_comments_and_strings() {
        let source = "type E(text: str)\nfn work() -> int ! E {\n# return E(\\\"comment\\\")\nfail_text = \\\"return E text\\\"\nreturn E(fail_text)\n}\nfn main() { print(work() catch 0) }".replace("\\\"", "\"");
        let result = migrate(&source).unwrap();
        assert!(result.contains("-> int fails E"));
        assert!(result.contains("fail E(fail_text)"));
        assert!(result.contains("# return E(\"comment\")"));
        assert!(result.contains("\"return E text\""));
        assert_eq!(migrate(&result).unwrap(), result);
    }
}
