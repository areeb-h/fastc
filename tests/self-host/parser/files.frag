%% file
import web.util
import web.util.{a, b}
export fn add(a: int, b: int = 2) -> int = a + b
export type Point(x: int, y: int)
fn main() {
    print(add(1))
}
%% file
sync fn s() {}
async fn a() -> int fails E | F {
    return 1
}
fn g[T: Ordered + Show, U](x: borrow T, y: mut [U]) -> T = x
fn h() -> int = builtin
builtin fn known(x: int) -> int
builtin type Opaque
fn fails_bare() fails {
}
%% file
type Shape = Circle(r: float) | Rect(w: float, h: float) | Dot
type Id(n: int) sealed opaque without(Eq, Encode) layout(c)
type Raw(a: u32, b: byte)
    layout(packed)
type Lit(s: str) literal
type User(first_name: str, id: int) json(case: camel, omit_none, skip: [id], rename: [first_name: "first"])
type Checked(n: int) json(validate: [n: positive])
%% file
interface Shape {
    fn area(self) -> float
    fn scale(self, by: float) -> Shape fails Bad
}
%% file
extern "math.h" link "m" {
    fn sqrt(x: f64) -> f64
    fn fill(buf: mut [byte], n: c_int, out err: c_int)
    type Db = ptr sqlite3 drop sqlite3_close
    type Fd = c_int drop close
    const PI: f64
}
%% file
test "adds" {
    assert 1 + 1 == 2
}
test "panics" panics "boom" {
    panic("boom")
}
test "adds" {
}
test "  " {
}
%% file
view Counter(start: int = 0) {
    state n = start
    state label: str = "x"
    derive twice = n * 2
    div(class: "c", on.click: { n += 1 }) {
        "count {n}"
        if n > 3 {
            p { "big" }
        } else if n > 1 {
            p { "mid" }
        } else {
            p { "small" }
        }
        for item in items key item.id {
            li { item.name }
        } empty {
            p { "none" }
        }
        match n {
            0 => p { "zero" }
            k if k < 0 => {
                p { "neg" }
            }
            _ => p { "pos" }
        }
        input(value: bind label, disabled)
        span(n)
    }
}
client view C {
    p { "c" }
}
server view S() {
    p { "s" }
}
export view E {
    p { "e" }
}
%% file
let x = 1
fn ok() {}
function f() {}
fn ok2() {}
%% file
fn a( {
}
fn b() -> int {
    return 1
}
type T = A, B
type U(x: int)
%% file
fn f(): int { return 1 }
fn g() int
fn h()
%% file
fn f[]() {}
fn g[t]() {}
fn h[T, T]() {}
fn i(x) {}
fn j(a: int = 1, b: int) {}
fn k(a: mut int = 1) {}
%% file
type R { x: int }
type S(x: borrow int)
type T(x: mut int)
type U = A() | B
type V(x: int) sealed sealed
type W(x: int) without(Eq) without(Show)
type X(x: int) layout(c) layout(packed)
type Y(x: int) layout(weird)
%% file
type J(a: int) json(skip: [a: "x", b])
type K(a: int) json(rename: [a: "{b}"])
type L(a: int) json(rename: [a: 1])
%% file
interface I[T] {
    fn f(self)
}
interface J {
    fn f(x: int)
}
interface K {
    fn f(self, mut x: int)
}
interface L {
    fn f(self, x: borrow int)
}
interface M {
    fn f(self) {}
}
interface N {
    x: int
}
%% file
extern "bad header" {
}
extern "ok.h" link "a/b" {
}
extern "ok.h" {
    fn f(x: borrow int)
}
extern "ok.h" {
    fn g() { }
}
extern "ok.h" {
    type H = ptr x
}
extern "ok.h" {
    x = 1
}
extern "ok.h" {
    fn fc_alloc()
}
export extern "ok.h" {
}
%% file
extern "{h}.h" {
}
test "{x}" {
}
test 1 {
}
test "t" panics 2 {
}
test "u"
%% file
import
import a..b
import 1
import a.{b
import a.{b, c} d
import if.x
%% file
export 1
export x
%% file
view V[T] {
}
view W() -> int {
}
view X
fn after() {}
%% file
view V {
    state = 1
    derive
    for x in xs {
        p { x }
    }
    if c p { "x" }
    match n {
    }
    return 1
    div(a.b) {}
    div({ x += 1 })
}
%% file
view V {
    match n {
        0 => p { "a" } q { "b" }
    }
}
%% file
builtin fn f() = builtin
builtin x
%% file
fn main() = (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
%% file
type R(x: int, y: [[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[int]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]])
fn main() {}
%% file
fn main() = (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
%% file
fn f() {
    assert (((g(x)).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f == 1
}
%% file
fn f() {
    assert (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f == 1
}
%% file
fn f() {
    assert 1 == (((h(x)).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
}
%% file
fn f() {
    assert (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f, "msg"
}
%% file
fn f() {
    assert 1 < 2, (((m).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
}
%% file
fn f() -> int = (((a).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
fn g() -> int = (((b).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
%% file
type T = A(x: int) | B(y: str)
fn f() {
    x = 1
    if x == 1 { y = (((y).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f }
    while true { z = (((z).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f }
}
%% file
fn f() {
if c29 {
if c28 {
if c27 {
if c26 {
if c25 {
if c24 {
if c23 {
if c22 {
if c21 {
if c20 {
if c19 {
if c18 {
if c17 {
if c16 {
if c15 {
if c14 {
if c13 {
if c12 {
if c11 {
if c10 {
if c9 {
if c8 {
if c7 {
if c6 {
if c5 {
if c4 {
if c3 {
if c2 {
if c1 {
if c0 {
x = ((v).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
}
%% file
fn f() = match x {
    1 => (((q).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f
    _ => 0
}
%% file
fn f() = "{(((w).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f}"
%% file
fn f() = g(1, k: (((k).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f)
%% file
fn f() = xs.map(x => (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f)
%% file
fn f() {
    if a {
    } else if b {
        assert (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f == 1
    }
}
%% file
fn f() {
    if a {
    } else if b {
        assert (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f == 1
    }
}
%% file
fn f() {
    if a {
    } else if b {
        assert (((x).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f).f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f.f == 1
    }
}
%% file
type M(a: int, b: int) json(rename: [a: "x", b: check])
type N(a: int, b: int) json(validate: [a: check, b])
%% file
view V(n: int) {
    if n > 1 then "many" else "one"
    if n > 2 then p { "x" }
    if n then
    p { "after" }
}
%% file
database ledger

fn main() {
}
%% file
import std.sqlite.{open}
database logs
fn main() {
}
database main
%% file
database ledger extra
fn main() {
}
%% file
database
fn main() {
}
%% file
x = 1
fn main() {
}
%% file
predicate matching(s: Search, pattern: str) {
    ($s.text = '' OR title LIKE $pattern) AND @{other(s.genre, [1, 2], "x}")}
}
predicate other(g: str, xs: [int], t: str) { genre = $g AND $(xs.count()) > 0 }
fn main() {
    q = sql { SELECT 1 WHERE @{matching(s, p)} AND @{other("a", [], "b")} }
}
%% file
predicate p(n: int) { id = $n }
predicate p(m: int) { id = $m }
export predicate q(n: int) { id = $n }
predicate q(n: int) { id = $n }
fn main() {
}
%% file
predicate d(n: int = 3) { id = $n }
predicate b(n: borrow str) { id = $n }
predicate m(n: mut int) { id = $n }
predicate nobody(n: int)
fn main() {
}
predicate empty(n: int) {
}
predicate after(n: int) { id = $n } x
%% file
fn main() {
    a = sql { SELECT 1 WHERE @{p(n: 1)} }
}
fn f() {
    b = sql { SELECT 1 WHERE @{1 + 2} }
}
fn g() {
    c = sql { SELECT 1 WHERE @{ } }
}
fn h() {
    d = sql { SELECT 1 WHERE @{p[int](1)} }
}
fn i() {
    e = sql { SELECT 1 WHERE @{p(...xs)} }
}
fn j() {
    k = sql { SELECT 1 WHERE @{p(1):>3} }
}
%% file
type T = A |
predicate recovered(n: int) { id = $n }
fn main() {
}
