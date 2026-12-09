// Independent Rust oracle for the compiler-generated export.
use std::hint::black_box;
use std::time::Instant;
extern "C" {
    fn fc_abi_version() -> u32;
    fn fc_abi_init();
    fn fc_abi_finish() -> i32;
    fn fc_abi_keyword(p: *const u8, n: usize, out: *mut i64) -> i32;
}
fn native(s: &[u8]) -> (i32, i64) {
    let mut out = -99;
    let status = unsafe { fc_abi_keyword(s.as_ptr(), s.len(), &mut out) };
    (status, out)
}
const WORDS: [&str;20] = ["fn","type","mut","if","then","else","match","catch",
    "none","while","for","in","return","break","continue","true","false","and","or","not"];
fn rust(s: &[u8]) -> (i32, i64) {
    if s.len() > 4096 { return (2,-99); }
    if !s.is_ascii() { return (1,-99); }
    let id = match s {
        b"fn" => 1,
        b"type" => 2,
        b"mut" => 3,
        b"if" => 4,
        b"then" => 5,
        b"else" => 6,
        b"match" => 7,
        b"catch" => 8,
        b"none" => 9,
        b"while" => 10,
        b"for" => 11,
        b"in" => 12,
        b"return" => 13,
        b"break" => 14,
        b"continue" => 15,
        b"true" => 16,
        b"false" => 17,
        b"and" => 18,
        b"or" => 19,
        b"not" => 20,
        _ => 0,
    };
    (0,id)
}
fn main() {
    unsafe { assert_eq!(fc_abi_version(),1); fc_abi_init(); }
    let mut inputs: Vec<Vec<u8>> = WORDS.iter().map(|s| s.as_bytes().to_vec()).collect();
    inputs.extend([vec![], b"identifier".to_vec(), vec![65;4096], vec![65;4097]]);
    for a in 0..=255u8 { for b in 0..=255u8 { inputs.push(vec![a,b]); } }
    for s in &inputs { assert_eq!(native(s),rust(s)); }
    let mut out = -99;
    unsafe {
        assert_eq!(fc_abi_keyword(std::ptr::null(),1,&mut out),1);
        assert_eq!(out,-99);
        assert_eq!(fc_abi_keyword(std::ptr::null(),0,&mut out),0);
        assert_eq!(out,0);
        assert_eq!(fc_abi_keyword(b"fn".as_ptr(),2,std::ptr::null_mut()),1);
    }
    println!("validated {} inputs plus null contracts",inputs.len());
    for sample in 0..20 {
        let modes: [(&str,fn(&[u8])->(i32,i64));2] = if sample%2==0 {
            [("rust",rust),("fastc",native)]
        } else { [("fastc",native),("rust",rust)] };
        for (name,f) in modes {
            let start=Instant::now();
            for _ in 0..10000 { for s in &inputs[..22] { black_box(f(black_box(s))); } }
            println!("{sample},{name},{}",start.elapsed().as_nanos());
        }
    }
    assert_eq!(unsafe { fc_abi_finish() },0);
}
