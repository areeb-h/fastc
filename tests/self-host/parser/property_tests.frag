%% file
test "reverses" (xs: [int]) {
    assert rev(rev(xs)) == xs
}
%% file
test "prices" (cents: int, label: str, tags: [str]?) {
    if cents < 0 {
        return
    }
    assert decode(encode(cents, label))? == (cents, label)
}
%% file
test "both" (x: int) for y in [1] {
    assert x == y
}
%% file
test "panics" (x: int) panics "no" {
    assert x == 0
}
%% file
test "empty" () {
    assert true
}
%% file
test "defaulted" (x: int = 3) {
    assert x == x
}
%% file
test "borrowed" (x: borrow [int]) {
    assert x == x
}
%% file
test "changed" (x: mut int) {
    assert x == x
}
%% file
test "unclosed" (x: int {
    assert x == x
}
