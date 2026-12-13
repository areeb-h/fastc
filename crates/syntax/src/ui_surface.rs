//! Experimental UI surface fixtures. These qualify lexer compatibility,
//! not parser acceptance or type checking.
#[cfg(test)]
mod tests {
    use crate::lexer::{lex, Kw, Sym, Tok};

    fn tokens(src: &str) -> Vec<Tok> {
        let (tokens, diagnostics) = lex(src, 0);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        tokens.into_iter().map(|t| t.tok).filter(|t| *t != Tok::Newline && *t != Tok::Eof).collect()
    }

    #[test]
    fn bare_value_and_element_are_distinguishable() {
        assert_eq!(tokens("label"), vec![Tok::Ident("label".into())]);
        assert_eq!(tokens("label {}"), vec![Tok::Ident("label".into()), Tok::Sym(Sym::LBrace), Tok::Sym(Sym::RBrace)]);
    }

    #[test]
    fn control_header_preserves_keyword() {
        let t = tokens("if ready { p {} }");
        assert_eq!(t[0], Tok::Kw(Kw::If));
        assert_eq!(t[1], Tok::Ident("ready".into()));
        assert_eq!(t[2], Tok::Sym(Sym::LBrace));
    }

    #[test]
    fn dotted_event_and_handler_block() {
        let t = tokens("button(on.click: { count += 1 }) {}");
        assert_eq!(&t[2..6], &[Tok::Ident("on".into()), Tok::Sym(Sym::Dot), Tok::Ident("click".into()), Tok::Sym(Sym::Colon)]);
        assert!(t.contains(&Tok::Sym(Sym::PlusEq)));
        assert_eq!(t.iter().filter(|x| **x == Tok::Sym(Sym::LBrace)).count(), 2);
    }

    #[test]
    fn ui_words_remain_contextual() {
        for word in ["view", "state", "derive", "by", "empty", "bind"] {
            assert_eq!(tokens(word), vec![Tok::Ident(word.into())]);
        }
    }
}
