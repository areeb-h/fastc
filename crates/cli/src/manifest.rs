//! `fastc.toml` and `fastc.lock` (ADR 0051): the subset of TOML they use,
//! parsed here. Tables, strings, whole numbers, `true` and `false`,
//! one-line lists of strings and one-line tables of strings; anything
//! else is an error naming its line. The only dotted table names are
//! `[database.NAME]` (ADR 0083 section 2).

#[derive(Debug, PartialEq)]
pub(super) enum Value {
    Str(String),
    /// Digits, with `_` between them allowed: `65_536`.
    Int(u64),
    Bool(bool),
    List(Vec<String>),
    Table(Vec<(String, String)>),
}

pub(super) struct Entry {
    pub key: String,
    pub value: Value,
    pub line: usize,
}

pub(super) struct Section {
    pub name: String,
    /// `[[name]]`: one of several tables of that name.
    pub many: bool,
    pub entries: Vec<Entry>,
    pub line: usize,
}

/// Parses `text`; an error is `file:line: message`.
pub(super) fn parse(text: &str, file: &str) -> Result<Vec<Section>, String> {
    let mut sections: Vec<Section> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let at = |message: &str| format!("{file}:{line}: {message}");
        let rest = strip_comment(raw).map_err(&at)?.trim();
        if rest.is_empty() {
            continue;
        }
        if let Some(name) = rest.strip_prefix("[[").and_then(|r| r.strip_suffix("]]")) {
            sections.push(Section { name: bare_key(name.trim()).map_err(&at)?, many: true, entries: Vec::new(), line });
            continue;
        }
        if let Some(name) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            let name = match name.trim().split_once('.') {
                Some(("database", db)) => format!("database.{}", database_name(db.trim()).map_err(&at)?),
                _ => bare_key(name.trim()).map_err(&at)?,
            };
            if sections.iter().any(|s| s.name == name && !s.many) {
                return Err(at(&format!("[{name}] is written twice")));
            }
            sections.push(Section { name, many: false, entries: Vec::new(), line });
            continue;
        }
        let (key, value) = rest.split_once('=').ok_or_else(|| at("expected `key = value` or a `[table]`"))?;
        let key = bare_key(key.trim()).map_err(&at)?;
        let value = parse_value(value.trim()).map_err(|m| at(&m))?;
        let section = sections.last_mut().ok_or_else(|| at("this goes under a `[table]`, like `[package]`"))?;
        if section.entries.iter().any(|e| e.key == key) {
            return Err(at(&format!("`{key}` is set twice")));
        }
        section.entries.push(Entry { key, value, line });
    }
    Ok(sections)
}

/// The line with any `#` comment removed, minding `#` inside strings.
fn strip_comment(line: &str) -> Result<&str, &'static str> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '#' if !quoted => return Ok(&line[..i]),
            _ => {}
        }
    }
    if quoted { Err("this string has no closing quote") } else { Ok(line) }
}

fn bare_key(key: &str) -> Result<String, &'static str> {
    if !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        Ok(key.to_string())
    } else {
        Err("names here are letters, digits, `_` and `-`")
    }
}

/// A database's name: it is also written in source (`sql ledger { }`),
/// so it is a Fastc name, without `-` (docs/native-data/db0.md section 2).
fn database_name(name: &str) -> Result<String, &'static str> {
    let mut b = name.bytes();
    if b.next().is_some_and(|c| c.is_ascii_alphabetic()) && b.all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        Ok(name.to_string())
    } else {
        Err("a database's name is letters, digits and `_`, starting with a letter: `[database.main]`")
    }
}

fn parse_value(text: &str) -> Result<Value, String> {
    match text {
        "true" => return Ok(Value::Bool(true)),
        "false" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if let Some(inner) = text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        let mut items = Vec::new();
        for part in split_top(inner)? {
            items.push(string(&part)?);
        }
        return Ok(Value::List(items));
    }
    if let Some(inner) = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
        let mut fields: Vec<(String, String)> = Vec::new();
        for part in split_top(inner)? {
            let (k, v) = part.split_once('=').ok_or("expected `key = \"value\"` inside `{ }`")?;
            let k = bare_key(k.trim())?;
            if fields.iter().any(|(f, _)| *f == k) {
                return Err(format!("`{k}` is set twice"));
            }
            fields.push((k, string(v.trim())?));
        }
        return Ok(Value::Table(fields));
    }
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        let digits = text.replace('_', "");
        if text.ends_with('_') || text.contains("__") || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("expected a whole number, like `65536` or `65_536`, found `{text}`"));
        }
        return digits.parse().map(Value::Int).map_err(|_| format!("`{text}` is too large"));
    }
    Ok(Value::Str(string(text)?))
}

/// The comma-separated parts of a one-line list or table, minding commas
/// inside strings. A trailing comma is allowed.
fn split_top(inner: &str) -> Result<Vec<String>, String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in inner.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(std::mem::take(&mut current).trim().to_string());
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    let last = current.trim().to_string();
    if !last.is_empty() {
        parts.push(last);
    }
    if parts.iter().any(String::is_empty) {
        return Err("an empty item between commas".into());
    }
    Ok(parts)
}

fn string(text: &str) -> Result<String, String> {
    let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'))
        .ok_or_else(|| format!("expected a string in double quotes, found `{text}`"))?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                _ => return Err("the only escapes here are \\\" and \\\\".into()),
            },
            '"' => return Err("a quote inside a string needs a backslash: \\\"".into()),
            c => out.push(c),
        }
    }
    Ok(out)
}

/// `text` as a quoted string, for writing.
pub(super) fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_subset() {
        let text = "# a project\n[package]\nname = \"app\" # trailing\n\n[dependencies]\n\
            json = { git = \"https://x/y#z\", rev = \"abc\" }\n[[package]]\nlist = [\"a\", \"b\",]\n";
        let sections = parse(text, "fastc.toml").unwrap();
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].entries[0].value, Value::Str("app".into()));
        assert_eq!(sections[1].entries[0].value,
            Value::Table(vec![("git".into(), "https://x/y#z".into()), ("rev".into(), "abc".into())]));
        assert!(sections[2].many);
        assert_eq!(sections[2].entries[0].value, Value::List(vec!["a".into(), "b".into()]));
        assert_eq!(sections[1].entries[0].line, 6);
    }

    #[test]
    fn errors_name_the_line() {
        let error = |text: &str| parse(text, "fastc.toml").err().unwrap();
        assert_eq!(error("name = \"x\"\n"), "fastc.toml:1: this goes under a `[table]`, like `[package]`");
        assert_eq!(error("[package]\nname = x\n"), "fastc.toml:2: expected a string in double quotes, found `x`");
        assert_eq!(error("[log]\nbuffer = 64__0\n"), "fastc.toml:2: expected a whole number, like `65536` or `65_536`, found `64__0`");
        assert_eq!(parse("[log]\nbuffer = 65_536\n", "f").unwrap()[0].entries[0].value, Value::Int(65536));
        assert_eq!(error("[a]\nx = \"1\"\nx = \"2\"\n"), "fastc.toml:3: `x` is set twice");
        assert_eq!(error("[a]\nx = \"open\n"), "fastc.toml:2: this string has no closing quote");
        assert_eq!(error("[a]\nx = { y = 1 }\n"), "fastc.toml:2: expected a string in double quotes, found `1`");
    }

    #[test]
    fn quoting_round_trips() {
        let text = format!("[a]\nx = {}\n", quote("say \"hi\" \\ there"));
        let sections = parse(&text, "f").unwrap();
        assert_eq!(sections[0].entries[0].value, Value::Str("say \"hi\" \\ there".into()));
    }
}
