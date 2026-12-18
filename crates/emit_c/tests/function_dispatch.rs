//! The C of a call through a function value (ADR 0008): the dispatch is a
//! `switch` on the variant whose `default` says no other tag exists, so the
//! C compiler's jump table needs no range check. Matches on the program's
//! own sum types keep their C.

fn compile(source: &str) -> String {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("dispatch.fc", source.to_owned())).unwrap();
    fastc_emit_c::emit(&program, "dispatch.fc")
}

const UNREACHABLE: &str = "default: __builtin_unreachable();";

/// The body of the C function whose definition starts with `head`.
fn body<'a>(c: &'a str, head: &str) -> &'a str {
    let start = c.find(&format!("{head} {{")).unwrap_or_else(|| panic!("no definition of {head} in:\n{c}"));
    let end = c[start..].find("\n}\n").map_or(c.len(), |e| start + e);
    &c[start..end]
}

#[test]
fn dispatch_switch_says_no_other_tag_exists() {
    let source = "fn double(x: int) -> int = x * 2\n\
        fn main() {\n\
            k = 3\n\
            fs: [fn(int) -> int] = [double, x => x + k, x => x * x]\n\
            mut total = 0\n\
            for f in fs {\n\
                total += f(5)\n\
            }\n\
            print(total)\n\
        }\n";
    let c = compile(source);
    let dispatch = body(&c, "int64_t fcfn_call0_fn(fcfn0_t f_0, int64_t arg_1)");
    assert!(dispatch.contains("switch (f_0.tag) {"), "{dispatch}");
    assert_eq!(dispatch.matches("case ").count(), 3, "{dispatch}");
    assert_eq!(dispatch.matches(UNREACHABLE).count(), 1, "{dispatch}");
    assert_eq!(c.matches(UNREACHABLE).count(), 1, "only the dispatch gets one:\n{c}");
}

#[test]
fn matches_on_program_sum_types_keep_their_c() {
    // Exhaustive, one arm per variant: a `switch`, but with no `default`,
    // as before function values had one.
    let source = "type Shape = Circle(r: int) | Square(s: int) | Dot\n\
        fn area(sh: Shape) -> int = match sh {\n\
            Circle(r) => r * r * 3\n\
            Square(s) => s * s\n\
            Dot => 0\n\
        }\n\
        fn main() {\n\
            print(area(Circle(r: 2)) + area(Square(s: 3)) + area(Dot))\n\
        }\n";
    let c = compile(source);
    assert!(c.contains(".tag) {"), "a switch on the tag:\n{c}");
    assert!(!c.contains(UNREACHABLE), "{c}");
    assert!(!c.contains("fcfn"), "{c}");
}

/// Five functions of one type, one reading a local.
const FIVE: &str = "fn inc(x: int) -> int = x + 1\n\
    fn dbl(x: int) -> int = x * 2\n\
    fn neg(x: int) -> int = -x\n\
    fn sq(x: int) -> int = x * x\n\
    fn main() {\n\
        k = 3\n\
        fs: [fn(int) -> int] = [inc, dbl, neg, sq, x => x + k]\n\
        mut total = 0\n\
        for f in fs {\n\
            total += f(5)\n\
        }\n\
        print(total)\n\
    }\n";

#[test]
fn five_functions_hold_their_entry_and_dispatch_through_it() {
    let c = compile(FIVE);
    assert!(c.contains("typedef void (*fcfn_entry_t)(void);"), "{c}");
    assert!(c.contains("struct fcfn0_t_nat { uint32_t tag; fcfn_entry_t call; union fcfn0_u u; };"), "{c}");
    // Each constructor sets its variant's entry, declared before it.
    for tag in 0..5 {
        let set = format!("x.tag = {tag}u; x.call = (fcfn_entry_t)&fcfn_call0_v{tag}_fn;");
        assert_eq!(c.matches(&set).count(), 1, "{set} in:\n{c}");
        let proto = format!("static __attribute__((unused)) int64_t fcfn_call0_v{tag}_fn(fcfn0_t f_0, int64_t arg_1);");
        assert!(c.find(&proto).is_some_and(|p| p < c.find(&set).unwrap()), "{proto} before {set}");
    }
    // The dispatch is the call through the entry, no `switch`.
    let dispatch = body(&c, "int64_t fcfn_call0_fn(fcfn0_t f_0, int64_t arg_1)");
    assert!(dispatch.contains("return ((__typeof__(&fcfn_call0_fn))f_0.call)(f_0, arg_1);"), "{dispatch}");
    assert!(!dispatch.contains("switch"), "{dispatch}");
    // An entry of a function reading nothing runs it with no match; one
    // reading `k` binds it from its own variant, with no other tag.
    let named = body(&c, "int64_t fcfn_call0_v0_fn(fcfn0_t f_0, int64_t arg_1)");
    assert!(!named.contains("switch") && named.contains("inc_fn(arg_"), "{named}");
    let lambda = body(&c, "int64_t fcfn_call0_v4_fn(fcfn0_t f_0, int64_t arg_1)");
    assert!(lambda.contains("switch (f_0.tag) {") && lambda.contains("case 4u: {"), "{lambda}");
    assert_eq!(lambda.matches(UNREACHABLE).count(), 1, "{lambda}");
}

#[test]
fn four_functions_keep_their_switch() {
    let four = FIVE.replace(", x => x + k]", "]").replace("k = 3", "_k = 3");
    let c = compile(&four);
    assert!(!c.contains("fcfn_entry_t") && !c.contains("_call0_v"), "{c}");
    let dispatch = body(&c, "int64_t fcfn_call0_fn(fcfn0_t f_0, int64_t arg_1)");
    assert!(dispatch.contains("switch (f_0.tag) {") && dispatch.contains(UNREACHABLE), "{dispatch}");
}
