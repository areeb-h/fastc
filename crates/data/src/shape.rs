//! The conservative shape analysis (ADR 0083 section 7): what the
//! engine's description can't say, read from a statement's tokens
//! without parsing its dialect. It finds the top-level clauses by
//! keywords at parenthesis depth zero, marks what makes columns unknown
//! (outer joins, compounds, `FROM` subqueries, `WITH`, `DISTINCT ON`),
//! classifies each select-list item, and pairs bound values with the
//! columns they meet. Anything it doesn't recognise only makes a column
//! unknown, never proven. The cases are listed in
//! `docs/native-data/db0.md` section 3, and tested below.

use crate::engine::Quoting;
use crate::scan::{after_word, comment_end, dollar_tag, quote_end};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// A keyword or bare name, upper-cased; the original is kept.
    Word { upper: String, text: String },
    /// A quoted name: `"x"`, `` `x` ``, `[x]`.
    Quoted(String),
    Str,
    Number,
    /// A parameter `?N` (the slots Fastc wrote).
    Param(u32),
    /// Punctuation; `->` and `->>` are one token each.
    Punct(String),
}

impl Tok {
    fn is(&self, word: &str) -> bool {
        matches!(self, Tok::Word { upper, .. } if upper == word)
    }

    fn punct(&self, p: &str) -> bool {
        matches!(self, Tok::Punct(x) if x == p)
    }

    /// A name: a bare word or a quoted one, as written.
    fn name(&self) -> Option<&str> {
        match self {
            Tok::Word { text, .. } => Some(text),
            Tok::Quoted(t) => Some(t),
            _ => None,
        }
    }
}

/// A token and its parenthesis depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    pub depth: u32,
}

/// The statement's tokens, comments and whitespace left out.
pub fn tokens(text: &str, quoting: &Quoting) -> Vec<Token> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut depth: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        let tok = match c {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = comment_end(b, i, quoting.nested_block_comments);
                continue;
            }
            b'\'' => {
                let escapes = quoting.escape_strings && i > 0 && matches!(b[i - 1], b'E' | b'e');
                i = quote_end(b, i, b'\'', escapes);
                Tok::Str
            }
            b'"' => {
                i = quote_end(b, i, b'"', false);
                Tok::Quoted(unquote(&text[start..i], '"'))
            }
            b'`' if quoting.backtick_and_bracket_identifiers => {
                i = quote_end(b, i, b'`', false);
                Tok::Quoted(unquote(&text[start..i], '`'))
            }
            b'[' if quoting.backtick_and_bracket_identifiers && !after_word(b, i) => {
                i = quote_end(b, i, b']', false);
                Tok::Quoted(text[start + 1..i.saturating_sub(1).max(start + 1)].to_string())
            }
            b'$' if quoting.dollar_quoting && dollar_tag(b, i).is_some() => {
                let tag_end = dollar_tag(b, i).unwrap_or(i + 1);
                let tag = &text[i..tag_end];
                i = text[tag_end..].find(tag).map_or(b.len(), |k| tag_end + k + tag.len());
                Tok::Str
            }
            b'?' => {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                Tok::Param(text[start + 1..i].parse().unwrap_or(0))
            }
            b'0'..=b'9' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                    i += 1;
                }
                Tok::Number
            }
            c if c == b'_' || c.is_ascii_alphabetic() || c >= 0x80 => {
                while i < b.len() && (b[i] == b'_' || b[i] == b'$' || b[i].is_ascii_alphanumeric() || b[i] >= 0x80) {
                    i += 1;
                }
                let word = &text[start..i];
                Tok::Word { upper: word.to_ascii_uppercase(), text: word.to_string() }
            }
            b'-' if b.get(i + 1) == Some(&b'>') => {
                i += if b.get(i + 2) == Some(&b'>') { 3 } else { 2 };
                Tok::Punct(text[start..i].to_string())
            }
            b'|' if b.get(i + 1) == Some(&b'|') => {
                i += 2;
                Tok::Punct("||".into())
            }
            _ => {
                i += 1;
                Tok::Punct((c as char).to_string())
            }
        };
        if tok.punct(")") {
            depth = depth.saturating_sub(1);
        }
        out.push(Token { tok: tok.clone(), depth });
        if tok.punct("(") {
            depth += 1;
        }
    }
    out
}

fn unquote(q: &str, mark: char) -> String {
    let inner = q.strip_prefix(mark).unwrap_or(q);
    let inner = inner.strip_suffix(mark).unwrap_or(inner);
    inner.replace(&format!("{mark}{mark}"), &mark.to_string())
}

/// The statement's kind, by its first keyword.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Select,
    Insert,
    Update,
    Delete,
    Other,
}

/// A select-list (or `RETURNING`) item, its alias taken off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// `col` or `t.col`.
    Column { table: Option<String>, column: String },
    /// `*` or `t.*`.
    Star { table: Option<String> },
    /// `count(…)`: an integer, never NULL.
    Count,
    /// `length(…)`: an integer, NULL for NULL.
    Length,
    /// `typeof(…)`: text.
    TypeOf,
    /// `CAST(x AS type)`: the type named, NULL for NULL.
    Cast(String),
    /// `coalesce(col, literal)`: the column's type when the literal's
    /// class matches it.
    Coalesce { table: Option<String>, column: String, literal: Literal },
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Literal {
    Text,
    Number,
}

/// What the analysis found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub kind: Option<Kind>,
    pub outer_join: bool,
    pub compound: bool,
    pub from_subquery: bool,
    pub with: bool,
    pub distinct_on: bool,
    /// The result items: the select list, or `RETURNING`'s.
    pub items: Vec<Item>,
    /// The tables read or written, with their aliases: `(alias, table)`.
    pub tables: Vec<(String, String)>,
    /// Bound values meeting a column: `(slot, table, column)`, the table
    /// resolved where the statement shows it.
    pub pairings: Vec<(u32, Option<String>, String)>,
    /// The row locks it takes (`FOR UPDATE` and the others), in a
    /// subquery too (ADR 0084 Revision 2).
    pub locks: Vec<Lock>,
}

/// A locking clause: `FOR UPDATE`, `FOR NO KEY UPDATE`, `FOR SHARE` or
/// `FOR KEY SHARE`, with its `OF` tables and `NOWAIT` or `SKIP LOCKED`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    /// `UPDATE`, `NO KEY UPDATE`, `SHARE` or `KEY SHARE`.
    pub strength: String,
    /// The tables after `OF`, as written; empty for every table read.
    pub of: Vec<String>,
    /// `NOWAIT`, `SKIP LOCKED` or "" (wait).
    pub wait: String,
}

impl Shape {
    /// Whether anything in the statement makes every column's NULL-ness
    /// unknown (ADR 0083 section 7, "proven not null" rule 2).
    pub fn nulls_unknown(&self) -> bool {
        self.outer_join || self.compound || self.from_subquery || self.with
    }

    /// Whether the result's columns can't be read from the select list
    /// at all (compound, `FROM` subquery, `WITH`).
    pub fn columns_unknown(&self) -> bool {
        self.compound || self.from_subquery || self.with
    }

    /// The table an unqualified or aliased column belongs to, when the
    /// statement shows it: its qualifier's table, or the only table.
    pub fn table_of(&self, qualifier: Option<&str>) -> Option<String> {
        match qualifier {
            Some(q) => self.tables.iter().find(|(a, t)| a.eq_ignore_ascii_case(q) || t.eq_ignore_ascii_case(q)).map(|(_, t)| t.clone()),
            None => match self.tables.as_slice() {
                [(_, t)] => Some(t.clone()),
                _ => None,
            },
        }
    }
}

/// Keywords that end a `FROM` clause (or a select list without one).
const CLAUSE_END: &[&str] = &["WHERE", "GROUP", "HAVING", "ORDER", "LIMIT", "WINDOW", "RETURNING", "UNION", "INTERSECT", "EXCEPT", "OFFSET", "ON", "USING", "FOR"];

/// Words that can't be a table's alias.
const NOT_ALIAS: &[&str] = &["WHERE", "GROUP", "HAVING", "ORDER", "LIMIT", "WINDOW", "RETURNING", "UNION", "INTERSECT",
    "EXCEPT", "OFFSET", "ON", "USING", "JOIN", "LEFT", "RIGHT", "FULL", "INNER", "CROSS", "NATURAL", "OUTER", "SET",
    "VALUES", "DEFAULT", "AS", "INDEXED", "NOT", "SELECT", "FROM", "FOR"];

/// Analyses a statement's tokens.
pub fn analyse(toks: &[Token]) -> Shape {
    let mut s = Shape::default();
    let top = |i: usize| toks[i].depth == 0;
    let Some(first) = toks.first() else { return s };
    s.with = first.tok.is("WITH");
    s.kind = Some(match &first.tok {
        t if t.is("SELECT") || t.is("VALUES") => Kind::Select,
        t if t.is("INSERT") || t.is("REPLACE") => Kind::Insert,
        t if t.is("UPDATE") => Kind::Update,
        t if t.is("DELETE") => Kind::Delete,
        _ => Kind::Other,
    });
    for (i, t) in toks.iter().enumerate() {
        if !top(i) {
            continue;
        }
        if t.tok.is("UNION") || t.tok.is("INTERSECT") || t.tok.is("EXCEPT") {
            s.compound = true;
        }
        if (t.tok.is("LEFT") || t.tok.is("RIGHT") || t.tok.is("FULL"))
            && toks[i + 1..].iter().take(2).any(|n| n.tok.is("JOIN")) {
            s.outer_join = true;
        }
    }
    match s.kind {
        Some(Kind::Select) if first.tok.is("SELECT") => select(toks, &mut s),
        Some(Kind::Insert) => insert(toks, &mut s),
        Some(Kind::Update) => update(toks, &mut s),
        Some(Kind::Delete) => {
            if let Some(f) = position(toks, 0, "FROM") {
                from_tables(toks, f + 1, &mut s);
            }
        }
        _ => {}
    }
    if !matches!(s.kind, Some(Kind::Select)) {
        if let Some(r) = position(toks, 0, "RETURNING") {
            s.items = split_items(&toks[r + 1..]).into_iter().map(item).collect();
        }
    }
    comparisons(toks, &mut s);
    s.locks = locks(toks);
    s
}

/// Every locking clause, at any depth: `FOR` and then `UPDATE`, `NO KEY
/// UPDATE`, `SHARE` or `KEY SHARE` (so `substring(x FROM 1 FOR 2)` isn't
/// one).
fn locks(toks: &[Token]) -> Vec<Lock> {
    let words: Vec<Option<&str>> = toks.iter().map(|t| match &t.tok {
        Tok::Word { upper, .. } => Some(upper.as_str()),
        _ => None,
    }).collect();
    let at = |i: usize| words.get(i).copied().flatten();
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if at(i) != Some("FOR") {
            i += 1;
            continue;
        }
        let (strength, len) = match (at(i + 1), at(i + 2), at(i + 3)) {
            (Some("UPDATE"), _, _) => ("UPDATE", 1),
            (Some("SHARE"), _, _) => ("SHARE", 1),
            (Some("NO"), Some("KEY"), Some("UPDATE")) => ("NO KEY UPDATE", 3),
            (Some("KEY"), Some("SHARE"), _) => ("KEY SHARE", 2),
            _ => {
                i += 1;
                continue;
            }
        };
        let depth = toks[i].depth;
        let mut lock = Lock { strength: strength.into(), ..Lock::default() };
        i += 1 + len;
        if at(i) == Some("OF") {
            i += 1;
            while i < toks.len() && toks[i].depth == depth {
                match &toks[i].tok {
                    Tok::Word { upper, text } if !["NOWAIT", "SKIP", "FOR"].contains(&upper.as_str()) => lock.of.push(text.clone()),
                    Tok::Quoted(name) => lock.of.push(name.clone()),
                    Tok::Punct(p) if p == "," => {}
                    _ => break,
                }
                i += 1;
            }
        }
        if at(i) == Some("NOWAIT") {
            lock.wait = "NOWAIT".into();
            i += 1;
        } else if at(i) == Some("SKIP") && at(i + 1) == Some("LOCKED") {
            lock.wait = "SKIP LOCKED".into();
            i += 2;
        }
        out.push(lock);
    }
    out
}

/// The first top-level `word` at or after `from`.
fn position(toks: &[Token], from: usize, word: &str) -> Option<usize> {
    (from..toks.len()).find(|&i| toks[i].depth == 0 && toks[i].tok.is(word))
}

fn select(toks: &[Token], s: &mut Shape) {
    let mut i = 1;
    if toks.get(i).is_some_and(|t| t.tok.is("DISTINCT") || t.tok.is("ALL")) {
        i += 1;
        if toks.get(i).is_some_and(|t| t.tok.is("ON")) && toks.get(i + 1).is_some_and(|t| t.tok.punct("(")) {
            s.distinct_on = true;
            i += 2;
            while i < toks.len() && !(toks[i].depth == 0 && toks[i].tok.punct(")")) {
                i += 1;
            }
            i += 1;
        }
    }
    let end = (i..toks.len()).find(|&k| toks[k].depth == 0 && (toks[k].tok.is("FROM") || CLAUSE_END.iter().any(|w| toks[k].tok.is(w))))
        .unwrap_or(toks.len());
    s.items = split_items(&toks[i..end]).into_iter().map(item).collect();
    if toks.get(end).is_some_and(|t| t.tok.is("FROM")) {
        from_tables(toks, end + 1, s);
    }
}

/// Reads the tables of a `FROM` clause starting at `i`, and whether one
/// of them is a subquery.
fn from_tables(toks: &[Token], mut i: usize, s: &mut Shape) {
    let mut expect_table = true;
    while i < toks.len() {
        let t = &toks[i];
        if t.depth == 0 && ["WHERE", "GROUP", "HAVING", "ORDER", "LIMIT", "WINDOW", "RETURNING", "UNION", "INTERSECT", "EXCEPT", "SET", "FOR"]
            .iter().any(|w| t.tok.is(w)) {
            break;
        }
        if t.depth == 0 && (t.tok.punct(",") || t.tok.is("JOIN")) {
            expect_table = true;
            i += 1;
            continue;
        }
        if t.depth == 0 && (t.tok.is("ON") || t.tok.is("USING")) {
            expect_table = false;
        }
        if expect_table && t.depth == 0 {
            if t.tok.punct("(") {
                if toks.get(i + 1).is_some_and(|n| n.tok.is("SELECT") || n.tok.is("WITH") || n.tok.is("VALUES")) {
                    s.from_subquery = true;
                }
                expect_table = false;
            } else if let Some(name) = t.tok.name().filter(|_| !NOT_ALIAS.iter().any(|w| t.tok.is(w))) {
                // `schema.table` names the table after the dot.
                let (mut table, mut k) = (name.to_string(), i + 1);
                if toks.get(k).is_some_and(|n| n.tok.punct(".")) {
                    if let Some(n) = toks.get(k + 1).and_then(|n| n.tok.name()) {
                        table = n.to_string();
                        k += 2;
                    }
                }
                if toks.get(k).is_some_and(|n| n.tok.punct("(")) {
                    // A table-valued function: not a table.
                    s.from_subquery = true;
                    expect_table = false;
                    i = k;
                    continue;
                }
                if toks.get(k).is_some_and(|n| n.tok.is("AS")) {
                    k += 1;
                }
                let alias = toks.get(k).filter(|n| n.depth == 0 && !NOT_ALIAS.iter().any(|w| n.tok.is(w)))
                    .and_then(|n| n.tok.name()).map(str::to_string);
                if alias.is_some() {
                    k += 1;
                }
                s.tables.push((alias.unwrap_or_else(|| table.clone()), table));
                expect_table = false;
                i = k;
                continue;
            }
        }
        i += 1;
    }
}

fn insert(toks: &[Token], s: &mut Shape) {
    let Some(into) = position(toks, 0, "INTO") else { return };
    let Some(table) = toks.get(into + 1).and_then(|t| t.tok.name()) else { return };
    let mut table = table.to_string();
    let mut k = into + 2;
    if toks.get(k).is_some_and(|n| n.tok.punct(".")) {
        if let Some(n) = toks.get(k + 1).and_then(|n| n.tok.name()) {
            table = n.to_string();
            k += 2;
        }
    }
    s.tables.push((table.clone(), table.clone()));
    // `(a, b) VALUES (?1, ?2), (…)`: each plain parameter meets its column.
    if !toks.get(k).is_some_and(|t| t.tok.punct("(")) {
        return;
    }
    let close = (k + 1..toks.len()).find(|&j| toks[j].depth == 0 && toks[j].tok.punct(")")).unwrap_or(toks.len());
    let columns: Vec<Option<String>> = split_items(&toks[k + 1..close]).iter()
        .map(|c| match c { [t] => t.tok.name().map(str::to_string), _ => None }).collect();
    let Some(values) = position(toks, close, "VALUES") else { return };
    let mut j = values + 1;
    while toks.get(j).is_some_and(|t| t.depth == 0 && t.tok.punct("(")) {
        let end = (j + 1..toks.len()).find(|&e| toks[e].depth == 0 && toks[e].tok.punct(")")).unwrap_or(toks.len());
        for (col, value) in columns.iter().zip(split_items(&toks[j + 1..end])) {
            if let (Some(col), [Token { tok: Tok::Param(n), .. }]) = (col, value) {
                s.pairings.push((*n, Some(table.clone()), col.clone()));
            }
        }
        j = end + 1;
        if toks.get(j).is_some_and(|t| t.depth == 0 && t.tok.punct(",")) {
            j += 1;
        }
    }
}

fn update(toks: &[Token], s: &mut Shape) {
    let mut k = 1;
    if toks.get(k).is_some_and(|t| t.tok.is("OR")) {
        k += 2;
    }
    let Some(name) = toks.get(k).and_then(|t| t.tok.name()) else { return };
    let mut table = name.to_string();
    if toks.get(k + 1).is_some_and(|n| n.tok.punct(".")) {
        if let Some(n) = toks.get(k + 2).and_then(|n| n.tok.name()) {
            table = n.to_string();
            k += 2;
        }
    }
    let alias = toks.get(k + 1).filter(|n| !NOT_ALIAS.iter().any(|w| n.tok.is(w))).and_then(|n| n.tok.name()).map(str::to_string);
    s.tables.push((alias.unwrap_or_else(|| table.clone()), table.clone()));
    if let Some(from) = position(toks, k, "FROM") {
        from_tables(toks, from + 1, s);
    }
    let Some(set) = position(toks, k, "SET") else { return };
    let end = (set + 1..toks.len()).find(|&e| toks[e].depth == 0 && ["FROM", "WHERE", "RETURNING"].iter().any(|w| toks[e].tok.is(w)))
        .unwrap_or(toks.len());
    for a in split_items(&toks[set + 1..end]) {
        if let [c, eq, Token { tok: Tok::Param(n), .. }] = a {
            if let (Some(c), true) = (c.tok.name(), eq.tok.punct("=")) {
                s.pairings.push((*n, Some(table.clone()), c.to_string()));
            }
        }
    }
}

/// `col = ?N` and `?N = col`, at any depth outside `SET` and `VALUES`
/// lists (already paired), with the column's table where it shows.
fn comparisons(toks: &[Token], s: &mut Shape) {
    for i in 0..toks.len() {
        let Tok::Param(n) = toks[i].tok else { continue };
        if s.pairings.iter().any(|(m, _, _)| *m == n) {
            continue;
        }
        // Only a bare comparison: nothing binding tighter on the
        // parameter's other side.
        let after_ok = toks.get(i + 1).is_none_or(|t| !matches!(&t.tok, Tok::Punct(p) if ["+", "-", "*", "/", "||", "%", "."].contains(&p.as_str()))
            && !t.tok.is("COLLATE"));
        let before = i.checked_sub(1).map(|k| &toks[k]);
        if before.is_some_and(|b| b.tok.punct("=")) && after_ok {
            if let Some((table, col)) = column_before(toks, i - 1) {
                s.pairings.push((n, s.table_of(table.as_deref()), col));
            }
        } else if toks.get(i + 1).is_some_and(|t| t.tok.punct("=")) && before.is_none_or(|b| !matches!(&b.tok, Tok::Punct(p) if p != "(" && p != ",")) {
            if let Some((table, col)) = column_after(toks, i + 2) {
                s.pairings.push((n, s.table_of(table.as_deref()), col));
            }
        }
    }
}

/// The plain column reference ending just before `eq`, alone on its side.
fn column_before(toks: &[Token], eq: usize) -> Option<(Option<String>, String)> {
    let col = toks.get(eq.checked_sub(1)?)?.tok.name()?.to_string();
    let (table, start) = match eq.checked_sub(3).map(|k| (&toks[k], &toks[k + 1])) {
        Some((t, dot)) if dot.tok.punct(".") => (Some(t.tok.name()?.to_string()), eq - 3),
        _ => (None, eq - 1),
    };
    let lone = start.checked_sub(1).is_none_or(|k| {
        let p = &toks[k].tok;
        p.punct("(") || p.punct(",") || p.is("WHERE") || p.is("AND") || p.is("OR") || p.is("ON") || p.is("NOT") || p.is("WHEN")
    });
    (lone && is_column_word(&toks[eq - 1].tok)).then_some((table, col))
}

/// The plain column reference starting at `at`, alone on its side.
fn column_after(toks: &[Token], at: usize) -> Option<(Option<String>, String)> {
    let first = toks.get(at)?;
    let (table, col, next) = if toks.get(at + 1).is_some_and(|d| d.tok.punct(".")) {
        (Some(first.tok.name()?.to_string()), toks.get(at + 2)?.tok.name()?.to_string(), at + 3)
    } else {
        (None, first.tok.name()?.to_string(), at + 1)
    };
    let lone = toks.get(next).is_none_or(|t| {
        t.tok.punct(")") || t.tok.punct(",") || ["AND", "OR", "ORDER", "GROUP", "LIMIT", "THEN", "RETURNING"].iter().any(|w| t.tok.is(w))
    });
    (lone && is_column_word(&toks[next - 1].tok)).then_some((table, col))
}

/// A name that may be a column: not a keyword that starts or joins an
/// expression.
fn is_column_word(t: &Tok) -> bool {
    match t {
        Tok::Quoted(_) => true,
        Tok::Word { upper, .. } => !["NULL", "TRUE", "FALSE", "NOT", "AND", "OR", "SELECT", "CASE", "END", "CURRENT_TIMESTAMP",
            "CURRENT_DATE", "CURRENT_TIME", "EXISTS"].contains(&upper.as_str()),
        _ => false,
    }
}

/// Splits at top-level commas (depth relative to the slice's first).
fn split_items(toks: &[Token]) -> Vec<&[Token]> {
    let Some(base) = toks.first().map(|t| t.depth) else { return Vec::new() };
    let mut out = Vec::new();
    let mut start = 0;
    for (i, t) in toks.iter().enumerate() {
        if t.depth == base && t.tok.punct(",") {
            out.push(&toks[start..i]);
            start = i + 1;
        }
    }
    out.push(&toks[start..]);
    out
}

/// Classifies one select-list item, its alias taken off.
fn item(toks: &[Token]) -> Item {
    let mut t = toks;
    // `… AS name`, or `col name` (a bare alias after a plain reference).
    if t.len() >= 2 && t[t.len() - 2].tok.is("AS") && t[t.len() - 1].tok.name().is_some() {
        t = &t[..t.len() - 2];
    } else if t.len() >= 2 && t[t.len() - 1].tok.name().is_some() && t[t.len() - 2].tok.name().is_some() && !t[t.len() - 2].tok.is("DISTINCT") {
        t = &t[..t.len() - 1];
    }
    let call = |name: &str| t.len() >= 3 && t[0].tok.is(name) && t[1].tok.punct("(") && t[t.len() - 1].tok.punct(")")
        && t[t.len() - 1].depth == t[0].depth;
    match t {
        [c] if c.tok.punct("*") => Item::Star { table: None },
        [c] if is_column_word(&c.tok) && c.tok.name().is_some() => Item::Column { table: None, column: c.tok.name().unwrap_or("").to_string() },
        [a, d, c] if d.tok.punct(".") && c.tok.punct("*") => Item::Star { table: a.tok.name().map(str::to_string) },
        [a, d, c] if d.tok.punct(".") && a.tok.name().is_some() && c.tok.name().is_some() => {
            Item::Column { table: a.tok.name().map(str::to_string), column: c.tok.name().unwrap_or("").to_string() }
        }
        _ if call("COUNT") => Item::Count,
        _ if call("LENGTH") => Item::Length,
        _ if call("TYPEOF") => Item::TypeOf,
        _ if call("CAST") => {
            let inner = &t[2..t.len() - 1];
            let as_at = inner.iter().rposition(|x| x.depth == t[0].depth + 1 && x.tok.is("AS"));
            match as_at {
                Some(k) if k + 1 < inner.len() => {
                    let ty: Vec<String> = inner[k + 1..].iter().filter_map(|x| x.tok.name().map(str::to_ascii_uppercase)).collect();
                    Item::Cast(ty.join(" "))
                }
                _ => Item::Other,
            }
        }
        _ if call("COALESCE") => match split_items(&t[2..t.len() - 1]).as_slice() {
            [col, [lit]] => {
                let literal = match lit.tok {
                    Tok::Str => Literal::Text,
                    Tok::Number => Literal::Number,
                    _ => return Item::Other,
                };
                match col {
                    [c] if is_column_word(&c.tok) => c.tok.name().map_or(Item::Other, |n| Item::Coalesce { table: None, column: n.to_string(), literal }),
                    [a, d, c] if d.tok.punct(".") => match (a.tok.name(), c.tok.name()) {
                        (Some(a), Some(c)) => Item::Coalesce { table: Some(a.to_string()), column: c.to_string(), literal },
                        _ => Item::Other,
                    },
                    _ => Item::Other,
                }
            }
            _ => Item::Other,
        },
        _ => Item::Other,
    }
}

/// Functions newer than the oldest library std.sqlite runs on, with the
/// version that added each (sqlite.org's release notes). Built-in only:
/// the math functions (3.35) are left out, since whether a library has
/// them depends on how it was built, not on its version.
const SQLITE_FUNCTIONS: &[(&str, i32)] = &[
    ("JSON", 3_009_000), ("JSON_ARRAY", 3_009_000), ("JSON_OBJECT", 3_009_000),
    ("JSON_EXTRACT", 3_009_000), ("JSON_INSERT", 3_009_000), ("JSON_REPLACE", 3_009_000),
    ("JSON_SET", 3_009_000), ("JSON_REMOVE", 3_009_000), ("JSON_TYPE", 3_009_000), ("JSON_VALID", 3_009_000),
    ("JSON_QUOTE", 3_009_000), ("JSON_ARRAY_LENGTH", 3_009_000), ("JSON_GROUP_ARRAY", 3_009_000),
    ("JSON_GROUP_OBJECT", 3_009_000), ("JSON_EACH", 3_009_000), ("JSON_TREE", 3_009_000),
    ("JSON_PATCH", 3_018_000), ("IIF", 3_032_000), ("UNIXEPOCH", 3_038_000),
    ("FORMAT", 3_038_000), ("OCTET_LENGTH", 3_043_000), ("TIMEDIFF", 3_043_000), ("CONCAT", 3_044_000),
    ("CONCAT_WS", 3_044_000), ("STRING_AGG", 3_044_000), ("JSONB", 3_045_000), ("JSONB_ARRAY", 3_045_000),
    ("JSONB_OBJECT", 3_045_000), ("JSONB_EXTRACT", 3_045_000), ("JSONB_INSERT", 3_045_000),
    ("JSONB_REPLACE", 3_045_000), ("JSONB_SET", 3_045_000), ("JSONB_REMOVE", 3_045_000),
    ("JSONB_PATCH", 3_045_000), ("JSONB_GROUP_ARRAY", 3_045_000), ("JSONB_GROUP_OBJECT", 3_045_000),
    ("JSON_ERROR_POSITION", 3_042_000), ("JSON_PRETTY", 3_046_000), ("IF", 3_048_000), ("UNISTR", 3_050_000),
    ("UNISTR_QUOTE", 3_050_000),
];

/// The features the text uses that some supported SQLite lacks, each
/// with the version that added it (ADR 0083 section 7): syntax from a
/// known table, and built-in functions called by name. The database's
/// minimum is the newest of these, so `open` refuses a library that
/// would refuse the statement.
pub fn sqlite_features(toks: &[Token]) -> Vec<(String, i32)> {
    let mut out: Vec<(String, i32)> = Vec::new();
    let mut add = |f: String, v: i32| {
        if !out.iter().any(|(g, _)| *g == f) {
            out.push((f, v));
        }
    };
    let is_at = |i: usize, w: &str| toks.get(i).is_some_and(|t| t.tok.is(w));
    for (i, t) in toks.iter().enumerate() {
        let prev = i.checked_sub(1).map(|k| &toks[k].tok);
        let call = toks.get(i + 1).is_some_and(|n| n.tok.punct("(")) && !prev.is_some_and(|p| p.punct("."));
        match &t.tok {
            x if x.is("RETURNING") => add("RETURNING".into(), 3_035_000),
            x if x.is("STRICT") && prev.is_some_and(|p| p.punct(")") || p.punct(",")) => add("STRICT tables".into(), 3_037_000),
            x if x.punct("->") || x.punct("->>") => add("-> and ->>".into(), 3_038_000),
            x if x.is("OVER") => add("window functions".into(), 3_025_000),
            x if x.is("FILTER") && toks.get(i + 1).is_some_and(|n| n.tok.punct("(")) => add("FILTER clauses".into(), 3_030_000),
            x if x.is("NULLS") && (is_at(i + 1, "FIRST") || is_at(i + 1, "LAST")) => add("NULLS FIRST and LAST".into(), 3_030_000),
            x if (x.is("RIGHT") || x.is("FULL")) && (is_at(i + 1, "JOIN") || is_at(i + 1, "OUTER")) => {
                add("RIGHT and FULL JOIN".into(), 3_039_000)
            }
            x if x.is("FROM") && toks.first().is_some_and(|f| f.tok.is("UPDATE")) && t.depth == 0 => add("UPDATE FROM".into(), 3_033_000),
            x if x.is("DO") && (is_at(i + 1, "UPDATE") || is_at(i + 1, "NOTHING")) && prev.is_some_and(|p| p.punct(")") || p.is("CONFLICT")) => {
                add("upsert (ON CONFLICT DO)".into(), 3_024_000)
            }
            x if x.is("GENERATED") && is_at(i + 1, "ALWAYS") => add("generated columns".into(), 3_031_000),
            x if x.is("DROP") && is_at(i + 1, "COLUMN") => add("DROP COLUMN".into(), 3_035_000),
            x if x.is("RENAME") && (is_at(i + 1, "COLUMN") || (is_at(i + 2, "TO") && !is_at(i + 1, "TO"))) => {
                add("RENAME COLUMN".into(), 3_025_000)
            }
            x if x.is("MATERIALIZED") && prev.is_some_and(|p| p.is("AS") || p.is("NOT")) => add("MATERIALIZED hints".into(), 3_035_000),
            Tok::Word { upper, .. } if call => {
                if let Some((_, v)) = SQLITE_FUNCTIONS.iter().find(|(f, _)| f == upper) {
                    add(format!("{}()", upper.to_lowercase()), *v);
                }
            }
            _ => {}
        }
    }
    out
}

/// The oldest library std.sqlite runs on: its C calls need 3.8.7
/// (`sqlite3_bind_text64`).
pub const BASE_MINIMUM: i32 = 3_008_007;

/// The oldest library `require_schema` and `migrate` run on: the
/// fingerprint reads `pragma_table_xinfo`.
pub const MIGRATIONS_MINIMUM: i32 = 3_026_000;

/// `3.37.0` for `3037000`.
pub fn version_text(n: i32) -> String {
    format!("{}.{}.{}", n / 1_000_000, n / 1000 % 1000, n % 1000)
}

/// `3037000` for `3.37.0` (or `3.37`).
pub fn version_number(text: &str) -> Option<i32> {
    let mut parts = text.split('.').map(|p| p.parse::<i32>().ok());
    let major = parts.next()??;
    let minor = parts.next().unwrap_or(Some(0))?;
    let patch = parts.next().unwrap_or(Some(0))?;
    if parts.next().is_some() || !(0..1000).contains(&minor) || !(0..1000).contains(&patch) {
        return None;
    }
    Some(major * 1_000_000 + minor * 1000 + patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;

    fn shape(sql: &str) -> Shape {
        analyse(&tokens(sql, &crate::sqlite::Sqlite.quoting()))
    }

    fn col(t: Option<&str>, c: &str) -> Item {
        Item::Column { table: t.map(str::to_string), column: c.into() }
    }

    #[test]
    fn row_locks_are_found_with_their_tables_and_waits() {
        let lock = |strength: &str, of: &[&str], wait: &str| Lock { strength: strength.into(), of: of.iter().map(|t| t.to_string()).collect(), wait: wait.into() };
        let s = shape("SELECT id FROM jobs WHERE done = 0 ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED");
        assert_eq!(s.locks, [lock("UPDATE", &[], "SKIP LOCKED")]);
        assert_eq!(s.tables, [("jobs".to_string(), "jobs".to_string())]);
        assert_eq!(shape("SELECT a.id FROM a JOIN b ON a.id = b.id FOR NO KEY UPDATE OF a, \"b\" NOWAIT").locks,
            [lock("NO KEY UPDATE", &["a", "b"], "NOWAIT")]);
        assert_eq!(shape("SELECT id FROM t FOR SHARE OF t FOR KEY SHARE").locks, [lock("SHARE", &["t"], ""), lock("KEY SHARE", &[], "")]);
        assert_eq!(shape("SELECT x FROM (SELECT x FROM t FOR UPDATE) s").locks, [lock("UPDATE", &[], "")]);
        assert_eq!(shape("SELECT name FROM t FOR UPDATE").items, [col(None, "name")]);
        assert!(shape("SELECT substring(name FROM 1 FOR 2) FROM t").locks.is_empty());
        assert!(shape("UPDATE t SET n = 1").locks.is_empty());
    }

    #[test]
    fn db0_cases_select_lists() {
        assert_eq!(shape("SELECT id, name FROM t").items, [col(None, "id"), col(None, "name")]);
        assert_eq!(shape("SELECT t.name AS n FROM t").items, [col(Some("t"), "name")]);
        let s = shape("SELECT a.name FROM t a JOIN t b ON a.id = b.id");
        assert!(!s.nulls_unknown());
        assert_eq!(s.table_of(Some("a")).as_deref(), Some("t"));
        assert!(shape("SELECT b.name FROM t a LEFT JOIN t b ON a.id = b.id").outer_join);
        assert!(shape("SELECT a.name FROM t a LEFT OUTER JOIN t b ON a.id = b.id").outer_join);
        assert!(shape("SELECT name FROM t UNION SELECT note FROM t").compound);
        assert!(shape("SELECT name FROM (SELECT name FROM t)").from_subquery);
        assert!(shape("WITH x AS (SELECT name FROM t) SELECT name FROM x").with);
        let s = shape("SELECT DISTINCT ON (id) name FROM t");
        assert!(s.distinct_on);
        assert_eq!(s.items, [col(None, "name")]);
        assert_eq!(shape("SELECT count(*) FROM t").items, [Item::Count]);
        assert_eq!(shape("SELECT CAST(note AS INTEGER) FROM t").items, [Item::Cast("INTEGER".into())]);
        assert_eq!(shape("SELECT length(name) FROM t").items, [Item::Length]);
        assert_eq!(shape("SELECT typeof(note) FROM t").items, [Item::TypeOf]);
        assert_eq!(shape("SELECT coalesce(note, '') FROM t").items,
            [Item::Coalesce { table: None, column: "note".into(), literal: Literal::Text }]);
        assert_eq!(shape("SELECT name || '!' FROM t").items, [Item::Other]);
        assert_eq!(shape("SELECT (SELECT name FROM t LIMIT 1)").items, [Item::Other]);
        assert_eq!(shape("SELECT f(name, 'a,b'), id FROM t").items, [Item::Other, col(None, "id")]);
        let s = shape("SELECT name FROM t WHERE name IN (SELECT name FROM t)");
        assert!(!s.from_subquery && !s.nulls_unknown());
        assert_eq!(s.items, [col(None, "name")]);
        assert_eq!(shape("SELECT * FROM t").items, [Item::Star { table: None }]);
        assert_eq!(shape("select Name from T").items, [col(None, "Name")]);
        assert_eq!(shape("SELECT \"select\" FROM t").items, [col(None, "select")]);
        assert_eq!(shape("SELECT name -- FROM x\nFROM t").tables, [("t".to_string(), "t".to_string())]);
    }

    #[test]
    fn db0_cases_pairings() {
        let p = |sql: &str| shape(sql).pairings;
        let t = |c: &str| (Some("t".to_string()), c.to_string());
        assert_eq!(p("SELECT name FROM t WHERE id = ?1"), [(1, t("id").0, "id".into())]);
        assert_eq!(p("INSERT INTO t (name) VALUES (?1)"), [(1, t("name").0, "name".into())]);
        assert_eq!(p("INSERT INTO t (name, note) VALUES (?1, upper(?2))"), [(1, t("name").0, "name".into())]);
        let u = p("UPDATE t SET note = ?1 WHERE id = ?2");
        assert_eq!(u, [(1, t("note").0, "note".into()), (2, t("id").0, "id".into())]);
        assert!(p("SELECT name FROM t WHERE id = ?1 + 1").is_empty());
        assert!(p("SELECT name FROM t WHERE id + 1 = ?1").is_empty());
        let r = shape("INSERT INTO t (name) VALUES (?1) RETURNING id");
        assert_eq!(r.items, [col(None, "id")]);
    }

    #[test]
    fn features_and_versions() {
        let f = |sql: &str| -> Vec<(String, i32)> { sqlite_features(&tokens(sql, &crate::sqlite::Sqlite.quoting())) };
        let one = |name: &str, v: i32| vec![(name.to_string(), v)];
        assert_eq!(f("CREATE TABLE t (id INTEGER) STRICT"), one("STRICT tables", 3_037_000));
        assert_eq!(f("SELECT data ->> '$.a' FROM t"), one("-> and ->>", 3_038_000));
        assert_eq!(f("INSERT INTO t (a) VALUES (1) RETURNING id"), one("RETURNING", 3_035_000));
        assert!(f("SELECT 'RETURNING', concat FROM t").is_empty());
        assert_eq!(f("SELECT unistr('\\u00e9')"), one("unistr()", 3_050_000));
        assert_eq!(f("SELECT CONCAT(a, b) FROM t"), one("concat()", 3_044_000));
        assert_eq!(f("INSERT INTO t (a) VALUES (1) ON CONFLICT (a) DO NOTHING"), one("upsert (ON CONFLICT DO)", 3_024_000));
        assert_eq!(f("ALTER TABLE t RENAME COLUMN a TO b"), one("RENAME COLUMN", 3_025_000));
        assert!(f("ALTER TABLE t RENAME TO u").is_empty());
        assert_eq!(f("ALTER TABLE t DROP COLUMN a"), one("DROP COLUMN", 3_035_000));
        assert_eq!(f("SELECT a FROM t ORDER BY a NULLS LAST"), one("NULLS FIRST and LAST", 3_030_000));
        assert_eq!(version_number("3.37"), Some(3_037_000));
        assert_eq!(version_text(3_045_001), "3.45.1");
    }
}
