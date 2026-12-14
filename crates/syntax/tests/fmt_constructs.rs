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
