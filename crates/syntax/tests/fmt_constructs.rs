//! `fastc fmt` on each construct with syntax of its own (ADR 0070
//! section 2): untidy source in, the formatted text out, and formatting
//! that text again changes nothing. Each expectation is written by hand
//! from the formatter's rules: a space after `,` and `:`, around `=`,
//! `==`, `!=`, `->`, `=>`, `+=` and `-=`, none inside brackets or before
//! `.`, other gaps as written, and four spaces for each open brace.
use fastc_syntax::fmt::format;

fn formats(source: &str, expected: &str) {
    assert_eq!(format(source), expected, "formatting");
    assert_eq!(format(expected), expected, "formatting again");
}

#[test]
fn function_types_with_and_without_fails() {
    formats(
        "fn apply(f:fn(int)->int,x:int)->int=f(x)\nfn ask(g:fn(str)->int fails Bad)->int=0\n",
        "fn apply(f: fn(int) -> int, x: int) -> int = f(x)\nfn ask(g: fn(str) -> int fails Bad) -> int = 0\n",
    );
}

#[test]
fn generic_declarations_and_interfaces() {
    formats(
        "fn first[T:Eq](xs:[T])->T?=xs[0]\ninterface Shape {\nfn area(self)->float\n}\n",
        "fn first[T: Eq](xs: [T]) -> T? = xs[0]\ninterface Shape {\n    fn area(self) -> float\n}\n",
    );
}

#[test]
fn trailing_type_clauses() {
    formats(
        "type Hash(v:str)\nwithout(Encode,Decode)\ntype Tag(text:str) sealed literal\ntype H(a:u32,b:byte)\nlayout(packed)\n",
        "type Hash(v: str)\n    without(Encode, Decode)\ntype Tag(text: str) sealed literal\ntype H(a: u32, b: byte)\n    layout(packed)\n",
    );
}

#[test]
fn builtin_declarations() {
    formats(
        "export fn encode[T:Encode](v:T)->str=builtin\nbuiltin fn route_body(r:Request)->int {\nr.n\n}\n",
        "export fn encode[T: Encode](v: T) -> str = builtin\nbuiltin fn route_body(r: Request) -> int {\n    r.n\n}\n",
    );
}

#[test]
fn field_rules() {
    formats(
        "type U(id:int,email:str)\njson(visible:[email:owner],writable:[email:owner])\n",
        "type U(id: int, email: str)\n    json(visible: [email: owner], writable: [email: owner])\n",
    );
}

#[test]
fn borrow_parameters_and_regions() {
    formats(
        "fn total(xs:borrow [int])->int {\nregion r {\nx=xs.count()\n}\nxs.count()\n}\n",
        "fn total(xs: borrow [int]) -> int {\n    region r {\n        x = xs.count()\n    }\n    xs.count()\n}\n",
    );
}

#[test]
fn tests_and_assertions() {
    formats(
        "test \"adds\" {\nassert 1+1==2\n}\ntest \"fails\" panics \"boom\" {\npanic(\"boom\")\n}\n",
        "test \"adds\" {\n    assert 1+1 == 2\n}\ntest \"fails\" panics \"boom\" {\n    panic(\"boom\")\n}\n",
    );
}

#[test]
fn defaults_named_arguments_and_with() {
    formats(
        "fn greet(name:str,times:int=1)->str=name\nfn main() {\nt=Todo(id:1,title:\"a\")\nu=t with (done:true)\nprint(greet(name:\"a\",times:2),u)\n}\n",
        "fn greet(name: str, times: int = 1) -> str = name\nfn main() {\n    t = Todo(id: 1, title: \"a\")\n    u = t with (done: true)\n    print(greet(name: \"a\", times: 2), u)\n}\n",
    );
}

#[test]
fn positional_patterns_and_slices() {
    formats(
        "fn area(c:Shape)->int=match c {\nRect(w,h)=>w*h\n_=>0\n}\nfn tail(xs:[int])->[int]=xs[1..]\nfn part(s:str)->str=s[ 2.. ]\n",
        "fn area(c: Shape) -> int = match c {\n    Rect(w, h) => w*h\n    _ => 0\n}\nfn tail(xs: [int]) -> [int] = xs[1..]\nfn part(s: str) -> str = s[2..]\n",
    );
}

// Batch 3 (ADR 0070, amended 2026-12-18): the syntax of each item
// promoted then. The formatter keeps the gap after a word or a literal
// as written (`mut (`, `'a' {`), as it does after any other word.

#[test]
fn byte_literals_and_byte_patterns() {
    formats(
        "fn kind(b:byte)->int=match b {\n'0'..='9'=>1\n'a'=>2\n_=>0\n}\nfn is_a(b:byte)->bool {\nif b=='a' {\nreturn true\n}\nb=='\\n'\n}\n",
        "fn kind(b: byte) -> int = match b {\n    '0'..='9' => 1\n    'a' => 2\n    _ => 0\n}\nfn is_a(b: byte) -> bool {\n    if b == 'a' {\n        return true\n    }\n    b == '\\n'\n}\n",
    );
}

#[test]
fn valued_match_block_arms_and_jump_arms() {
    formats(
        "fn f(n:int)->int fails NotFound {\nx=match n {\n0=>{\ny=1\ny\n}\n1=>return 5\n_=>fail NotFound(n)\n}\nx\n}\n",
        "fn f(n: int) -> int fails NotFound {\n    x = match n {\n        0 => {\n            y = 1\n            y\n        }\n        1 => return 5\n        _ => fail NotFound(n)\n    }\n    x\n}\n",
    );
}

#[test]
fn catch_block_handlers() {
    formats(
        "fn g()->int {\nv=f() catch e {\nprint(e)\nreturn 0\n}\nif (f() catch _ {\n-1\n})<0 {\nreturn 1\n}\nv\n}\n",
        "fn g() -> int {\n    v = f() catch e {\n        print(e)\n        return 0\n    }\n    if (f() catch _ {\n        -1\n    })<0 {\n        return 1\n    }\n    v\n}\n",
    );
}

#[test]
fn tuple_assignment_and_mut_parameters() {
    formats(
        "fn add(p:mut P,n:int) {\nmut (a,b)=(0,1)\n(a,b)=(b,a+b)\np.n+=n\n}\n",
        "fn add(p: mut P, n: int) {\n    mut (a, b) = (0, 1)\n    (a, b) = (b, a+b)\n    p.n += n\n}\n",
    );
}

#[test]
fn assert_fails_and_test_cases() {
    formats(
        "test \"busy\" {\nassert f(1) fails Busy(_),\"m\"\nassert f(2) fails\n}\ntest \"adds\" for (a,b) in [\n(1,2),\n(2,3),\n] {\nassert a<b\n}\n",
        "test \"busy\" {\n    assert f(1) fails Busy(_), \"m\"\n    assert f(2) fails\n}\ntest \"adds\" for (a, b) in [\n    (1, 2),\n    (2, 3),\n] {\n    assert a<b\n}\n",
    );
}

#[test]
fn raw_strings_are_never_rewritten() {
    formats(
        "fn main() {\ns=\"\"\"a,b=>c\n  x:y  {z}\n\"\"\"\nprint(s)\n}\n",
        "fn main() {\n    s = \"\"\"a,b=>c\n  x:y  {z}\n\"\"\"\n    print(s)\n}\n",
    );
}

#[test]
fn imports_and_exports() {
    formats(
        "import a.b.{X,Y}\nimport std.{json,http}\nimport geo.{\nshapes,\nunits,\n}\nimport std.fs\nexport fn area(s:Shape)->float=0.0\nexport type Box(label:str)\nexport type Kind=Dot | Line(n:int)\n",
        "import a.b.{X, Y}\nimport std.{json, http}\nimport geo.{\n    shapes,\n    units,\n}\nimport std.fs\nexport fn area(s: Shape) -> float = 0.0\nexport type Box(label: str)\nexport type Kind = Dot | Line(n: int)\n",
    );
}

// ADR 0055, revised 2026-12-18: record patterns in `for` and `=`. The
// formatter works on tokens, so they are spaced as constructor calls and
// as patterns in `match` are.

#[test]
fn record_patterns_in_for_and_assignment() {
    formats(
        "fn f(ps:[Point],l:Line)->int {\nmut total=0\nfor Point(x,y) in ps {\ntotal+=x*y\n}\nfor (i,Point(x:,y:_)) in ps.enumerate() {\ntotal+=i+x\n}\nLine(from:,to:Point(_,top))=l\nmut Point(a,b)=ps[0]\nPoint(a,b)=Point(b,a)\ntotal+top+from.x+a\n}\n",
        "fn f(ps: [Point], l: Line) -> int {\n    mut total = 0\n    for Point(x, y) in ps {\n        total += x*y\n    }\n    for (i, Point(x:, y: _)) in ps.enumerate() {\n        total += i+x\n    }\n    Line(from:, to: Point(_, top)) = l\n    mut Point(a, b) = ps[0]\n    Point(a, b) = Point(b, a)\n    total+top+from.x+a\n}\n",
    );
}

#[test]
fn constants_aliases_and_typed_lambdas() {
    // ADR 0116: `const` declarations, import aliases and typed lambda
    // parameters follow the same gaps; `as` keeps the gaps written.
    formats(
        "import a.b as c\nimport a.b.{x as y,z}\nconst N:int=4\nexport const RATE=0.5\nfn main() {\nf=(i:int,j:float)=>i\n}\n",
        "import a.b as c\nimport a.b.{x as y, z}\nconst N: int = 4\nexport const RATE = 0.5\nfn main() {\n    f = (i: int, j: float) => i\n}\n",
    );
}

#[test]
fn generic_types_type_arguments_and_error_sets() {
    formats(
        "type Step[S,E](name:str,run:fn(S)->int fails E)\ntype Tree[T] = Leaf | Node(children:[Tree[T]],value:T)\nfn g[S,E,F](s:Step[S,E])->Step[S,E | F]=s\nfn main() {\nx=pick[int]( [1] )\ny=[2].pick[str,Box[int]]()\nr=attempt[int,Busy | Gone](f)\n}\n",
        "type Step[S, E](name: str, run: fn(S) -> int fails E)\ntype Tree[T] = Leaf | Node(children: [Tree[T]], value: T)\nfn g[S, E, F](s: Step[S, E]) -> Step[S, E | F] = s\nfn main() {\n    x = pick[int]([1])\n    y = [2].pick[str, Box[int]]()\n    r = attempt[int, Busy | Gone](f)\n}\n",
    );
}

// B3.4: lines past 100 characters. Each case is written past the width
// and expected one place a line at a time, until every line fits or has
// nowhere left to break.

fn long_name(c: char) -> String {
    c.to_string().repeat(30)
}

#[test]
fn wraps_a_long_sum_type_one_case_a_line() {
    let (a, b, c) = (long_name('a'), long_name('b'), long_name('c'));
    formats(
        &format!("export type Failure = A{a}(code: int) | B{b} | C{c}(text: str) without(Log)\n"),
        &format!("export type Failure = A{a}(code: int)\n    | B{b}\n    | C{c}(text: str) without(Log)\n"),
    );
    // A short sum type and a long `fails` clause aren't touched.
    formats("type T = A | B\n", "type T = A | B\n");
    let f = format!("fn f() -> int fails {a} | {b} | {c} | Bad {{\n    1\n}}\n");
    formats(&f, &f);
}

#[test]
fn wraps_a_long_method_chain_before_each_call() {
    let (a, b) = (long_name('a'), long_name('b'));
    formats(
        &format!("fn main() {{\n    total = items.filter(it.{a} > 0).map(it.{b} * 2).sum()\n}}\n"),
        &format!("fn main() {{\n    total = items.filter(it.{a} > 0)\n        .map(it.{b} * 2)\n        .sum()\n}}\n"),
    );
}

#[test]
fn wraps_long_arguments_parameters_and_fields_one_a_line() {
    let (a, b, c) = (long_name('a'), long_name('b'), long_name('c'));
    formats(
        &format!("type Order({a}: int, {b}: str, {c}: bool = false) json(case: camel)\n"),
        &format!("type Order(\n    {a}: int,\n    {b}: str,\n    {c}: bool = false\n) json(case: camel)\n"),
    );
    formats(
        &format!("fn make({a}: int, {b}: str, {c}: bool) -> Order {{\n    send(Order({a}:, {b}:, {c}:), retries: 3)\n}}\n"),
        &format!("fn make(\n    {a}: int,\n    {b}: str,\n    {c}: bool\n) -> Order {{\n    send(\n        Order(\n            {a}:,\n            {b}:,\n            {c}:\n        ),\n        retries: 3\n    )\n}}\n"),
    );
}

#[test]
fn wraps_inner_groups_on_later_passes_until_they_fit() {
    let (a, b, c, d) = (long_name('a'), long_name('b'), long_name('c'), long_name('d'));
    formats(
        &format!("fn main() {{\n    report(pair({a}, {b}, {c}), pair({c}, {d}, {a}))\n}}\n"),
        &format!("fn main() {{\n    report(\n        pair(\n            {a},\n            {b},\n            {c}\n        ),\n        pair(\n            {c},\n            {d},\n            {a}\n        )\n    )\n}}\n"),
    );
}

#[test]
fn never_breaks_after_equals_before_an_operator_or_in_a_guard() {
    let (a, b, c) = (long_name('a'), long_name('b'), long_name('c'));
    // Nowhere to break: a condition, a guard, an assignment of a sum.
    let lines = format!("fn f(x: int) -> bool {{\n    ok = {a} + {b} * {c} > 0 and {a} < {b}\n    if {a} > 0 and {b} > 0 or {c} == 1 {{\n        return true\n    }}\n    match x {{\n        n if n > {a} and n < {b} or n == {c} => true\n        _ => ok\n    }}\n}}\n");
    formats(&lines, &lines);
    // A lambda's parameters, a pattern before `=>`, a map and type
    // arguments stay as written.
    let kept = format!("fn g() {{\n    m = {{\"{a}\": 1, \"{b}\": 2, \"{c}\": 3}}\n    h = ({a}, {b}) => {a} + {b} + {c}\n    x: Pair[Option[{a}], {b}] = make()\n}}\n");
    formats(&kept, &kept);
}

#[test]
fn a_trailing_comment_doesnt_make_a_line_long() {
    // The width counts the code, up to its last token: a comment after
    // it can't be wrapped, so it doesn't move the code.
    let a = long_name('a');
    let kept = format!("fn main() {{\n    f(1, 2) # {a}{a}{a}\n    g(1, 2)\n}}\n");
    formats(&kept, &kept);
}

#[test]
fn wraps_a_group_only_where_its_closing_line_starts_with_every_closer() {
    // `push(Item(` closes as `))`, level with the line that opened both.
    let (a, b) = (long_name('a'), long_name('b'));
    formats(
        &format!("fn main() {{\n    out.push(Item({a}: 1, {b}: 2, ccccccccccccccc: 3, ddddddddddddddd: 4))\n}}\n"),
        &format!("fn main() {{\n    out.push(Item(\n        {a}: 1,\n        {b}: 2,\n        ccccccccccccccc: 3,\n        ddddddddddddddd: 4\n    ))\n}}\n"),
    );
    // After `handle(…)` comes `.status` before `print`'s `)`: left as it is.
    let kept = format!("fn main() {{\n    print(handle({a}, {b}, ccccccccccccccc, ddddddddddddddd, eeeee).status)\n}}\n");
    formats(&kept, &kept);
    let kept = format!("fn main() {{\n    ok = {a} and (is_digit(at({b}, ccccccccccccccc)) or dddddddddddddddddddd)\n}}\n");
    formats(&kept, &kept);
}
