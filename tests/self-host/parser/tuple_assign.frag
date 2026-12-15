%% block
{
    (a, b) = (b, a + b)
    (xs[i], xs[j]) = (xs[j], xs[i])
    (p.x, (m["k"], _), q) = v
    mut (c, (d, _)) = (0, (1, 2))
}
%% block
{
    (a, b) += (1, 2)
}
%% block
{
    (f(), b) = (1, 2)
}
%% block
{
    mut (xs[0], b) = (1, 2)
}
%% block
{
    mut (a, f()) = (1, 2)
}
%% block
{
    mut (a) = 1
}
%% block
{
    mut (a, b): (int, int) = (1, 2)
}
%% block
{
    mut (a, b) (1, 2)
}
%% block
{
    (a, b) -= c
}
