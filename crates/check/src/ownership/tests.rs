use super::*;

fn program(src: &str) -> HProgram {
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("ownership.fc", src.to_owned());
    crate::check(&ast, &file).unwrap()
}

fn index(prog: &HProgram, name: &str) -> usize {
    prog.fns.iter().position(|f| f.name == name).unwrap()
}

fn facts_of<'a>(facts: &'a Facts, prog: &HProgram, name: &str) -> &'a FnFacts {
    facts.fns[index(prog, name)].as_ref().unwrap()
}

/// `deep` nests further than a budget of depth 8 allows; `shallow` doesn't.
const NESTED: &str = "\
fn deep(xs: [int], n: int) -> int {
    if n > 0 { if n > 1 { if n > 2 { if n > 3 { if n > 4 { if n > 5 {
        return xs.count()
    } } } } } }
    return 0
}

fn shallow(xs: [int]) -> int = xs.count()

fn main() {
    xs = [1, 2].repeat(2)
    print(deep(xs, 7), shallow(xs))
}
";

#[test]
fn exceeding_the_depth_budget_gives_a_pessimistic_summary() {
    let prog = program(NESTED);
    let budget = Budget { depth: 8, ..Budget::default() };
    let facts = analyze_with(&prog, &budget);
    let deep = facts_of(&facts, &prog, "deep");
    assert!(matches!(&deep.analysis, Analysis::Pessimistic(why) if why.contains("nesting deeper than 8")), "{:?}", deep.analysis);
    assert_eq!(deep.params, vec![ParamSummary::PESSIMISTIC; 2]);
    assert!(deep.uses.is_empty() && deep.bindings.is_empty());
    let shallow = facts_of(&facts, &prog, "shallow");
    assert_eq!(shallow.analysis, Analysis::Complete);
    assert_eq!(shallow.params, vec![ParamSummary::default()]);
    // The caller sees `deep` keep and change what it's given.
    let main = facts_of(&facts, &prog, "main");
    let xs = &main.bindings[0];
    assert_eq!(xs.escapes, vec![EscapeFact { line: 12, how: Escape::KeptBy("deep".into()) }]);
    assert!(xs.mutated);
    // With the default budget every function is complete.
    let full = analyze(&prog);
    assert!(full.fns.iter().flatten().all(|f| f.analysis == Analysis::Complete));
    assert_eq!(facts_of(&full, &prog, "main").bindings[0].escapes, Vec::new());
}

#[test]
fn a_failure_in_a_recursive_component_makes_every_member_pessimistic() {
    let src = "\
fn ping(xs: [int], n: int) -> int {
    if n > 0 { if n > 1 { if n > 2 { if n > 3 { if n > 4 { if n > 5 {
        return pong(xs, n - 1)
    } } } } } }
    return xs.count()
}

fn pong(xs: [int], n: int) -> int = ping(xs, n)

fn outside(xs: [int]) -> int = xs.count()

fn main() {
    xs = [1, 2].repeat(2)
    print(pong(xs, 3), outside(xs))
}
";
    let prog = program(src);
    let facts = analyze_with(&prog, &Budget { depth: 8, ..Budget::default() });
    for name in ["ping", "pong"] {
        let f = facts_of(&facts, &prog, name);
        assert!(matches!(&f.analysis, Analysis::Pessimistic(why) if why.starts_with("ping: nesting")), "{name}: {:?}", f.analysis);
        assert!(f.params.iter().all(|p| *p == ParamSummary::PESSIMISTIC), "{name}");
        assert!(f.invalidates);
    }
    assert_eq!(facts_of(&facts, &prog, "outside").analysis, Analysis::Complete);
    let main = facts_of(&facts, &prog, "main");
    assert_eq!(main.analysis, Analysis::Complete);
    assert!(main.invalidates, "a call to a pessimistic function may invalidate");
    assert_eq!(main.bindings[0].escapes, vec![EscapeFact { line: 14, how: Escape::KeptBy("pong".into()) }]);
}

#[test]
fn the_use_locals_and_iteration_budgets_are_enforced() {
    let prog = program(NESTED);
    let cases = [
        (Budget { uses: 2, ..Budget::default() }, "more than 2 uses of locals"),
        (Budget { locals: 1, ..Budget::default() }, "more than 1 locals"),
    ];
    for (budget, why) in cases {
        let facts = analyze_with(&prog, &budget);
        let f = facts_of(&facts, &prog, "deep");
        assert!(matches!(&f.analysis, Analysis::Pessimistic(w) if w.contains(why)), "{why}: {:?}", f.analysis);
    }
    // A loop needs a second pass to see that nothing changed.
    let looped = program("fn main() {\n    xs = [1].repeat(3)\n    mut n = 0\n    while n < 3 {\n        n += xs.count()\n    }\n    print(n)\n}\n");
    let facts = analyze_with(&looped, &Budget { iterations: 1, ..Budget::default() });
    let main = facts_of(&facts, &looped, "main");
    assert!(matches!(&main.analysis, Analysis::Pessimistic(w) if w.contains("a loop needed more than 1 passes")), "{:?}", main.analysis);
    let facts = analyze_with(&looped, &Budget { iterations: 2, ..Budget::default() });
    assert_eq!(facts_of(&facts, &looped, "main").analysis, Analysis::Complete);
}

#[test]
fn a_recursive_component_that_needs_too_many_passes_is_pessimistic() {
    // `a` keeps its parameter only once `b`'s summary says it does, so
    // the component needs more than one pass to settle.
    let src = "\
fn a(xs: [int], n: int) -> [int] {
    if n == 0 {
        return xs
    }
    return b(xs, n - 1)
}

fn b(xs: [int], n: int) -> [int] = a(xs, n)

fn main() {
    print(a([1].repeat(2), 2).count())
}
";
    let prog = program(src);
    let facts = analyze_with(&prog, &Budget { iterations: 1, ..Budget::default() });
    let f = facts_of(&facts, &prog, "a");
    assert!(matches!(&f.analysis, Analysis::Pessimistic(w) if w.contains("recursive calls needed more than 1 passes")), "{:?}", f.analysis);
    let settled = analyze(&prog);
    let returned = ParamSummary { returned: true, ..ParamSummary::default() };
    assert_eq!(facts_of(&settled, &prog, "a").params, vec![returned, ParamSummary::default()]);
    assert_eq!(facts_of(&settled, &prog, "b").params, vec![returned, ParamSummary::default()]);
}

#[test]
fn uses_are_identified_by_statement_and_occurrence() {
    let src = "fn main() {\n    xs = [1].repeat(2)\n    ys = [xs, xs]\n    if ys.count() > 1 {\n        print(xs.count())\n    }\n}\n";
    let prog = program(src);
    let facts = analyze(&prog);
    let main = facts_of(&facts, &prog, "main");
    let f = &prog.fns[prog.main];
    let id = |name: &str| f.locals.iter().position(|l| l.name == name).unwrap();
    let got: Vec<_> = main.uses.iter().map(|u| (u.local, u.stmt, u.occurrence, u.line, u.last)).collect();
    // Statements in pre-order: 0 `xs = ...`, 1 `ys = ...`, 2 the `if`,
    // 3 the `print` inside it.
    assert_eq!(got, vec![
        (id("xs"), 1, 0, 3, false),
        (id("xs"), 1, 1, 3, false),
        (id("ys"), 2, 0, 4, true),
        (id("xs"), 3, 0, 5, true),
    ]);
}

#[test]
fn facts_are_the_same_every_time() {
    let prog = program(NESTED);
    let budget = Budget { depth: 8, ..Budget::default() };
    for b in [Budget::default(), budget] {
        assert_eq!(analyze_with(&prog, &b).fns, analyze_with(&prog, &b).fns);
    }
}

/// The call graph is walked without recursion: a chain of 3,000 calls is
/// analysed on a thread whose stack a recursive walk would overflow.
#[test]
fn a_long_call_chain_needs_no_deep_stack() {
    let n = 3000;
    let mut src = String::new();
    for i in 0..n - 1 {
        src.push_str(&format!("fn f{i}(xs: [int]) -> [int] = f{}(xs)\n", i + 1));
    }
    src.push_str(&format!("fn f{}(xs: [int]) -> [int] = xs\nfn main() {{\n    print(f0([1].repeat(2)).count())\n}}\n", n - 1));
    let prog = program(&src);
    let facts = std::thread::Builder::new().stack_size(128 * 1024)
        .spawn(move || {
            let facts = analyze(&prog);
            let returned = ParamSummary { returned: true, ..ParamSummary::default() };
            prog.fns.iter().zip(&facts.fns).filter(|(f, _)| f.name.starts_with('f'))
                .all(|(_, ff)| ff.as_ref().is_some_and(|ff| ff.analysis == Analysis::Complete && ff.params == vec![returned]))
        })
        .unwrap().join().unwrap();
    assert!(facts, "every function in the chain returns its parameter");
}

/// Reachability visits each edge once per binding, so a chain of 2,000
/// aliases is analysed completely, each binding aliasing all the others.
#[test]
fn a_long_alias_chain_is_analysed_completely() {
    let n = 2000;
    let mut src = String::from("fn main() {\n    a0 = [1].repeat(2)\n");
    for i in 1..n {
        src.push_str(&format!("    a{i} = a{}\n", i - 1));
    }
    src.push_str(&format!("    print(a{}.count())\n}}\n", n - 1));
    let prog = program(&src);
    let facts = analyze(&prog);
    let main = facts_of(&facts, &prog, "main");
    assert_eq!(main.analysis, Analysis::Complete);
    assert_eq!(main.bindings.len(), n);
    assert!(main.bindings.iter().all(|b| b.aliases.len() == n - 1 && b.escapes.is_empty() && !b.mutated));
    assert!(main.uses.iter().all(|u| u.last), "each alias is read once, then never again");
}

/// ADR 0067 O2b: where the facts can't be computed, `borrow` is refused,
/// naming why, rather than accepted without proof.
#[test]
fn borrow_is_refused_when_the_facts_are_pessimistic() {
    let src = NESTED.replace("fn deep(xs: [int]", "fn deep(xs: borrow [int]").replace("fn shallow(xs: [int])", "fn shallow(xs: borrow [int])");
    let prog = program(&src);
    assert!(borrow_refusals(&prog).is_empty());
    let refused = borrow_refusals_with(&prog, &Budget { depth: 8, ..Budget::default() });
    assert_eq!(refused.len(), 1);
    assert!(refused[0].message.starts_with("`xs` can't be shown to be only read: the analysis stopped (deep: "), "{}", refused[0].message);
    assert_eq!(refused[0].help, "remove `borrow`, or change the function so it only reads `xs`");
}
