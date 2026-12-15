%% block
{
    assert reserve(9) fails
}
%% block
{
    assert reserve(9) fails Busy(9)
}
%% block
{
    assert reserve(-1) fails Gone(_), "negative: {n}"
}
%% block
{
    assert reserve(-1) fails, "m"
}
%% block
{
    assert f() fails Busy | Gone
    assert g()? fails Busy(n: 1)
}
%% block
{
    fails = 1
    assert fails == 1
    assert f(fails) fails
}
%% block
{
    assert f() fails Busy(
}
%% block
{
    assert f() fails,
}
