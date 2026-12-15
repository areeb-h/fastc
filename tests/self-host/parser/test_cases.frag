%% file
test "adds" for (a, b, want) in [
    (1, 2, 3),
    (-1, 1, 0),
] {
    assert add(a, b) == want
}
%% file
test "picks" for i in [0, 3, 1] panics "out of bounds" {
    print(xs[i])
}
%% file
test "plain" {
    assert true
}
test "named" for Point(x: x, y: _) in [Point(x: 1, y: 2)] {
    assert x == 1
}
%% file
test "none" for x in [] {
    assert x
}
%% file
test "called" for x in rows() {
    assert x
}
%% file
test "method" for x in [1, 2].reverse() {
    assert x
}
%% file
test "no in" for x [1] {
    assert x
}
%% file
test "for" {
    for x in [1] {
        assert x == 1
    }
}
