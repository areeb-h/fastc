//! Strict JSON subset for protocol messages: duplicate keys are rejected.
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct JsonError(pub usize);

struct Parser<'a> {
    input: &'a str,
    pos: usize,
    remaining: usize,
}

pub fn decode(input: &str, max_bytes: usize, max_nodes: usize) -> Result<Json, JsonError> {
    if input.len() > max_bytes { return Err(JsonError(0)); }
    let mut p = Parser { input, pos: 0, remaining: max_nodes };
    let value = p.value(0)?;
    p.space();
    if p.pos != input.len() { return Err(JsonError(p.pos)); }
    Ok(value)
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> { self.input.as_bytes().get(self.pos).copied() }
    fn take(&mut self, b: u8) -> bool {
        if self.peek() == Some(b) { self.pos += 1; true } else { false }
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) { self.pos += 1; }
    }
    fn expect(&mut self, b: u8) -> Result<(), JsonError> {
        if self.take(b) { Ok(()) } else { Err(JsonError(self.pos)) }
    }
    fn literal(&mut self, s: &str, value: Json) -> Result<Json, JsonError> {
        if !self.input[self.pos..].starts_with(s) { return Err(JsonError(self.pos)); }
        self.pos += s.len();
        Ok(value)
    }
    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.space();
        if depth > 64 || self.remaining == 0 { return Err(JsonError(self.pos)); }
        self.remaining -= 1;
        match self.peek() {
            Some(b'n') => self.literal("null", Json::Null),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'"') => self.string().map(Json::String),
            Some(b'-' | b'0'..=b'9') => self.number().map(Json::Number),
            Some(b'[') => {
                self.pos += 1;
                self.space();
                let mut items = Vec::new();
                if !self.take(b']') {
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.space();
                        if self.take(b']') { break; }
                        self.expect(b',')?;
                    }
                }
                Ok(Json::Array(items))
            }
            Some(b'{') => {
                self.pos += 1;
                self.space();
                let mut items = BTreeMap::new();
                if !self.take(b'}') {
                    loop {
                        self.space();
                        let key = self.string()?;
                        self.space();
                        self.expect(b':')?;
                        let value = self.value(depth + 1)?;
                        if items.insert(key, value).is_some() { return Err(JsonError(self.pos)); }
                        self.space();
                        if self.take(b'}') { break; }
                        self.expect(b',')?;
                    }
                }
                Ok(Json::Object(items))
            }
            _ => Err(JsonError(self.pos)),
        }
    }
    fn digits(&mut self) -> Result<(), JsonError> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) { self.pos += 1; }
        if start == self.pos { Err(JsonError(self.pos)) } else { Ok(()) }
    }
    fn number(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        self.take(b'-');
        if !self.take(b'0') { self.digits()?; }
        if self.take(b'.') { self.digits()?; }
        if self.take(b'e') || self.take(b'E') {
            if !self.take(b'+') { self.take(b'-'); }
            self.digits()?;
        }
        Ok(self.input[start..self.pos].into())
    }
    fn hex4(&mut self) -> Result<u16, JsonError> {
        let mut value = 0;
        for _ in 0..4 {
            let digit = self.peek().and_then(|b| (b as char).to_digit(16))
                .ok_or(JsonError(self.pos))?;
            self.pos += 1;
            value = value * 16 + digit as u16;
        }
        Ok(value)
    }
    fn string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let ch = self.input[self.pos..].chars().next().ok_or(JsonError(self.pos))?;
            self.pos += ch.len_utf8();
            match ch {
                '"' => return Ok(out),
                '\\' => {
                    let escaped = self.peek().ok_or(JsonError(self.pos))?;
                    if !escaped.is_ascii() { return Err(JsonError(self.pos)); }
                    self.pos += 1;
                    out.push(match escaped {
                        b'"' => '"', b'\\' => '\\', b'/' => '/',
                        b'b' => '\u{8}', b'f' => '\u{c}', b'n' => '\n',
                        b'r' => '\r', b't' => '\t',
                        b'u' => {
                            let high = self.hex4()?;
                            let scalar = if (0xd800..=0xdbff).contains(&high) {
                                self.expect(b'\\')?;
                                self.expect(b'u')?;
                                let low = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) { return Err(JsonError(self.pos)); }
                                0x10000 + ((u32::from(high) - 0xd800) << 10) + u32::from(low) - 0xdc00
                            } else { u32::from(high) };
                            char::from_u32(scalar).ok_or(JsonError(self.pos))?
                        }
                        _ => return Err(JsonError(self.pos)),
                    });
                }
                '\u{0}'..='\u{1f}' => return Err(JsonError(self.pos)),
                _ => out.push(ch),
            }
        }
    }
}

#[test]
fn unicode_and_exact_numbers() {
    assert_eq!(decode(r#"["\uD83D\uDE00",9007199254740993,-0.2e+10,true,null]"#, 1024, 16).unwrap(),
        Json::Array(vec![Json::String("😀".into()), Json::Number("9007199254740993".into()),
            Json::Number("-0.2e+10".into()), Json::Bool(true), Json::Null]));
    assert_eq!(decode(r#"{"a":1}"#, 1024, 16).unwrap(),
        Json::Object(BTreeMap::from([("a".into(), Json::Number("1".into()))])));
}

#[test]
fn malformed_and_budgeted_json() {
    for s in [r#"{"a":1,"\u0061":2}"#, "[1,]", "01", "1.", "1e+", "-", "true false",
        r#""\uD800""#, r#""\uDC00""#, r#""\uD800\u0041""#, "\"\n\"", r#""\é""#, "{"] {
        assert!(decode(s, 1024, 128).is_err(), "{s}");
    }
    assert!(decode("[1,2]", 1024, 2).is_err());
    assert!(decode("null", 3, 1).is_err());
    assert!(decode(&format!("{}0{}", "[".repeat(65), "]".repeat(65)), 1024, 128).is_err());
}


/// Encode without exceeding the output budget, including escape expansion.
pub fn encode(value: &Json, max_bytes: usize, max_nodes: usize) -> Result<String, JsonError> {
    let mut writer = Encoder { out: String::new(), max_bytes, remaining: max_nodes };
    writer.value(value, 0)?;
    Ok(writer.out)
}

struct Encoder {
    out: String,
    max_bytes: usize,
    remaining: usize,
}

impl Encoder {
    fn push(&mut self, s: &str) -> Result<(), JsonError> {
        if s.len() > self.max_bytes - self.out.len() {
            return Err(JsonError(self.out.len()));
        }
        self.out.push_str(s);
        Ok(())
    }

    fn string(&mut self, s: &str) -> Result<(), JsonError> {
        self.push("\"")?;
        for ch in s.chars() {
            match ch {
                '"' => self.push("\\\"")?,
                '\\' => self.push("\\\\")?,
                '\n' => self.push("\\n")?,
                '\r' => self.push("\\r")?,
                '\t' => self.push("\\t")?,
                '\u{0}'..='\u{1f}' => self.push(&format!("\\u{:04x}", ch as u32))?,
                _ => self.push(ch.encode_utf8(&mut [0; 4]))?,
            }
        }
        self.push("\"")
    }

    fn value(&mut self, value: &Json, depth: usize) -> Result<(), JsonError> {
        if depth > 64 || self.remaining == 0 { return Err(JsonError(self.out.len())); }
        self.remaining -= 1;
        match value {
            Json::Null => self.push("null"),
            Json::Bool(b) => self.push(if *b { "true" } else { "false" }),
            Json::Number(n) => {
                if n.len() > self.max_bytes - self.out.len() { return Err(JsonError(self.out.len())); }
                let mut parser = Parser { input: n, pos: 0, remaining: 1 };
                if !matches!(parser.peek(), Some(b'-' | b'0'..=b'9')) {
                    return Err(JsonError(self.out.len()));
                }
                parser.number()?;
                if parser.pos != n.len() { return Err(JsonError(self.out.len())); }
                self.push(n)
            }
            Json::String(s) => self.string(s),
            Json::Array(items) => {
                self.push("[")?;
                for (i, item) in items.iter().enumerate() {
                    if i != 0 { self.push(",")?; }
                    self.value(item, depth + 1)?;
                }
                self.push("]")
            }
            Json::Object(items) => {
                self.push("{")?;
                for (i, (key, item)) in items.iter().enumerate() {
                    if i != 0 { self.push(",")?; }
                    self.string(key)?;
                    self.push(":")?;
                    self.value(item, depth + 1)?;
                }
                self.push("}")
            }
        }
    }
}

#[test]
fn encoding_roundtrip_and_limits() {
    let value = decode(r#"{"z":[true,null,-1.2e9],"a":"\u0000\n😀\"\\","n":9007199254740993}"#, 1024, 32).unwrap();
    let encoded = encode(&value, 1024, 32).unwrap();
    assert!(encoded.starts_with(r#"{"a":"\u0000"#));
    assert_eq!(decode(&encoded, 1024, 32).unwrap(), value);
    assert_eq!(encode(&value, encoded.len(), 32).unwrap(), encoded);
    assert!(encode(&value, encoded.len()-1, 32).is_err());
    assert!(encode(&value, 1024, 1).is_err());
    for n in ["", "01", "NaN", "1,2", "1 ", "+1", "1e"] {
        assert!(encode(&Json::Number(n.into()), 1024, 1).is_err());
    }
    for ch in (0..=31).map(|n| char::from_u32(n).unwrap()) {
        let value = Json::String(ch.to_string());
        let encoded = encode(&value, 32, 1).unwrap();
        assert_eq!(decode(&encoded, 32, 1).unwrap(), value);
    }
}
