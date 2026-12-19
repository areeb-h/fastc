"""An independent oracle for std.par's float orders (ADR 0117 sections
3.2 and 3.3, ADR 0064 section 5), written from the ADR's text, not from
the runtime: it prints what tests/par/float_sums.fc must print, line by
line. Python floats are IEEE 754 doubles with round-to-nearest, as the C
runtime's are. crates/cli/tests/par.rs compares the two bit for bit."""

BLOCK = 4096
LEAVES = 4096


def tree(values, combine):
    """Section 3.2: pairwise levels; an odd last value moves up unchanged."""
    while len(values) > 1:
        nxt = [combine(values[i], values[i + 1]) for i in range(0, len(values) - 1, 2)]
        if len(values) % 2:
            nxt.append(values[-1])
        values = nxt
    return values


def par_sum(xs):
    """Section 3.3: blocks of 4096; in a block eight accumulators from +0.0,
    element i to accumulator i mod 8, combined ((a0+a1)+(a2+a3))+((a4+a5)+(a6+a7));
    the blocks' sums in section 3.2's tree; no element: +0.0."""
    sums = []
    for start in range(0, len(xs), BLOCK):
        a = [0.0] * 8
        for i, x in enumerate(xs[start:start + BLOCK]):
            a[i % 8] += x
        sums.append(((a[0] + a[1]) + (a[2] + a[3])) + ((a[4] + a[5]) + (a[6] + a[7])))
    out = tree(sums, lambda p, q: p + q)
    return out[0] if out else 0.0


def par_reduce(xs, identity, combine, chunk=None):
    """Section 3.2: leaves of `chunk` elements (default max(1, ceil(n / 4096))),
    each a left fold from the identity, then the tree; no element: the identity."""
    n = len(xs)
    c = chunk if chunk is not None else max(1, -(-n // LEAVES))
    leaves = []
    for start in range(0, n, c):
        acc = identity
        for x in xs[start:start + c]:
            acc = combine(acc, x)
        leaves.append(acc)
    out = tree(leaves, combine)
    return out[0] if out else identity


def inputs(n, seed):
    """The inputs float_sums.fc builds: a linear congruential generator in
    integers, scaled to [-500000, 500000) with an occasional large value."""
    s = seed
    xs = []
    for i in range(n):
        s = (s * 1103515245 + 12345) % 2147483648
        x = (s / 2147483648.0 - 0.5) * 1000000.0
        if i % 1000 == 7:
            x = x * 1.0e10
        xs.append(x)
    return xs


def main():
    for n in [0, 1, 7, 8, 9, 4095, 4096, 4097, 8192, 12293, 100003]:
        xs = inputs(n, n + 1)
        print(repr(par_sum(xs)))
        print(repr(par_reduce(xs, 0.0, lambda a, b: a + b)))
        print(repr(par_reduce(xs, 0.0, lambda a, b: a + b, 5)))
        print(repr(par_reduce(xs, 1.0, lambda a, b: a * 0.5 + b, 3)))
        print(repr(par_reduce([x * x for x in xs], 0.0, lambda a, b: a + b)))
    tenths = [0.1] * 10000
    print(repr(par_sum(tenths)))
    print(repr(par_reduce(tenths, 0.0, lambda a, b: a + b)))


main()
