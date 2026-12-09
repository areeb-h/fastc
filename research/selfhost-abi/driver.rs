// Standalone research harness, not a production safe FFI library.
use std::hint::black_box;
use std::time::Instant;
extern "C" {
    fn fc_abi_version() -> u32;
    fn fc_abi_init();
    fn fc_abi_finish() -> i32;
    fn fc_abi_keyword(p: *const u8, n: usize, out: *mut i64) -> i32;
    fn fc_abi_keyword_view(p: *const u8, n: usize, out: *mut i64) -> i32;
}
type Call = unsafe extern "C" fn(*const u8, usize, *mut i64) -> i32;
fn call(f: Call, input: &[u8]) -> (i32, i64) {
    let mut out = -99;
    let status = unsafe { f(input.as_ptr(), input.len(), &mut out) };
    (status, out)
}
fn oracle(input: &[u8]) -> (i32, i64) {
    if input.len() > 4096 { return (2, -99); }
    if !input.is_ascii() { return (1, -99); }
    let words = ["fn","type","mut","if","then","else","match","catch","none","while",
        "for","in","return","break","continue","true","false","and","or","not"];
    (0, words.iter().position(|w| w.as_bytes() == input).map_or(0, |i| i as i64 + 1))
}
fn main() {
    unsafe { assert_eq!(fc_abi_version(), 1); fc_abi_init(); }
    let mut corpus: Vec<Vec<u8>> = ["fn","type","mut","if","then","else","match","catch",
        "none","while","for","in","return","break","continue","true","false","and","or","not",
        "", "identifier", "fnx", "FN"].iter().map(|s| s.as_bytes().to_vec()).collect();
    corpus.extend([vec![0], vec![255], vec![65;4096], vec![65;4097]]);
    for a in 0..=255u8 { for b in 0..=255u8 { corpus.push(vec![a,b]); } }
    for input in &corpus {
        let expected = oracle(input);
        assert_eq!(call(fc_abi_keyword, input), expected);
        assert_eq!(call(fc_abi_keyword_view, input), expected);
    }
    println!("validated {} inputs", corpus.len());
    // Debug runtime is intentionally enabled; these are diagnostic timings,
    // not promotion evidence. Alternate order to reduce ordering bias.
    for sample in 0..10 {
        let modes: [(&str, Call);2] = if sample % 2 == 0 {
            [("copy",fc_abi_keyword),("view",fc_abi_keyword_view)]
        } else { [("view",fc_abi_keyword_view),("copy",fc_abi_keyword)] };
        for (name,f) in modes {
            let start = Instant::now();
            for _ in 0..100 { for input in &corpus[..24] {
                black_box(call(f, black_box(input)));
            }}
            println!("{sample},{name},{}",start.elapsed().as_nanos());
        }
    }
    assert_eq!(unsafe { fc_abi_finish() },0);
}
