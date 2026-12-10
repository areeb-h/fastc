#!/usr/bin/env python3
"""Linux native dependency and lifecycle regression checks."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

def run(*args, env=None):
    return subprocess.check_output(args, text=True, env=env)

def main():
    compiler = str(Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/fastc").resolve())
    if sys.platform != "linux":
        print("Runtime symbol checks require Linux")
        return
    cases = [
        ("empty", "fn main() {}\n", "", False),
        ("scalar", "fn square(x: int) -> int = x * x\nfn main() { print(square(7)) }\n", "49\n", False),
        ("unreachable", "fn unused() -> int { print(1, 2)\nreturn 9 }\nfn main() { print(42) }\n", "42\n", False),
        ("transitive", "fn leaf() -> int { print(1, 2)\nreturn 9 }\nfn middle() -> int = leaf()\nfn main() { print(middle()) }\n", "1 2\n9\n", True),
        ("recursive", "fn sum(n: int) -> int { if n == 0 { return 0 }\nreturn n + sum(n - 1) }\nfn main() { print(sum(5)) }\n", "15\n", False),
        ("tuple", "fn main() { p = (20, 22)\nprint(p.0 + p.1) }\n", "42\n", False),
        ("record", "type Payment(amount: int, fee: int)\nfn net(p: Payment) -> int = p.amount - p.fee\nfn main() { print(net(Payment(amount: 150000, fee: 250))) }\n", "149750\n", False),
        ("nested", "type Point(x: int, y: int)\ntype Pair(a: Point, b: Point)\nfn main() { p = Pair(Point(10, 20), Point(12, 30))\nprint(p.a.x + p.b.x) }\n", "22\n", False),
        ("managed_record", "type Item(name: str, value: int)\nfn main() { p = Item(\"abc\".repeat(2), 42)\nprint(p.value) }\n", "42\n", True),
        ("optional", "fn value(x: int?) -> int = match x {\nnone => 0\nv => v\n}\nfn main() { print(value(42))\nprint(value(none)) }\n", "42\n0\n", False),
        ("sum", "type Decision = Approved(amount: int) | Rejected\nfn debit(d: Decision) -> int = match d {\nApproved(amount) => amount\nRejected => 0\n}\nfn main() { print(debit(Approved(42))) }\n", "42\n", False),
        ("guard", "fn classify(x: int) -> int = match x {\n0..10 => 1\n10 | 11 => 2\nv if v > 20 => 3\n_ => 4\n}\nfn main() { print(classify(42)) }\n", "3\n", False),
        ("match_block", "type Decision = Approved(amount: int) | Rejected\nfn process(d: Decision) {\nmatch d {\nApproved(amount) => { print(amount) }\nRejected => { print(0) }\n}\n}\nfn main() { process(Approved(42))\nprocess(Rejected) }\n", "42\n0\n", False),
        ("if_let", "fn process(x: int?) {\nif let v = x { print(v) } else { print(0) }\n}\nfn main() { process(42)\nprocess(none) }\n", "42\n0\n", False),
        ("match_managed", "fn process(x: bool) {\nmatch x {\ntrue => { print(1, 2) }\nfalse => { print(0) }\n}\n}\nfn main() { process(true) }\n", "1 2\n", True),
        ("field_mutation", "type Account(balance: int, transactions: int)\nfn main() {\nmut a = Account(100000, 0)\na.balance += 50000\na.transactions += 1\na.balance -= 25000\nprint(a.balance)\nprint(a.transactions)\n}\n", "125000\n1\n", False),
        ("nested_mutation", "type Point(x: int, y: int)\ntype Pair(a: Point, b: Point)\nfn main() {\nmut p = Pair(Point(10, 20), Point(12, 30))\nq = p\np.a.x = 42\nprint(p.a.x)\nprint(q.a.x)\n}\n", "42\n10\n", False),
        ("array_mutation", "fn main() {\nmut a = [1, 2]\na[0] = 42\nprint(a[0])\n}\n", "42\n", True),
        ("record_eq", "type Account(id: int, balance: int)\nfn main() {\na = Account(1, 42)\nb = Account(1, 42)\nc = Account(1, 43)\nif a == b { print(1) }\nif a != c { print(2) }\n}\n", "1\n2\n", False),
        ("tuple_eq", "fn main() {\nif (1, 2) == (1, 2) { print(42) }\n}\n", "42\n", False),
        ("optional_recovery", "fn validate(x: int) -> int? {\nif x <= 0 { return none }\nx\n}\nfn calculate(x: int) -> int? {\nv = validate(x)?\nv - 10\n}\nfn main() {\nprint(calculate(100) catch 0)\nprint(calculate(-100) catch 0)\n}\n", "90\n0\n", False),
        ("typed_error", "type Failure(code: int)\nfn validate(x: int) -> int ! Failure {\nif x < 0 { return Failure(7) }\nx\n}\nfn forward(x: int) -> int ! Failure {\nv = validate(x)?\nv + 1\n}\nfn main() {\nprint(forward(41) catch e => e.code)\nprint(forward(-1) catch e => e.code)\n}\n", "42\n7\n", False),
        ("managed_error", "type Failure(reason: str)\nfn validate(x: int) -> int ! Failure {\nif x < 0 { return Failure(\"bad\".repeat(2)) }\nx\n}\nfn main() {\nprint(validate(-1) catch e => e.reason.count())\n}\n", "6\n", True),
        ("nested_eq", "type Money(amount: int, currency: int)\ntype Account(id: int, balance: Money)\nfn main() {\na = Account(1, Money(42, 1))\nb = Account(1, Money(42, 1))\nc = Account(1, Money(42, 2))\nif a == b { print(1) }\nif a != c { print(2) }\n}\n", "1\n2\n", False),
        ("nested_tuple_eq", "fn main() {\nif (1, (2, 3)) == (1, (2, 3)) { print(1) }\nif (1, (2, 3)) != (1, (2, 4)) { print(2) }\nif (0.0, 1) == (-0.0, 1) { print(3) }\n}\n", "1\n2\n3\n", False),
        ("optional_eq", "fn eq(a: int?, b: int?) -> bool = a == b\nfn main() {\nif eq(none, none) { print(1) }\nif not eq(none, 42) { print(2) }\nif not eq(42, none) { print(3) }\nif eq(42, 42) { print(4) }\nif not eq(42, 43) { print(5) }\n}\n", "1\n2\n3\n4\n5\n", False),
        ("optional_record_eq", "type Money(amount: int, currency: int)\nfn eq(a: Money?, b: Money?) -> bool = a == b\nfn main() {\nif eq(none, none) { print(1) }\nif eq(Money(42, 1), Money(42, 1)) { print(2) }\nif not eq(Money(42, 1), Money(42, 2)) { print(3) }\nif not eq(Money(42, 1), none) { print(4) }\n}\n", "1\n2\n3\n4\n", False),
        ("format", "fn main() { print(1, 2) }\n", "1 2\n", True),
        ("array", "fn main() { print([1, 2].count()) }\n", "2\n", True),
    ]
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        env = dict(os.environ, FASTC_CACHE=str(root / "cache"), FASTC_TARGET_CPU="portable")
        for name, source, expected, managed in cases:
            src = root / (name + ".fc")
            src.write_text(source)
            for debug in (False, True):
                exe = root / (name + ("-debug" if debug else "-release"))
                args = [compiler, "build", str(src), "-o", str(exe)]
                if debug:
                    args.append("--debug")
                run(*args, env=env)
                assert run(str(exe), env=env) == expected, name
                symbols = {line.split()[-1] for line in run("nm", str(exe)).splitlines() if line.split()}
                if debug:
                    assert "fc_rt_init" in symbols, name
                    assert "fc_tracker_alloc" in symbols, name
                elif managed:
                    assert "fc_rt_init_release" in symbols, name
                else:
                    forbidden = {"fc_rt_init", "fc_rt_init_release", "fc_rt_finish", "fc_rt_finish_release", "fc_rt_al", "fc_heap", "heap_fn", "fc_tracker_alloc"}
                    assert not symbols & forbidden, (name, symbols & forbidden)
    print("Runtime capability dependency checks passed")

if __name__ == "__main__":
    main()
