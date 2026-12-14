%% block
{
    x = 1
    mut y = 2
    mut z: int = 3
    w: [str] = []
}
%% block
{
    let x = 1
    y = 2
}
%% block
{
    var x = 1
}
%% block
{
    const x = 1
}
%% block
{
    let = 1
    let: int = 2
}
%% block
{
    mut 1 = 2
    mut fn = 3
    mut x 4
    mut y: = 5
    ok = 6
}
%% block
{
    x: int 5
    y: = 2
}
%% block
{
    mut x: int? = none
    mut m: {str: [int]} = {}
}
%% block
{
    region r {
        xs = [1, 2]
        print(xs.copy())
    }
}
%% block
{
    region = 3
    region r
    region {
    }
}
%% block
{
    if a {
        b()
    }
    if a {
        b()
    } else {
        c()
    }
    if a {
    }
    else if b {
    }
    else {
    }
}
%% block
{
    if a {
    } else c()
    if a {
    } else
        c()
}
%% block
{
    if a then b()
    if a then b() else c()
    if a then return else c()
    if a then x = 1 else y = 2
    if a then b()
    else c()
    if a then b() else {
        c()
    }
    if a then
        b()
}
%% block
{
    if a then
}
%% block
{
    if a then b() else
}
%% block
{
    if {
    }
    if a
    b()
}
%% block
{
    if let x = f() {
        g(x)
    }
    if let x = f() then g(x)
    if let x = f() then g(x) else h()
    if let x = f() {
    } else {
        h()
    }
    if let x = f() {
    }
    else h()
}
%% block
{
    if let = f() {
    }
    if let 1 = 2 {
    }
    if let x f() {
    }
    if let x = f() g()
}
%% block
{
    if let fn = 1 {
    }
}
%% block
{
    while x < 3 {
        x += 1
    }
    while x < 3 do x += 1
    while true do
        break
    for i in 0..3 {
        continue
    }
    for (i, x) in xs.enumerate() do print(i)
    for x in xs do if x then break
}
%% block
{
    for x xs {
    }
    for in xs {
    }
    for x in {
    }
    while {
    }
    while x
}
%% block
{
    do = 1
    print(do)
    while do do do = 2
}
%% block
{
    return
    return 1
    return f() + 2
    fail Err(1)
    fail
    break
    continue
}
%% block
{
    if a {
        fail
    }
    if a then fail else return
    return }
%% block
{
    fail }
%% block
{
    x = f() catch return
    y = f() catch e => fail e
    z = f() catch break
    w = f() catch continue
    v = f() catch fail
    u = f() catch return 3
}
%% block
{
    x = 1
    x += 1
    x -= 1
    x *= 2
    x /= 2
    x &= 1
    x |= 1
    x ^= 1
    x <<= 1
    x >>= 1
    xs[0] = 1
    xs[i] += 2
    p.x = 3
    p.x.y -= 4
    t.0 = 5
}
%% block
{
    f() = 1
    1 = 2
    "s" += 1
    xs[0..2] = ys
    (a) = 1
}
%% block
{
    (a, b) = t
    (a, (b, _)) = t
    (_, _) = t
    (a, b): (int, int) = t
    (a, 1) = t
    (a, f()) = t
    (a, b) += t
    (a, (b, c.d)) = t
}
%% block
{
    x = = 1
    x += 
    y = 2
}
%% block
{
    f()
    f(x) g(y)
    a b
    1 2 3
    ok()
}
%% block
{
    fn inner() {
    }
    ok()
}
%% block
{
    x = 1 y = 2
    z = 3
}
%% block
{
    assert x
    assert x == 1
    assert x != y, "differ"
    assert f(x) == 2
    assert xs.count() > g(), "message {x}"
    assert a < b and c
    assert not ok
    assert x in xs
    assert [1, f()] == ys
    assert {"a": 1} == m
    assert "{x}" == "{f()}"
    assert (a, -b) >= (c, d.e)
    assert xs[0..i] <= ys[1..]
    assert t.0 == u.1
}
%% block
{
    assert
    assert x,
    assert x, y, z
}
%% block
{
    assert "quote \" and {x}" == s
    assert a ==
        b
}
%% block
{
}
%% block
{}
%% block
{ x = 1 }
%% block
{ x = 1
}
%% block
{
    x = 1
%% block
{
    {
        x = 1
    }
}
%% block
{
    x = (
    y = 2
}
%% block
{
    x = [1,
        2]
    y = {
        "a": 1
    }
}
%% block
{
    x = f({)
    y = 2
    z = g(}
    w = 3
}
%% block
{
    if a {
        x = = 1
        y = 2
    }
    z = 3
}
%% block
x = 1
%% block
{
    x = 1
}
y = 2
%% block
{
    x = 1
}}
%% block
{
    }
}
%% block
{
    match x {
        1 => {
            y = 1
        }
        _ => {
            return
        }
    }
    z = match x {
        A => {
            1
        }
        B => 2
    }
}
%% block
{
    match x {
        1 => {
            y = = 1
            z = 2
        }
        2 => y = 3
        _ => {}
    }
}
%% block
{
    match x {
        1 => {
        2 => 3
    }
}
%% block
{
    xs.map(x => x * 2).filter(it > 1)
    f = (a, b) => a + b
}
%% block
{
    mut if = 1
    for fn in xs {
    }
    region match {
    }
}
%% block
{
    if a {
        if a {
            if a {
                if a {
                    if a {
                        if a {
                            if a {
                                if a {
                                    if a {
                                        if a {
                                            if a {
                                                if a {
                                                    if a {
                                                        if a {
                                                            if a {
                                                                if a {
                                                                    if a {
                                                                        if a {
                                                                            if a {
                                                                                if a {
                                                                                    if a {
                                                                                        if a {
                                                                                            if a {
                                                                                                if a {
                                                                                                    if a {
                                                                                                        if a {
                                                                                                            if a {
                                                                                                                if a {
                                                                                                                    if a {
                                                                                                                        if a {
                                                                                                                            if a {
                                                                                                                                if a {
                                                                                                                                    if a {
                                                                                                                                        if a {
                                                                                                                                            if a {
                                                                                                                                                if a {
                                                                                                                                                    if a {
                                                                                                                                                        if a {
                                                                                                                                                            if a {
                                                                                                                                                                if a {
                                                                                                                                                                    if a {
                                                                                                                                                                        if a {
                                                                                                                                                                            if a {
                                                                                                                                                                                if a {
                                                                                                                                                                                    if a {
                                                                                                                                                                                        if a {
                                                                                                                                                                                            if a {
                                                                                                                                                                                                if a {
                                                                                                                                                                                                    if a {
                                                                                                                                                                                                        if a {
                                                                                                                                                                                                            if a {
                                                                                                                                                                                                                if a {
                                                                                                                                                                                                                    if a {
                                                                                                                                                                                                                        if a {
                                                                                                                                                                                                                            if a {
                                                                                                                                                                                                                                if a {
                                                                                                                                                                                                                                    if a {
                                                                                                                                                                                                                                        if a {
                                                                                                                                                                                                                                            if a {
                                                                                                                                                                                                                                                if a {
                                                                                                                                                                                                                                                    if a {
                                                                                                                                                                                                                                                        if a {
                                                                                                                                                                                                                                                            if a {
                                                                                                                                                                                                                                                                if a {
                                                                                                                                                                                                                                                                    if a {
                                                                                                                                                                                                                                                                        if a {
                                                                                                                                                                                                                                                                            if a {
                                                                                                                                                                                                                                                                                if a {
                                                                                                                                                                                                                                                                                    if a {
x = 1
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
}
}
}
}
}
}
}
}
%% block
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
{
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
}
}
}
}
}
}
}
}
}

%% block
{
    if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then if a then b()
}
%% block
{
    x = 1
    else else else 
}
%% block
{
    if a {
    } else if b then c() else if d {
    }
}
%% block
{
    x = 1
    x = 1
    x = 1
    y = "{{{
}
%% expr
match x {
    1 => {
        y = 1
    }
    _ => {
        if a then return
    }
}
%% expr
match x {
    1 => {
        let y = 1
    }
    2 => 3
}
%% expr
f() catch {
    return
}
%% block
{
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    x = not not not not not not
    y = [[[[1]]]]
    if a {
        if b {
            z = 1
        }
    }
}
%% expr
f() catch e => {
    print(e)
    0
}
%% expr
f() catch _ => {}
%% expr
f() catch _ => {"a": 1}
%% expr
match x {
    2 => continue
    _ => x
}
%% expr
match x {
    2 => {
        continue
    }
    _ => x
}
