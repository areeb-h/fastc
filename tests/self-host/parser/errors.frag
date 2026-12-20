%% expr
!x
%% expr
a < b < c
%% expr
a == b != c
%% expr
(1)(2)
%% expr
a.b(1)(2)
%% expr
x with (1)
%% expr
x with ()
%% expr
x with (...y)
%% expr
f.g(...x)
%% expr
f.g(a: 1, 2)
%% expr
s[..=b]
%% expr
s[..]
%% expr
s[1:2]
%% expr
s[a..=b]
%% expr
s[a..]
%% expr
s[..b]
%% expr
s[a..b]
%% expr
[1, 2
%% expr
{1 2}
%% expr
{"a": }
%% expr
{"a": 1,
  "b": 2}
%% expr
if c a
%% expr
if c then a
%% expr
if c then a else b
%% expr
match x {}
%% expr
match x {
    1 => 2, 2 => 3
}
%% expr
match x {
    1 => y = 2
    2 => 3
}
%% expr
match x {
    1 2
    3 => 4
}
%% expr
match x {
    0 => fail Missing(0)
    1 => continue
    _ => 2
}
%% expr
match x {
    0 => (1
    _ => 2
}
%% expr
match x {
    0 =>
}
%% expr
match x {
    Circle(r) if r > 1 => r
    _ => 0
}
%% expr
x => {
%% expr
(1, b) => 1
%% expr
() => 1
%% expr
(a, b) => a + b
%% expr
x catch fail
%% expr
x catch return
%% expr
x catch return 1
%% expr
x catch break
%% expr
x catch continue
%% expr
x catch e => e.code
%% expr
x catch fail Bad(e)
%% expr
"{x:z}"
%% expr
"{}"
%% expr
"{ }"
%% expr
"{a b}"
%% expr
"{a && b}"
%% expr
"{x:>8.2} {y:<3} {z:.0} {w:^}"
%% expr
"{n:06} {x:08.2} {n:0} {n:00} {n:0é}"
%% expr
"{n:<06}"
%% expr
"{n:^00}"
%% expr
"{n:0>6}"
%% expr
"{n:<é}"
%% expr
"{"in {"deep"}"}"
%% expr
"a{{b}}c\n\t\0"
%% expr
x.fn
%% expr
x.0.1
%% expr
m.Circle(r: 1)
%% expr
f(x:, ...p, 3)
%% expr
a in xs and b not in ys
%% expr
not a or -b * ~c // d % e
%% expr
1 | 2 ^ 3 & 4 << 5 >> 6
%% expr
1.5e3 + 1_000.0_1
%% expr
0x_ff + 0b1010
%% expr
)
%% expr
1 2
%% expr
fn
%% expr
a ===
%% expr
a && b || !c
%% expr
xs.map(x => x * 2).filter(x => x > 1).sum()
%% expr
p with (x: 1, y: f(2))
%% expr
none
%% expr
true and false
%% expr
x?.y?
%% expr
a..b
%% expr
a..=b
%% expr
((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))
%% expr
1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1
%% expr
x.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a
%% expr
1..1..1
%% type
fn(borrow int)
%% type
fn(int) -> int fails
%% type
fn(int) -> int fails E | F
%% type
(int)
%% type
(fn(int) -> int)?
%% type
(int, str)
%% type
Array<int>
%% type
Page[]
%% type
Page[int, E | F]
%% type
int??
%% type
[{str: [int?]}]
%% type
shapes.Shape
%% type
shapes.Shape[int]
%% type
fn
%% type
)
%% type
{str int}
%% type
[int
%% type
fn() -> (int, str)?
%% type
[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[int]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]
%% pat
Circle()
%% pat
1.5
%% pat
"a{x}"
%% pat
[a]
%% pat
=>
%% pat
9223372036854775808
%% pat
-9223372036854775808
%% pat
-9223372036854775809
%% pat
-x
%% pat
(a, b
%% pat
Rect(w: 1, h:, _)
%% pat
Rect(1, x)
%% pat
1..10 | 20..=30
%% pat
"plain" | none | true | false | _
%% pat
(a, (b, c))
%% pat
(a)
%% pat
x
%% pat
Pair(a: Some(b), c: none)
