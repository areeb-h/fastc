%% block
{
    o = parse(t) catch e {
        eprint("bad: {e.message}")
        return "error"
    }
    v = f() catch _ { 0 }
    w = g() catch {}
    x = h() catch e => {}
}
%% block
{
    if ok() catch flag {
        go()
    }
    while more() catch done {
        step()
    }
    for x in xs() catch empty {
        use(x)
    }
    match pick() catch d {
        _ => 1
    }
    if let v = find() catch fallback {
        use(v)
    }
    if (ok() catch e {
        false
    }) {
        go()
    }
}
%% block
{
    y = if f() catch e { false } then 1 else 2
}
%% expr
match x {
    1 => return
    2 => fail NotFound(x)
    3 => break
    _ if x == n => continue
    _ if (ok) => return x * 2
    _ if xs.any(y => y == n) => 1
    _ => 0
}
%% expr
f() catch e {
    1
}
%% expr
f() catch {
    print("x")
}
%% expr
f() catch e => {
    print("x")
}
%% expr
match x {
    _ => return 1 2
}
%% expr
"{xs.map(x => x + 1)}"
%% expr
match x {
    _ if "{n => 1}" == s => 0
}
%% expr
f() catch e {
    Busy => 1
    Missing(id) => 2
}
%% expr
f() catch _ {
    Missing(id:) => 1
}
%% expr
f() catch why {

    pay.Busy | Missing(_) => { 1 }
}
%% expr
f() catch _ {
    X => X + 1
}
%% expr
f() catch _ {
    x => x + 1
}
%% expr
f() catch e {
}
