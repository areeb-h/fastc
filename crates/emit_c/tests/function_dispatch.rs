//! The C of a call through a function value (ADR 0008): the dispatch is a
//! `switch` on the variant whose `default` traps (debug builds panic with
//! where), or, with five or more functions, a call through the entry the
//! value holds, which debug builds check against its tag. A function
//! type's zero value holds an entry that panics, never NULL. Matches on the
//! program's own sum types keep their C.

fn compile(source: &str) -> String {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("dispatch.fc", source.to_owned())).unwrap();
    fastc_emit_c::emit(&program, "dispatch.fc")
}

const TRAP: &str = "default: FC_FN_TAG_INVALID(__FILE__, 0, f_0.tag);";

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
    assert_eq!(dispatch.matches(TRAP).count(), 1, "{dispatch}");
    assert_eq!(c.matches(TRAP).count(), 1, "only the dispatch gets one:\n{c}");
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
    assert!(!c.contains(TRAP), "{c}");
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
    assert_eq!(lambda.matches(TRAP).count(), 1, "{lambda}");
}

#[test]
fn four_functions_keep_their_switch() {
    let four = FIVE.replace(", x => x + k]", "]").replace("k = 3", "_k = 3");
    let c = compile(&four);
    assert!(!c.contains("fcfn_entry_t") && !c.contains("_call0_v"), "{c}");
    let dispatch = body(&c, "int64_t fcfn_call0_fn(fcfn0_t f_0, int64_t arg_1)");
    assert!(dispatch.contains("switch (f_0.tag) {") && dispatch.contains(TRAP), "{dispatch}");
}

#[test]
fn debug_builds_check_the_entry_against_the_tag() {
    let c = compile(FIVE);
    let dispatch = body(&c, "int64_t fcfn_call0_fn(fcfn0_t f_0, int64_t arg_1)");
    let entries: Vec<String> = (0..5).map(|t| format!("(fcfn_entry_t)&fcfn_call0_v{t}_fn")).collect();
    let check = format!("#ifdef FC_DEBUG\n    static const fcfn_entry_t fc_entries[] = {{ {} }};\n    \
        fc_fn_entry_check(f_0.tag, f_0.call, fc_entries, 5u, __func__, __FILE__, 0);\n#endif\n", entries.join(", "));
    assert!(dispatch.contains(&check), "{dispatch}");
    // Release builds call straight through it.
    assert!(dispatch.ends_with("#endif\n    return ((__typeof__(&fcfn_call0_fn))f_0.call)(f_0, arg_1);"), "{dispatch}");
    assert!(!c.contains("__builtin_unreachable"), "{c}");
}

#[test]
fn the_zero_value_holds_an_entry_that_panics() {
    let c = compile(FIVE);
    let proto = "static __attribute__((unused)) int64_t fcfn0_zero_entry(fcfn0_t f_0, int64_t arg_1);";
    let zero = "static const __attribute__((unused)) fcfn0_t fcfn0_zero = { .call = (fcfn_entry_t)&fcfn0_zero_entry };";
    assert!(c.find(proto).is_some_and(|p| c.find(zero).is_some_and(|z| p < z)), "{proto} before {zero} in:\n{c}");
    let entry = body(&c, "int64_t fcfn0_zero_entry(fcfn0_t f_0, int64_t arg_1)");
    assert!(entry.contains("FC_FN_ZERO_CALLED(__FILE__, 0);"), "{entry}");
    // Nothing calls it: no constructor or table names it.
    assert_eq!(c.matches("&fcfn0_zero_entry").count(), 1, "{c}");
    // A type with fewer functions holds no entry and keeps `{ 0 }`.
    let four = FIVE.replace(", x => x + k]", "]").replace("k = 3", "_k = 3");
    let c = compile(&four);
    assert!(c.contains("fcfn0_t fcfn0_zero = { 0 };") && !c.contains("zero_entry"), "{c}");
}

/// A record, a sum and a tuple holding a value of a type with entries, and
/// a second function type with entries whose lambda captures one.
const HELD: &str = "type Box(name: str, f: fn(int) -> int)\n\
    type Choice = Has(b: Box) | Nothing\n\
    fn inc(x: int) -> int = x + 1\n\
    fn dbl(x: int) -> int = x * 2\n\
    fn neg(x: int) -> int = -x\n\
    fn sq(x: int) -> int = x * x\n\
    fn one(s: str) -> int = 1\n\
    fn two(s: str) -> int = 2\n\
    fn three(s: str) -> int = 3\n\
    fn four(s: str) -> int = 4\n\
    fn main() {\n\
        k = 3\n\
        fs: [fn(int) -> int] = [inc, dbl, neg, sq, x => x + k]\n\
        f = fs[4]\n\
        gs: [fn(str) -> int] = [one, two, three, four, s => f(s.count())]\n\
        mut total = 0\n\
        for g in gs {\n\
            total += g(\"ab\")\n\
        }\n\
        b = Box(name: \"b\", f: fs[1])\n\
        c: Choice = Has(b: b)\n\
        t = (fs[2], 1)\n\
        (h, n) = t\n\
        match c {\n\
            Has(bx) => print(total + bx.f(n) + h(2))\n\
            Nothing => print(0)\n\
        }\n\
    }\n";

#[test]
fn zero_values_holding_an_entry_type_hold_its_zero_entry() {
    let c = compile(HELD);
    let entry0 = "{ .call = (fcfn_entry_t)&fcfn0_zero_entry }";
    assert!(c.contains(&format!("Box_t Box_zero = {{ .f_ = {entry0} }};")), "{c}");
    assert!(c.contains(&format!("Choice_t Choice_zero = {{ .u.Has_v.b_ = {{ .f_ = {entry0} }} }};")), "{c}");
    assert!(c.contains(&format!("_zero = {{ .f0 = {entry0} }};")), "the tuple's:\n{c}");
    // The second type holds its own entry, and its lambda's variant the
    // first's value.
    assert!(c.contains("fcfn1_t fcfn1_zero = { .call = (fcfn_entry_t)&fcfn1_zero_entry };"), "{c}");
    assert!(c.contains("fc_fn_entry_check(f_0.tag, f_0.call, fc_entries, 5u, __func__, __FILE__, 0);"), "{c}");
    // Each lambda entry has the one trapping default, on its own parameter.
    for head in ["int64_t fcfn_call0_v4_fn(fcfn0_t f_0, int64_t arg_1)", "int64_t fcfn_call1_v4_fn(fcfn1_t f_0, FcStr * arg_1)"] {
        let entry = body(&c, head);
        assert_eq!(entry.matches("default: FC_FN_TAG_INVALID(").count(), 1, "{entry}");
        assert_eq!(entry.matches(TRAP).count(), 1, "{entry}");
    }
}

#[test]
fn separate_translation_units_hold_no_entries() {
    let (ast, errors) = fastc_syntax::parse(FIVE);
    assert!(errors.is_empty(), "{errors:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("dispatch.fc", FIVE.to_owned())).unwrap();
    assert!(program.types.iter().any(|t| t.entries.is_some()), "the checker gives the type entries");
    let owners: Vec<usize> = (0..program.fns.len()).map(|i| i % 2).collect();
    let units = fastc_emit_c::emit_partitions(&program, "dispatch.fc", fastc_emit_c::EmitOptions::default(),
        &Default::default(), &owners, 2).expect("partitions");
    assert_eq!(units.len(), 2);
    for unit in &units {
        assert!(!unit.contains("fcfn_entry_t") && !unit.contains("zero_entry") && !unit.contains("fc_fn_entry_check"), "{unit}");
        assert!(unit.contains("fcfn0_t fcfn0_zero = { 0 };"), "{unit}");
    }
    assert!(units.iter().any(|u| u.contains("switch (f_0.tag) {") && u.contains(TRAP)), "the dispatch keeps its switch");
}
