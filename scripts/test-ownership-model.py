#!/usr/bin/env python3
"""Bounded ownership checks for ADRs 0067 and 0073. No external packages.

Generate legal programs only. Rejected fixtures go through check --json-v1
only, and must produce their documented diagnostics. Build fastc first.
"""
import argparse
import itertools
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
GOLDEN = ROOT / "tests" / "golden"
REJECTIONS = (
    "err_block_linear", "err_borrow", "err_borrow_positions", "err_borrow_mut",
    "err_mut_params", "err_mut_param_region", "err_region",
)
# A view has n elements and the original has n + 1. Exercise both sides
# of the 64-byte view and 1 KiB inline-array boundaries for 8-byte ints.
LENGTHS = (1, 2, 6, 7, 8, 9, 126, 127, 128, 129)
VALUES = ((3, 5), (-7, -2))
STEPS = {
    "write": "change_first(xs, delta)",
    "push": "extend_one(xs, delta)",
    "save": "snapshot = xs",
}

PREAMBLE = """import std.memory
import std.memory.{Block}

fn total(xs: borrow [int]) -> int {
    mut result = 0
    for x in xs {
        result += x
    }
    return result
}

fn copied(n: int, seed: int) -> [int] {
    mut kept: [int] = []
    region scratch {
        made = [seed].repeat(n)
        kept = made.copy()
    }
    return kept
}

fn change_first(xs: mut [int], delta: int) {
    xs[0] = xs[0] + delta
}

fn extend_one(xs: mut [int], delta: int) {
    xs.push(delta)
}

fn read_block(b: borrow Block[int]) -> int {
    mut result = 0
    for x in b {
        result += x
    }
    return result
}

fn stamp(b: Block[int], seed: int) -> Block[int] {
    mut out = b
    for i in 0..out.count() {
        out[i] = seed + i
    }
    return out
}

fn block_case(n: int, seed: int) {
    b = memory.alloc(int, n)
    print(read_block(b))
    if n == 0 {
        memory.free(b)
        return
    }
    filled = stamp(b, seed)
    print(read_block(filled))
    print(memory.to_array(filled))
    memory.free(filled)
}
"""

ARRAY_CASE = """
fn array_INDEX(n: int, seed: int, delta: int) {
    mut xs = copied(n + 1, seed)
    original = xs
    view = xs[0..n]
    STEPS
    print(total(original), total(view), total(snapshot), total(xs))
    print(original)
    print(view)
    print(snapshot)
    print(xs)
}
"""


def array_model(order, n, seed, delta):
    # Python snapshots are eager copies, independent of Fastc's COW decisions.
    xs = [seed] * (n + 1)
    original = xs.copy()
    view = xs[:n]
    for op in order:
        if op == "write":
            xs[0] += delta
        elif op == "push":
            xs.append(delta)
        elif op == "save":
            snapshot = xs.copy()
        else:
            raise ValueError(op)
    arrays = (original, view, snapshot, xs)
    return [" ".join(str(sum(a)) for a in arrays), *map(str, arrays)]


def program():
    functions = [PREAMBLE]
    calls, expected = [], []
    for index, order in enumerate(itertools.permutations(STEPS)):
        steps = "\n    ".join(STEPS[op] for op in order)
        functions.append(ARRAY_CASE.replace("INDEX", str(index)).replace("STEPS", steps))
        for n, (seed, delta) in itertools.product(LENGTHS, VALUES):
            calls.append(f"    array_{index}({n}, {seed}, {delta})")
            expected.extend(array_model(order, n, seed, delta))
    for n, (seed, _) in itertools.product((0, *LENGTHS), VALUES):
        calls.append(f"    block_case({n}, {seed})")
        expected.append("0")
        if n:
            filled = list(range(seed, seed + n))
            expected.extend([str(sum(filled)), str(filled)])
    source = "".join(functions) + "\nfn main() {\n" + "\n".join(calls) + "\n}\n"
    return source, "\n".join(expected) + "\n", len(calls)


def invoke(compiler, *args):
    return subprocess.run([compiler, *args], cwd=ROOT, timeout=90,
                          capture_output=True, text=True, check=False)


def verify_output(result, expected, profile):
    if result.returncode != 0:
        raise SystemExit(f"{profile} failed with exit {result.returncode}")
    if result.stdout != expected:
        pairs = itertools.zip_longest(result.stdout.splitlines(True), expected.splitlines(True))
        line = next(i for i, (a, b) in enumerate(pairs, 1) if a != b)
        raise SystemExit(f"{profile} ownership model mismatch at output line {line}")


def diagnostics(name):
    lines = (GOLDEN / f"{name}.err").read_text().splitlines()
    errors = [s.removeprefix("error: ") for s in lines if s.startswith("error: ")]
    if not errors or not all(errors):
        raise SystemExit(f"{name} has no usable error expectations")
    return errors


def verify_rejection(result, name, expected):
    if result.returncode != 1:
        raise SystemExit(f"{name} expected checker exit 1, got {result.returncode}")
    try:
        report = json.loads(result.stdout)
        if report["schema_version"] != 1 or report["status"] != "source_error":
            raise ValueError
        messages = [d["message"] for d in report["diagnostics"]]
        if not all(isinstance(m, str) for m in messages):
            raise ValueError
    except (KeyError, TypeError, ValueError):
        raise SystemExit(f"{name} missing valid source diagnostics") from None
    # Goldens may use a message prefix. Each check needs its own diagnostic.
    for fragment in sorted(expected, key=len, reverse=True):
        for i, message in enumerate(messages):
            if message.startswith(fragment):
                messages.pop(i)
                break
        else:
            raise SystemExit(f"{name} missing expected ownership diagnostic")


def self_test():
    if array_model(("write", "save", "push"), 1, 3, 5) != [
        "6 3 11 16", "[3, 3]", "[3]", "[8, 3]", "[8, 3, 5]"
    ]:
        raise SystemExit("ownership model known answer failed")
    source, expected, count = program()
    if count != 142 or len(expected.splitlines()) != 662 or "STEPS" in source or "INDEX" in source:
        raise SystemExit("incomplete ownership matrix")
    good = json.dumps({"schema_version": 1, "status": "source_error",
                       "diagnostics": [{"message": "example diagnostic"}]})
    verify_rejection(subprocess.CompletedProcess([], 1, good), "control", ["example"])
    for code, payload, errors in [(0, good, ["example"]), (101, good, ["example"]),
                                  (1, "{}", ["example"]), (1, good, ["unrelated"]),
                                  (1, good, ["example", "example"])]:
        try:
            verify_rejection(subprocess.CompletedProcess([], code, payload), "control", errors)
        except SystemExit:
            continue
        raise SystemExit("checker control incorrectly passed")
    for code, output in [(0, expected[:-1]), (1, expected)]:
        try:
            verify_output(subprocess.CompletedProcess([], code, output), expected, "control")
        except SystemExit:
            continue
        raise SystemExit("execution control incorrectly passed")
    print("ownership model controls passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="test the Python harness only")
    args = parser.parse_args()
    self_test()
    if args.self_test:
        return
    compiler = ROOT / "target/debug/fastc"
    checked = 0
    for name in REJECTIONS:
        expected = diagnostics(name)
        result = invoke(compiler, "check", GOLDEN / f"{name}.fc", "--json-v1")
        verify_rejection(result, name, expected)
        checked += len(expected)
    print(f"{len(REJECTIONS)} rejected fixtures, {checked} required diagnostics", flush=True)
    source, expected, count = program()
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "ownership.fc"
        path.write_text(source)
        for profile, flags in (("release", []), ("debug", ["--debug"])):
            result = invoke(compiler, "run", *flags, path)
            verify_output(result, expected, profile)
            print(f"{os.environ.get('CC', 'cc')} {profile} passed {count} ownership cases", flush=True)


if __name__ == "__main__":
    main()
