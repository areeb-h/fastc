%% file
test "same" {
    assert 1 == 1
}

test "same" {
    assert 2 == 2
}

test "other" {
    assert 3 == 3
}
%% file
predicate p(a: int) { x = $a }
predicate p(a: int) { x = $a }
export predicate q(a: int) { y = $a }
predicate q(a: int) { y = $a }

fn main() {}
