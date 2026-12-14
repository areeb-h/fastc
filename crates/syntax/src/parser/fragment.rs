//! Parsing a fragment of source on its own, for self-hosting parity
//! (ADR 0072): the Fastc parser in `compiler/` is compared with this one
//! on each fragment kind.
use super::*;

impl Parser {
    /// A whole file's diagnostics after its declarations: the lexer's,
    /// then the parser's up to 129 in all, then the structural budget
    /// when there are none, ordered by start.
    pub(super) fn finish_file(&mut self, prog: &Program, diags: &mut Vec<Diagnostic>) {
        diags.extend(std::mem::take(&mut self.diags).into_iter().take(129usize.saturating_sub(diags.len())));
        if diags.is_empty() {
            if let Err(span) = structure::verify(prog) {
                diags.push(Diagnostic::new(span, "syntax tree structural budget exceeded"));
            }
        }
        diags.sort_by_key(|d| d.span.start);
    }
}

/// What a fragment parses as: self-hosting parity (ADR 0072, SH2a to
/// SH2c) compares parsers on expressions, types, patterns, blocks and
/// whole files.
#[doc(hidden)]
pub enum Fragment {
    Expr(Expr),
    Type(TypeExpr),
    Pat(Pat),
    Block(Block),
    /// A whole file's declarations as parsed, before views are expanded
    /// into functions and default parameters' functions are added.
    File(Program, ModuleDeclarations),
}

/// Parses `src` as one expression (`"expr"`), type (`"type"`, a union
/// allowed), block (`"block"`) or pattern (`"pat"`), which must be all
/// of it, or as a whole file (`"file"`). Not a public
/// interface: `crates/syntax/examples/parse_dump.rs` uses it.
#[doc(hidden)]
pub fn parse_fragment(src: &str, kind: &str) -> (Option<Fragment>, Vec<Diagnostic>) {
    let (toks, mut diags) = lex(src, 0);
    let mut p = Parser::new(toks, src.into(), 0, 0);
    if kind == "file" {
        // As `parse_module`, without the expansions that follow parsing.
        let (prog, modules) = p.declarations();
        p.finish_file(&prog, &mut diags);
        return (Some(Fragment::File(prog, modules)), diags);
    }
    let parsed = match kind {
        "expr" => p.expr().map(Fragment::Expr),
        "type" => p.type_or_union().map(Fragment::Type),
        "block" => p.block().map(Fragment::Block),
        _ => p.pattern().map(Fragment::Pat),
    };
    let parsed = parsed.and_then(|f| {
        p.skip_newlines();
        if *p.peek() == Tok::Eof {
            return Ok(f);
        }
        let (span, found) = (p.span(), Parser::describe(p.peek()));
        p.error(span, format!("expected the end of the fragment, found {found}"), "")
    });
    diags.extend(p.diags.into_iter().take(129usize.saturating_sub(diags.len())));
    diags.sort_by_key(|d| d.span.start);
    (parsed.ok(), diags)
}
