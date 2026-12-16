//! A resumable function's body, made stackless (ADR 0107, slice C1).
//!
//! The ordinary emitter writes the function's body as it always does, with
//! its resume points marked (`fc_resume_N:;`, see `frame.rs`). This pass
//! reads that C back and makes it a step function's body:
//!
//! - every variable declared in a block that contains a resume point, and
//!   every parameter, lives in the frame (`fc_fr->name`): the step returns
//!   while the function is suspended, so its C locals would be lost. Blocks
//!   with no resume point keep their locals on the C stack: control never
//!   enters them part way;
//! - a declaration that moves to the frame becomes an assignment where it
//!   was, so it runs at the same moment as before;
//! - `return v;` stores `v` in the frame and returns `FC_DONE`.
//!
//! Each resume point and each frame field carries the preprocessor
//! conditions around it (`#ifdef FC_DEBUG`), so the dispatch and the frame
//! match whichever code is compiled.
//!
//! The pass reads only the shapes the emitter writes. Anything it can't
//! classify for certain (a statement that might declare a variable in a way
//! it doesn't parse) is an error, never a guess: the forced lowering of the
//! whole golden suite is what shows the shapes are covered.

use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind { Ident, Number, Punct, Str, Char }

#[derive(Clone, Debug)]
struct Tok { kind: Kind, start: usize, end: usize, conds: usize }

/// A frame field: its C declaration and the conditions it is compiled under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub decl: String,
    pub conds: Vec<String>,
}

/// A resume point: its number and the conditions it is compiled under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resume {
    pub index: u32,
    pub conds: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Lowered {
    pub body: String,
    pub fields: Vec<Field>,
    pub resumes: Vec<Resume>,
}

/// The pieces of `src` the pass keeps between significant tokens:
/// whitespace, comments and preprocessor lines.
fn lex(src: &str) -> Result<(Vec<Tok>, Vec<Vec<String>>), String> {
    let b = src.as_bytes();
    let mut toks = Vec::new();
    let mut states: Vec<Vec<String>> = vec![Vec::new()];
    let mut stack: Vec<String> = Vec::new();
    let mut i = 0;
    let mut line_start = true;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' { line_start = true; i += 1; continue; }
        if c == b' ' || c == b'\t' || c == b'\r' { i += 1; continue; }
        if line_start && c == b'#' {
            let mut j = i;
            while j < b.len() && b[j] != b'\n' {
                if b[j] == b'\\' && j + 1 < b.len() && b[j + 1] == b'\n' { j += 2; continue; }
                j += 1;
            }
            let text = src[i + 1..j].trim();
            let (word, rest) = text.split_once(char::is_whitespace).map_or((text, ""), |(w, r)| (w, r.trim()));
            match word {
                "ifdef" => stack.push(format!("defined({rest})")),
                "ifndef" => stack.push(format!("!defined({rest})")),
                "if" => stack.push(format!("({rest})")),
                "else" => {
                    let top = stack.pop().ok_or("#else without #if")?;
                    stack.push(format!("!({top})"));
                }
                "endif" => { stack.pop().ok_or("#endif without #if")?; }
                "elif" => return Err("#elif in a resumable function".into()),
                _ => {}
            }
            if matches!(word, "ifdef" | "ifndef" | "if" | "else" | "endif") { states.push(stack.clone()); }
            i = j;
            continue;
        }
        line_start = false;
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let end = src[i + 2..].find("*/").ok_or("unterminated comment")?;
            i += end + 4;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' { i += 1; }
            continue;
        }
        let start = i;
        let kind = if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c {
                if b[i] == b'\\' { i += 1; }
                i += 1;
            }
            if i >= b.len() { return Err("unterminated literal".into()); }
            i += 1;
            if c == b'"' { Kind::Str } else { Kind::Char }
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1; }
            Kind::Ident
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.'
                || ((b[i] == b'+' || b[i] == b'-') && matches!(b[i - 1], b'e' | b'E' | b'p' | b'P'))) { i += 1; }
            Kind::Number
        } else {
            const OPS: [&str; 22] = ["<<=", ">>=", "...", "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=",
                "&&", "||", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^="];
            i += OPS.iter().find(|op| src[i..].starts_with(*op)).map_or(1, |op| op.len());
            Kind::Punct
        };
        toks.push(Tok { kind, start, end: i, conds: states.len() - 1 });
    }
    if !stack.is_empty() { return Err("unbalanced preprocessor conditions".into()); }
    Ok((toks, states))
}

#[derive(Clone)]
enum Name { Frame(String), Local }

enum Rewrite {
    /// Declarations moved to the frame: an assignment for each initialized one.
    Decl { inits: Vec<(String, String, usize, usize)>, statement: bool },
    /// `return;` or `return e;`.
    Return { value: Option<(usize, usize)> },
}

struct Pass<'a> {
    src: &'a str,
    toks: Vec<Tok>,
    states: Vec<Vec<String>>,
    close: Vec<usize>,
    hot: Vec<bool>,
    scopes: Vec<HashMap<String, Name>>,
    renamed: HashMap<usize, String>,
    rewrites: HashMap<usize, (usize, Rewrite)>,
    fields: Vec<Field>,
    used: HashMap<String, String>,
    has_ret: bool,
}

const STATEMENT_WORDS: [&str; 12] = ["if", "else", "for", "while", "do", "switch", "case", "default", "return", "goto", "break", "continue"];
const SPECIFIERS: [&str; 8] = ["const", "static", "unsigned", "signed", "struct", "union", "enum", "volatile"];

impl Pass<'_> {
    fn text(&self, i: usize) -> &str { &self.src[self.toks[i].start..self.toks[i].end] }
    fn is(&self, i: usize, s: &str) -> bool { i < self.toks.len() && self.text(i) == s }
    fn ident(&self, i: usize) -> bool { i < self.toks.len() && self.toks[i].kind == Kind::Ident }

    fn lookup(&self, name: &str) -> Option<&Name> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    /// Renames the variables read in tokens `from..to`.
    fn names(&mut self, from: usize, to: usize) {
        for i in from..to {
            if !self.ident(i) || (i > 0 && (self.is(i - 1, ".") || self.is(i - 1, "->"))) { continue; }
            if let Some(Name::Frame(f)) = self.lookup(self.text(i)) {
                let f = format!("fc_fr->{f}");
                self.renamed.insert(i, f);
            }
        }
    }

    /// The index after the token closing the group opened at `i`.
    fn group(&self, i: usize) -> Result<usize, String> {
        let (open, shut) = match self.text(i) { "(" => ("(", ")"), "[" => ("[", "]"), "{" => ("{", "}"), t => return Err(format!("expected a group, found `{t}`")) };
        let mut depth = 0usize;
        for j in i..self.toks.len() {
            if self.toks[j].kind != Kind::Punct { continue; }
            let t = self.text(j);
            if t == open { depth += 1; } else if t == shut { depth -= 1; if depth == 0 { return Ok(j + 1); } }
        }
        Err(format!("unclosed `{open}`"))
    }

    /// The index of the `;` (or `,` when `comma`) ending the expression at
    /// `i`, outside every group.
    fn until(&self, mut i: usize, comma: bool) -> Result<usize, String> {
        while i < self.toks.len() {
            match self.text(i) {
                "(" | "[" | "{" if self.toks[i].kind == Kind::Punct => i = self.group(i)?,
                ";" => return Ok(i),
                "," if comma => return Ok(i),
                "}" if self.toks[i].kind == Kind::Punct => return Err("statement ends at `}`".into()),
                _ => i += 1,
            }
        }
        Err("statement doesn't end".into())
    }

    fn block(&mut self, open: usize) -> Result<usize, String> {
        let hot = self.hot[open];
        let close = self.close[open];
        self.scopes.push(HashMap::new());
        let mut i = open + 1;
        while i < close { i = self.statement(i, hot)?; }
        self.scopes.pop();
        Ok(close + 1)
    }

    fn statement(&mut self, i: usize, hot: bool) -> Result<usize, String> {
        let t = self.text(i).to_owned();
        if self.toks[i].kind == Kind::Punct {
            return match t.as_str() {
                "{" => self.block(i),
                ";" => Ok(i + 1),
                _ => self.simple(i, hot),
            };
        }
        if self.ident(i) && self.is(i + 1, ":") && !STATEMENT_WORDS.contains(&t.as_str()) {
            return Ok(i + 2);
        }
        match t.as_str() {
            "if" | "while" | "switch" => {
                let after = self.group(i + 1)?;
                self.names(i + 1, after);
                self.statement(after, false)
            }
            "else" => self.statement(i + 1, false),
            "do" => {
                let after = self.statement(i + 1, false)?;
                if !self.is(after, "while") { return Err("`do` without `while`".into()); }
                let end = self.group(after + 1)?;
                self.names(after + 1, end);
                Ok(end + 1)
            }
            "for" => self.for_loop(i),
            "case" => {
                let mut j = i + 1;
                while !self.is(j, ":") { j += 1; }
                Ok(j + 1)
            }
            "default" => Ok(i + 2),
            "goto" => Ok(i + 3),
            "break" | "continue" => Ok(i + 2),
            "return" => {
                let end = self.until(i + 1, false)?;
                self.names(i + 1, end);
                if end > i + 1 && !self.has_ret { return Err(format!("`{}` returns a value from a function with none", &self.src[self.toks[i].start..self.toks[end].end])); }
                let value = (end > i + 1).then_some((i + 1, end));
                self.rewrites.insert(i, (end + 1, Rewrite::Return { value }));
                Ok(end + 1)
            }
            _ => self.simple(i, hot),
        }
    }

    fn for_loop(&mut self, i: usize) -> Result<usize, String> {
        if !self.is(i + 1, "(") { return Err("`for` without `(`".into()); }
        let header_end = self.group(i + 1)?;
        let body = header_end;
        let hot = self.is(body, "{") && self.hot[body];
        self.scopes.push(HashMap::new());
        let init_end = self.until(i + 2, false)?;
        if self.declares(i + 2)? {
            self.declaration(i + 2, init_end, hot, false)?;
        } else {
            self.names(i + 2, init_end);
        }
        self.names(init_end, header_end);
        let next = self.statement(body, false)?;
        self.scopes.pop();
        Ok(next)
    }

    /// Whether the statement at `i` declares variables. An `Err` when it
    /// might, in a form this pass doesn't read.
    fn declares(&self, i: usize) -> Result<bool, String> {
        if !self.ident(i) || STATEMENT_WORDS.contains(&self.text(i)) { return Ok(false); }
        let first = self.text(i);
        if SPECIFIERS.contains(&first) || self.ident(i + 1) || self.is(i + 1, "*") { return Ok(true); }
        let typeish = first.ends_with("_t") || matches!(first, "int" | "char" | "double" | "float" | "bool" | "void" | "long" | "short")
            || first.starts_with("Fc");
        if typeish && self.is(i + 1, "(") {
            return Err(format!("`{first} (` may declare a function pointer"));
        }
        Ok(false)
    }

    fn simple(&mut self, i: usize, hot: bool) -> Result<usize, String> {
        let end = self.until(i, false)?;
        if self.declares(i)? {
            self.declaration(i, end, hot, true)?;
        } else {
            self.names(i, end);
        }
        Ok(end + 1)
    }

    /// The declaration in tokens `from..end` (`end` is its `;`).
    fn declaration(&mut self, from: usize, end: usize, hot: bool, statement: bool) -> Result<(), String> {
        let is_static = (from..end).any(|j| self.is(j, "static") || self.is(j, "extern") || self.is(j, "typedef"));
        let hoist = hot && !is_static;
        // The first declarator's name: the first identifier after the
        // specifiers that is followed by `=`, `,`, `;` or `[`.
        let name_at = (from + 1..end).find(|&j| self.ident(j) && (j + 1 == end || ["=", ",", ";", "["].contains(&self.text(j + 1))))
            .ok_or_else(|| format!("can't read the declaration `{}`", &self.src[self.toks[from].start..self.toks[end].end]))?;
        if (from..name_at).any(|j| self.is(j, "{") || self.is(j, "(")) {
            return Err(format!("can't read the declaration `{}`", &self.src[self.toks[from].start..self.toks[end].end]));
        }
        let star = (from..name_at).find(|&j| self.is(j, "*")).unwrap_or(name_at);
        let mut base: Vec<String> = (from..star).map(|j| self.text(j).to_owned()).collect();
        if star == name_at { base.retain(|w| w != "const"); }
        let base = base.join(" ");
        let mut inits = Vec::new();
        let mut j = star;
        loop {
            let mut stars = String::new();
            while self.is(j, "*") || self.is(j, "const") { stars.push_str(self.text(j)); stars.push(' '); j += 1; }
            let stars = stars.trim_end().trim_end_matches("const").trim_end().to_owned();
            if !self.ident(j) { return Err("expected a declarator's name".into()); }
            let name = self.text(j).to_owned();
            let name_tok = j;
            j += 1;
            let mut dims = String::new();
            while self.is(j, "[") {
                let shut = self.group(j)?;
                self.names(j, shut);
                dims.push_str(&self.src[self.toks[j].start..self.toks[shut - 1].end]);
                j = shut;
            }
            let init = if self.is(j, "=") {
                let stop = self.until(j + 1, true)?.min(end);
                self.names(j + 1, stop);
                let range = (j + 1, stop);
                j = stop;
                Some(range)
            } else { None };
            let ty = format!("{base} {stars}");
            if hoist {
                let field = self.field(&name, &ty, &dims, self.toks[name_tok].conds)?;
                if let Some((a, z)) = init {
                    if !dims.is_empty() { return Err(format!("initialized array `{name}` in a resumable function")); }
                    inits.push((field.clone(), ty.trim().to_owned(), a, z));
                }
                self.scopes.last_mut().unwrap().insert(name, Name::Frame(field));
            } else {
                self.scopes.last_mut().unwrap().insert(name, Name::Local);
            }
            if j >= end || self.is(j, ";") { break; }
            if !self.is(j, ",") { return Err(format!("unexpected `{}` in a declaration", self.text(j))); }
            j += 1;
        }
        if hoist {
            self.rewrites.insert(from, (if statement { end + 1 } else { end }, Rewrite::Decl { inits, statement }));
        }
        Ok(())
    }

    /// A frame field for `name`, renamed when another declaration with a
    /// different type already took the name.
    fn field(&mut self, name: &str, ty: &str, dims: &str, conds: usize) -> Result<String, String> {
        let decl = |field: &str| format!("{} {field}{dims};", ty.trim());
        let mut field = name.to_owned();
        let mut n = 1;
        loop {
            match self.used.get(&field) {
                None => break,
                Some(existing) if *existing == decl(&field) => return Ok(field),
                Some(_) => { n += 1; field = format!("{name}__{n}"); }
            }
        }
        self.used.insert(field.clone(), decl(&field));
        self.fields.push(Field { decl: decl(&field), conds: self.states[conds].clone() });
        Ok(field)
    }

    /// The source of tokens `from..to` with renames and rewrites applied.
    fn render(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let mut i = from;
        while i < to {
            if i > from { out.push_str(&self.src[self.toks[i - 1].end..self.toks[i].start]); }
            if let Some((end, rewrite)) = self.rewrites.get(&i) {
                out.push_str(&self.rewrite(rewrite));
                i = *end;
                continue;
            }
            match self.renamed.get(&i) {
                Some(r) => out.push_str(r),
                None => out.push_str(self.text(i)),
            }
            i += 1;
        }
        out
    }

    fn rewrite(&self, rewrite: &Rewrite) -> String {
        match rewrite {
            Rewrite::Decl { inits, statement } => {
                let parts: Vec<String> = inits.iter().map(|(field, ty, a, z)| {
                    let value = self.render(*a, *z);
                    let value = if self.is(*a, "{") { format!("({ty}){value}") } else { value };
                    format!("fc_fr->{field} = {value}")
                }).collect();
                if *statement {
                    if parts.is_empty() { ";".into() } else { format!("{};", parts.join("; ")) }
                } else {
                    parts.join(", ")
                }
            }
            Rewrite::Return { value: None } => "return FC_DONE;".into(),
            Rewrite::Return { value: Some((a, z)) } => format!("{{ fc_fr->ret = {}; return FC_DONE; }}", self.render(*a, *z)),
        }
    }
}

/// `body`, the text between a function's braces, made a step function's
/// body. `params` are the parameters' C names, already frame fields.
pub(crate) fn lower(body: &str, params: &[String], has_ret: bool) -> Result<Lowered, String> {
    let wrapped = format!("{{\n{body}}}");
    let (toks, states) = lex(&wrapped)?;
    let n = toks.len();
    let mut pass = Pass { src: &wrapped, toks, states, close: vec![0; n], hot: vec![false; n], scopes: Vec::new(),
        renamed: HashMap::new(), rewrites: HashMap::new(), fields: Vec::new(), used: HashMap::new(), has_ret };
    // Match every brace, and find the resume points.
    let mut open = Vec::new();
    let mut resumes = Vec::new();
    let mut labels = Vec::new();
    for i in 0..n {
        let t = pass.text(i);
        if pass.toks[i].kind == Kind::Punct && t == "{" { open.push(i); }
        else if pass.toks[i].kind == Kind::Punct && t == "}" {
            let o = open.pop().ok_or("unbalanced braces")?;
            pass.close[o] = i;
        } else if let Some(k) = t.strip_prefix("fc_resume_").filter(|_| pass.is(i + 1, ":")) {
            let index = k.parse::<u32>().map_err(|_| format!("bad resume point `{t}`"))?;
            resumes.push(Resume { index, conds: pass.states[pass.toks[i].conds].clone() });
            labels.push(i);
        }
    }
    if !open.is_empty() || n == 0 { return Err("unbalanced braces".into()); }
    for i in 0..n {
        if pass.toks[i].kind == Kind::Punct && pass.text(i) == "{" {
            let c = pass.close[i];
            pass.hot[i] = labels.iter().any(|&l| l > i && l < c);
        }
    }
    let mut top = HashMap::new();
    for p in params { top.insert(p.clone(), Name::Frame(p.clone())); }
    pass.scopes.push(top);
    let end = pass.block(0)?;
    if end != n { return Err("text after the function's body".into()); }
    // The text before the first statement and after the last (whitespace
    // and preprocessor lines) is kept as it was.
    let body = if n == 2 {
        wrapped[2..pass.toks[1].start].to_owned()
    } else {
        let lead = &wrapped[2..pass.toks[1].start];
        let tail = &wrapped[pass.toks[n - 2].end..pass.toks[n - 1].start];
        format!("{lead}{}{tail}", pass.render(1, n - 1))
    };
    Ok(Lowered { body, fields: pass.fields, resumes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locals_before_a_resume_point_move_to_the_frame() {
        let body = "    int64_t t1 = INT64_C(1), t2 = n_0;\n    void *fc_c1 = g__start(t1);\n    fc_resume_1:;\n    { int64_t t3 = t2; use(&t3); }\n    return t2;\n";
        let l = lower(body, &["n_0".into()], true).unwrap();
        assert_eq!(l.fields.iter().map(|f| f.decl.as_str()).collect::<Vec<_>>(), ["int64_t t1;", "int64_t t2;", "void * fc_c1;"]);
        assert!(l.body.contains("fc_fr->t1 = INT64_C(1); fc_fr->t2 = fc_fr->n_0;"), "{}", l.body);
        assert!(l.body.contains("fc_fr->fc_c1 = g__start(fc_fr->t1);"), "{}", l.body);
        // A block with no resume point keeps its own locals.
        assert!(l.body.contains("{ int64_t t3 = fc_fr->t2; use(&t3); }"), "{}", l.body);
        assert!(l.body.contains("{ fc_fr->ret = fc_fr->t2; return FC_DONE; }"), "{}", l.body);
        assert_eq!(l.resumes, vec![Resume { index: 1, conds: vec![] }]);
    }

    #[test]
    fn blocks_without_resume_points_are_left_alone() {
        let body = "    FcBuf t1 = {0}; t1.ptr = t1.small;\n    if (x) {\n        int64_t t2 = 3;\n        f(t2);\n    }\n    return;\n";
        let l = lower(body, &[], false).unwrap();
        assert!(l.fields.is_empty());
        assert_eq!(l.body.replace("return FC_DONE;", "return;"), body);
    }

    #[test]
    fn loops_brace_initializers_and_conditions() {
        let body = "#ifdef FC_DEBUG\n    bool v_1_mv = false; (void)v_1_mv;\n#endif\n    for (size_t t2 = 0; t2 < n_0; t2++) {\n        FcBuf t3 = {0}; t3.ptr = t3.small;\n        s.x = t2;\n#ifdef FC_SIMD\n        fc_resume_4:;\n#endif\n    }\n";
        let l = lower(body, &["n_0".into()], false).unwrap();
        assert_eq!(l.fields, vec![
            Field { decl: "bool v_1_mv;".into(), conds: vec!["defined(FC_DEBUG)".into()] },
            Field { decl: "size_t t2;".into(), conds: vec![] },
            Field { decl: "FcBuf t3;".into(), conds: vec![] },
        ]);
        assert!(l.body.contains("for (fc_fr->t2 = 0; fc_fr->t2 < fc_fr->n_0; fc_fr->t2++) {"), "{}", l.body);
        assert!(l.body.contains("fc_fr->t3 = (FcBuf){0}; fc_fr->t3.ptr = fc_fr->t3.small;"), "{}", l.body);
        assert!(l.body.contains("s.x = fc_fr->t2;"), "{}", l.body);
        assert!(l.body.contains("fc_fr->v_1_mv = false; (void)fc_fr->v_1_mv;"), "{}", l.body);
        assert_eq!(l.resumes[0].conds, vec!["defined(FC_SIMD)".to_string()]);
    }

    #[test]
    fn shadowed_names_and_fields_are_not_renamed() {
        let body = "    int64_t x_1 = 1;\n    fc_resume_1:;\n    { int64_t x_1 = 2; p.x_1 = x_1; }\n    q->x_1 = x_1;\n    { const char *s = \"x_1\"; }\n";
        let l = lower(body, &[], false).unwrap();
        assert!(l.body.contains("{ int64_t x_1 = 2; p.x_1 = x_1; }"), "{}", l.body);
        assert!(l.body.contains("q->x_1 = fc_fr->x_1;"), "{}", l.body);
        assert!(l.body.contains("\"x_1\""), "{}", l.body);
    }

    #[test]
    fn same_name_different_type_gets_another_field() {
        let body = "    {\n        int64_t a = 1;\n        fc_resume_1:;\n        f(a);\n    }\n    {\n        FcStr *a = s;\n        fc_resume_2:;\n        g(a);\n    }\n";
        let l = lower(body, &[], false).unwrap();
        assert_eq!(l.fields.iter().map(|f| f.decl.as_str()).collect::<Vec<_>>(), ["int64_t a;", "FcStr * a__2;"]);
        assert!(l.body.contains("g(fc_fr->a__2);"), "{}", l.body);
        assert!(l.body.contains("f(fc_fr->a);"), "{}", l.body);
    }

    #[test]
    fn unreadable_declarations_are_refused() {
        assert!(lower("    int64_t (*f)(int) = g;\n    fc_resume_1:;\n", &[], false).is_err());
        assert!(lower("    int64_t a[] = {1, 2};\n    fc_resume_1:;\n", &[], false).is_err());
        assert!(lower("    return 1;\n", &[], false).is_err());
    }
}
