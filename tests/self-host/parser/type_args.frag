%% expr
f[int](x)
%% expr
json.decode[Todo](t)
%% expr
db.one[int](q)
%% expr
all[[str]](db, q)
%% expr
f[A, B?](x)
%% expr
xs[0](1)
%% expr
xs[i](1)
%% expr
xs [int](1)
%% expr
f[](x)
%% expr
f[int]
%% expr
f[g[int](1)]
%% expr
f[int, ](x)
%% expr
f[int | str](x)
%% expr
f[{str: int}, (int, str), fn(int) -> str](x)
%% expr
f[a + 1](x)
%% expr
f[1, int](x)
%% expr
shapes.Box[int](v: 1)
%% expr
t.0[int](x)
%% expr
a.b[c].d[int](1)
%% expr
f[int](x)[0]
%% expr
f[int] (x)
%% expr
f[(]](x)
%% expr
f[int
%% expr
x => f[x](1)
%% block
{
    n = db.one[int](q)?
    todos = all[Todo](db, sql { SELECT * FROM todos })
    v = xs[i]
    m.get[str]("k", fallback: "")
}
