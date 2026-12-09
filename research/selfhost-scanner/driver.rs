//! Independent restricted Rust scanner plus differential and timing harness.
use fastc_syntax::lexer::{keyword, lex, Kw, Sym, Tok};
use std::{ffi::c_void, hint::black_box, time::Instant};

extern "C" {
    fn scanner_init(debug: i32);
    fn scanner_finish() -> i32;
    fn scanner_text(bytes: *const u8, len: usize) -> *mut c_void;
    fn scanner_text_free(text: *mut c_void);
    fn scanner_keyword(text: *mut c_void, span: i32) -> i64;
    fn scanner_tokens(text: *mut c_void, out: *mut i64, capacity: usize, span: i32) -> usize;
    fn scanner_digest(text: *mut c_void, span: i32) -> u64;
    fn scanner_keywords(words: *const *mut c_void, len: usize, span: i32) -> u64;
    #[cfg(allocation_metrics)] fn scanner_count_start();
    #[cfg(allocation_metrics)] fn scanner_count_calls() -> u64;
    #[cfg(allocation_metrics)] fn scanner_count_bytes() -> u64;
    #[cfg(allocation_metrics)] fn scanner_count_stop();
}
#[cfg(string_match_comparison)]
extern "C" {
    fn auto_scanner_keyword(text: *mut c_void, span: i32) -> i64;
    fn auto_scanner_tokens(text: *mut c_void, out: *mut i64, capacity: usize, span: i32) -> usize;
    fn auto_scanner_digest(text: *mut c_void, span: i32) -> u64;
    fn auto_scanner_keywords(words: *const *mut c_void, len: usize, span: i32) -> u64;
}
fn fastc_modes() -> &'static [i32] {
    if cfg!(string_match_comparison) { &[0, 1, 2] } else { &[0, 1] }
}
unsafe fn fc_keyword(text: *mut c_void, mode: i32) -> i64 {
    #[cfg(string_match_comparison)]
    if mode == 2 { return auto_scanner_keyword(text, 0); }
    scanner_keyword(text, mode)
}
unsafe fn fc_digest(text: *mut c_void, mode: i32) -> u64 {
    #[cfg(string_match_comparison)]
    if mode == 2 { return auto_scanner_digest(text, 0); }
    scanner_digest(text, mode)
}
unsafe fn fc_keywords(words: *const *mut c_void, len: usize, mode: i32) -> u64 {
    #[cfg(string_match_comparison)]
    if mode == 2 { return auto_scanner_keywords(words, len, 0); }
    scanner_keywords(words, len, mode)
}
fn implementation_mode(name: &str) -> i32 {
    match name { "fastc_auto" => 2, "fastc_span" => 1, _ => 0 }
}
struct Text(*mut c_void);
impl Text {
    fn new(s: &str) -> Self { Self(unsafe { scanner_text(s.as_ptr(), s.len()) }) }
}
impl Drop for Text { fn drop(&mut self) { unsafe { scanner_text_free(self.0) } } }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
struct Token { kind: i64, start: i64, end: i64 }
fn kw_id(word: &str) -> i64 {
    match keyword(word) {
        Some(Kw::Fn) => 1, Some(Kw::Type) => 2, Some(Kw::Mut) => 3,
        Some(Kw::If) => 4, Some(Kw::Then) => 5, Some(Kw::Else) => 6,
        Some(Kw::Match) => 7, Some(Kw::Catch) => 8, Some(Kw::None) => 9,
        Some(Kw::While) => 10, Some(Kw::For) => 11, Some(Kw::In) => 12,
        Some(Kw::Return) => 13, Some(Kw::Break) => 14, Some(Kw::Continue) => 15,
        Some(Kw::True) => 16, Some(Kw::False) => 17, Some(Kw::And) => 18,
        Some(Kw::Or) => 19, Some(Kw::Not) => 20, None => 0,
    }
}
// Control: give Rust the same length/byte specialization as Fastc.
fn rust_keyword_span(src: &str, start: usize, end: usize) -> i64 {
    let b = src.as_bytes();
    let n = end - start;
    if n == 2 {
        if b[start + 0] == 102 && b[start + 1] == 110 { return 1; }
        if b[start + 0] == 105 && b[start + 1] == 102 { return 4; }
        if b[start + 0] == 105 && b[start + 1] == 110 { return 12; }
        if b[start + 0] == 111 && b[start + 1] == 114 { return 19; }
    }
    if n == 3 {
        if b[start + 0] == 109 && b[start + 1] == 117 && b[start + 2] == 116 { return 3; }
        if b[start + 0] == 102 && b[start + 1] == 111 && b[start + 2] == 114 { return 11; }
        if b[start + 0] == 97 && b[start + 1] == 110 && b[start + 2] == 100 { return 18; }
        if b[start + 0] == 110 && b[start + 1] == 111 && b[start + 2] == 116 { return 20; }
    }
    if n == 4 {
        if b[start + 0] == 116 && b[start + 1] == 121 && b[start + 2] == 112 && b[start + 3] == 101 { return 2; }
        if b[start + 0] == 116 && b[start + 1] == 104 && b[start + 2] == 101 && b[start + 3] == 110 { return 5; }
        if b[start + 0] == 101 && b[start + 1] == 108 && b[start + 2] == 115 && b[start + 3] == 101 { return 6; }
        if b[start + 0] == 110 && b[start + 1] == 111 && b[start + 2] == 110 && b[start + 3] == 101 { return 9; }
        if b[start + 0] == 116 && b[start + 1] == 114 && b[start + 2] == 117 && b[start + 3] == 101 { return 16; }
    }
    if n == 5 {
        if b[start + 0] == 109 && b[start + 1] == 97 && b[start + 2] == 116 && b[start + 3] == 99 && b[start + 4] == 104 { return 7; }
        if b[start + 0] == 99 && b[start + 1] == 97 && b[start + 2] == 116 && b[start + 3] == 99 && b[start + 4] == 104 { return 8; }
        if b[start + 0] == 119 && b[start + 1] == 104 && b[start + 2] == 105 && b[start + 3] == 108 && b[start + 4] == 101 { return 10; }
        if b[start + 0] == 98 && b[start + 1] == 114 && b[start + 2] == 101 && b[start + 3] == 97 && b[start + 4] == 107 { return 14; }
        if b[start + 0] == 102 && b[start + 1] == 97 && b[start + 2] == 108 && b[start + 3] == 115 && b[start + 4] == 101 { return 17; }
    }
    if n == 6 {
        if b[start + 0] == 114 && b[start + 1] == 101 && b[start + 2] == 116 && b[start + 3] == 117 && b[start + 4] == 114 && b[start + 5] == 110 { return 13; }
    }
    if n == 8 {
        if b[start + 0] == 99 && b[start + 1] == 111 && b[start + 2] == 110 && b[start + 3] == 116 && b[start + 4] == 105 && b[start + 5] == 110 && b[start + 6] == 117 && b[start + 7] == 101 { return 15; }
    }
    0
}
#[inline(never)]
fn rust_scan(src: &str, span: bool) -> Vec<Token> {
    let b = src.as_bytes();
    let mut result = Vec::new();
    let mut pos = 0;
    while pos < b.len() {
        let start = pos;
        let c = b[pos];
        pos += 1;
        let kind = match c {
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            b'#' => { while pos < b.len() && b[pos] != b'\n' { pos += 1; } continue; }
            b'_' | b'a'..=b'z' | b'A'..=b'Z' => {
                while pos < b.len() && (b[pos] == b'_' || b[pos].is_ascii_alphanumeric()) { pos += 1; }
                if span { rust_keyword_span(src, start, pos) } else { kw_id(&src[start..pos]) }
            }
            b'0'..=b'9' => { while pos < b.len() && b[pos].is_ascii_digit() { pos += 1; } 21 }
            b'(' | b')' | b'{' | b'}' | b'[' | b']' | b'=' | b',' | b'+' | b'-' | b'*' | b'/' => 100 + i64::from(c),
            _ => -1,
        };
        result.push(Token { kind, start: start as i64, end: pos as i64 });
    }
    result
}
fn fastc_tokens(text: &Text, len: usize, span: i32) -> Vec<Token> {
    let mut result = vec![Token { kind: 0, start: 0, end: 0 }; len];
    let n = unsafe {
        #[cfg(string_match_comparison)]
        if span == 2 { auto_scanner_tokens(text.0, result.as_mut_ptr().cast(), len, 0) }
        else { scanner_tokens(text.0, result.as_mut_ptr().cast(), len, span) }
        #[cfg(not(string_match_comparison))]
        scanner_tokens(text.0, result.as_mut_ptr().cast(), len, span)
    };
    result.truncate(n);
    result
}
fn digest(tokens: &[Token]) -> u64 {
    tokens.iter().flat_map(|t| [t.kind, t.start, t.end]).fold(0u64, |h, v| h.wrapping_mul(31).wrapping_add(v as u64))
}
#[inline(never)]
fn rust_digest(src: &str, span: bool) -> u64 { digest(&rust_scan(src, span)) }
#[inline(never)]
fn rust_keywords(words: &[String], span: bool) -> u64 {
    words.iter().fold(0u64, |h, w| h.wrapping_mul(31).wrapping_add(if span { rust_keyword_span(w, 0, w.len()) as u64 } else { kw_id(w) as u64 }))
}
fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13; *state ^= *state >> 7; *state ^= *state << 17; *state
}
fn words() -> Vec<String> {
    let mut words: Vec<String> = "fn type mut if then else match catch none while for in return break continue true false and or not".split_whitespace().map(str::to_owned).collect();
    let keywords = words.clone();
    words.push(String::new());
    for k in keywords {
        words.extend([format!("{k}_"), format!("_{k}"), k.to_uppercase(), format!("{k}0"), k[..k.len()-1].to_owned()]);
    }
    let mut state = 0xabcdef123456789u64;
    for _ in 0..4096 {
        let len = (random(&mut state) % 20 + 1) as usize;
        words.push((0..len).map(|_| (b'a' + (random(&mut state) % 26) as u8) as char).collect());
    }
    words
}
fn check() {
    assert_eq!(rust_scan("fn a9 = 12 @", false), vec![
        Token { kind: 1, start: 0, end: 2 },
        Token { kind: 0, start: 3, end: 5 },
        Token { kind: 161, start: 6, end: 7 },
        Token { kind: 21, start: 8, end: 10 },
        Token { kind: -1, start: 11, end: 12 },
    ]);
    let mut keyword_cases = 0;
    for w in words() {
        let text = Text::new(&w);
        for &span in fastc_modes() {
            assert_eq!(unsafe { fc_keyword(text.0, span) }, kw_id(&w), "keyword {w:?} span={span}");
        }
        assert_eq!(rust_keyword_span(&w, 0, w.len()), kw_id(&w));
        keyword_cases += 1;
    }
    let mut cases = vec!["fn a9 = 12 @".into(), String::new(), " \t\r\n#comment".into(), "fn x = 123\nreturn x".into(), "é😀\0\";:.!".into(), "x".repeat(8192), "9".repeat(8192)];
    for byte in 0..=127 { cases.push(char::from(byte).to_string()); }
    let mut state = 0x123456789abcdefu64;
    let alphabet = b"abcXYZ_019 fn\n\r\t#(){}[]=,+-*/:;.!\"";
    for _ in 0..2000 {
        let len = (random(&mut state) % 513) as usize;
        cases.push((0..len).map(|_| alphabet[random(&mut state) as usize % alphabet.len()] as char).collect());
    }
    for src in &cases {
        let t = Text::new(src);
        let expected = rust_scan(src, false);
        assert_eq!(rust_scan(src, true), expected);
        for &span in fastc_modes() {
            assert_eq!(fastc_tokens(&t, src.len(), span), expected, "source {src:?} span={span}");
            assert_eq!(unsafe { fc_digest(t.0, span) }, digest(&expected));
        }
    }
    // Compare directly with the production lexer on valid overlapping inputs.
    // Newline/EOF normalization is intentionally outside the restricted contract.
    let mut actual_lexer_cases = 0;
    for _ in 0..300 {
        let mut src = String::new();
        for _ in 0..80 {
            let parts = ["fn", "value", "return", "123", "_a2", "(", ")", "{", "}", "[", "]", "=", ",", "+", "-", "*", "/", "# comment\n", "\n"];
            src.push_str(parts[random(&mut state) as usize % parts.len()]); src.push(' ');
        }
        let (tokens, diags) = lex(&src, 0);
        assert!(diags.is_empty(), "{diags:?}");
        let actual: Vec<Token> = tokens.iter().filter_map(|t| {
            let kind = match &t.tok {
                Tok::Newline | Tok::Eof => return None,
                Tok::Kw(_) => kw_id(&src[t.span.start as usize..t.span.end as usize]),
                Tok::Ident(_) => 0, Tok::Int(_) => 21,
                Tok::Sym(s) => 100 + i64::from(match s {
                    Sym::LParen => b'(', Sym::RParen => b')', Sym::LBrace => b'{', Sym::RBrace => b'}',
                    Sym::LBracket => b'[', Sym::RBracket => b']', Sym::Eq => b'=', Sym::Comma => b',',
                    Sym::Plus => b'+', Sym::Minus => b'-', Sym::Star => b'*', Sym::Slash => b'/',
                    _ => panic!("unexpected symbol {s:?}"),
                }), _ => panic!("unexpected token {:?}", t.tok),
            };
            Some(Token { kind, start: t.span.start.into(), end: t.span.end.into() })
        }).collect();
        let text = Text::new(&src);
        for &span in fastc_modes() { assert_eq!(fastc_tokens(&text, src.len(), span), actual); }
        actual_lexer_cases += 1;
    }
    println!("checked keywords={keyword_cases} scanner={} production_lexer={actual_lexer_cases}", cases.len());
}
fn corpus(name: &str) -> String {
    let line = match name {
        "keywords" => "fn type mut if then else match catch none while for in return break continue true false and or not\n",
        "identifiers" => "customer_id transaction_total amount_in_currency queue_item account_number assigned_operator settlement_date\n",
        "mixed" => "fn calculate(value) { mut total = 123 + value * 17 return total } # comment\n",
        _ => panic!("unknown corpus"),
    };
    line.repeat((65536 / line.len()).max(1))
}
fn bench() {
    let word_list = words();
    let texts: Vec<Text> = word_list.iter().map(|w| Text::new(w)).collect();
    let handles: Vec<*mut c_void> = texts.iter().map(|t| t.0).collect();
    for name in ["keywords", "identifiers", "mixed", "keyword_lookup"] {
        let src = if name == "keyword_lookup" { String::new() } else { corpus(name) };
        let text = Text::new(&src);
        let expected = if name == "keyword_lookup" { rust_keywords(&word_list, false) } else { rust_digest(&src, false) };
        let reps = if name == "keyword_lookup" { 1000 } else { 100 };
        for sample in 0..11 {
            // Warm-up is sample zero; alternate order to reduce ordering bias.
            let mut implementations = vec!["rust", "fastc_copy", "fastc_span", "rust_span"];
            if cfg!(string_match_comparison) { implementations.push("fastc_auto"); }
            let rotation = sample % implementations.len();
            implementations.rotate_left(rotation);
            for implementation in implementations {
                let started = Instant::now();
                let mut result = 0;
                for _ in 0..reps {
                    let value = match (implementation, name) {
                        ("rust" | "rust_span", "keyword_lookup") => rust_keywords(black_box(&word_list), implementation == "rust_span"),
                        (_, "keyword_lookup") => unsafe { fc_keywords(black_box(handles.as_ptr()), handles.len(), implementation_mode(implementation)) },
                        ("rust" | "rust_span", _) => rust_digest(black_box(&src), implementation == "rust_span"),
                        _ => unsafe { fc_digest(black_box(text.0), implementation_mode(implementation)) },
                    };
                    assert_eq!(value, expected);
                    result ^= black_box(value);
                }
                black_box(result);
                let elapsed = started.elapsed().as_nanos();
                if sample != 0 {
                    println!("{name},{implementation},{sample},{reps},{},{elapsed}", if name == "keyword_lookup" { word_list.len() } else { src.len() });
                }
            }
        }
    }
}
#[cfg(allocation_metrics)]
mod metrics {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static CALLS: AtomicU64 = AtomicU64::new(0);
    pub static BYTES: AtomicU64 = AtomicU64::new(0);
    pub struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 { CALLS.fetch_add(1, Relaxed); BYTES.fetch_add(l.size() as u64, Relaxed); System.alloc(l) }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) { System.dealloc(p,l); }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { CALLS.fetch_add(1, Relaxed); BYTES.fetch_add(n as u64, Relaxed); System.realloc(p,l,n) }
    }
    #[global_allocator] static ALLOC: Counting = Counting;
}
#[cfg(allocation_metrics)]
fn allocation_counts() {
    use std::sync::atomic::Ordering::Relaxed;
    for name in ["keywords", "identifiers", "mixed"] {
        let src = corpus(name); let text = Text::new(&src);
        for span in [false, true] {
            metrics::CALLS.store(0, Relaxed); metrics::BYTES.store(0, Relaxed);
            black_box(rust_digest(black_box(&src), span));
            let calls = metrics::CALLS.load(Relaxed); let bytes = metrics::BYTES.load(Relaxed);
            println!("{name},{},{calls},{bytes}", if span { "rust_span" } else { "rust" });
        }
        for &span in fastc_modes() { unsafe {
            scanner_count_start(); black_box(fc_digest(black_box(text.0), span));
            let calls = scanner_count_calls(); let bytes = scanner_count_bytes(); scanner_count_stop();
            println!("{name},fastc_{},{calls},{bytes}", match span { 0 => "copy", 1 => "span", _ => "auto" });
        }}
    }
}
fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "check".into());
    unsafe { scanner_init(i32::from(mode == "check")); }
    match mode.as_str() {
        "check" => check(), "bench" => bench(),
        #[cfg(allocation_metrics)] "allocations" => allocation_counts(),
        _ => panic!("unknown mode"),
    }
    assert_eq!(unsafe { scanner_finish() }, 0);
}
