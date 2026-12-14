#!/usr/bin/env python3
"""Differential fuzzing of std.json `decode` (ADR 0069).

Generates random JSON for the types in `json_decode.fc` (valid documents
and mutations of them: flipped, dropped and inserted characters, edge
numbers, escaped, duplicated, unknown and missing keys, deep nesting,
stray whitespace) and runs it through `json_decode.fc` built by two
compilers. Every output line must be identical: the value read, or the
error with its offset, message and field.

    python3 tests/fuzz/json_decode.py --baseline /path/to/old/fastc
    python3 tests/fuzz/json_decode.py --baseline old/fastc --cases 200000 --seed 7

The baseline is a compiler from before the direct decoder (1b90af0) or
any compiler whose `decode` is trusted; `--debug` builds the compiler
under test with the sanitizers and leak tracker (the baseline stays a
release build: its own leaks are not under test). Exit status 1 on any difference.
"""
import argparse
import json
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
PROGRAM = os.path.join(HERE, "json_decode.fc")
CHUNK = 900_000  # read_stdin_text reads at most 1 MiB

EDGE_INTS = ["0", "-0", "1", "-1", "01", "1.0", "1e3", "1E3", "-", "9223372036854775807",
             "9223372036854775808", "-9223372036854775808", "-9223372036854775809",
             "999999999999999999", "1000000000000000000", "18446744073709551615",
             "18446744073709551616", "2147483647", "2147483648", "-2147483649", "1e400",
             "-1e400", "1e-400", "0.1", "-0.0", "1.", ".5", "+1", "0x10", "Infinity", "NaN",
             "123456789012345678901234567890", "4.9e-324", "2.2250738585072014e-308",
             "9007199254740993", "1.7976931348623157e308"]
EDGE_STRINGS = ['""', '"a"', '"\\u00e9"', '"\\ud83d\\ude00"', '"\\ud83d"', '"\\n\\t\\"\\\\/"',
                '"José"', '"\\u0000"', '"\\x"', '"\\u12"', '"tab\there"', '"日本"', '"\\/"']
KEYS = ["id", "customer", "paid", "note", "items", "total", "kind", "small", "big", "extra",
        "pair", "maybe", "level", "sku", "qty", "price", "tags", "a", "b", "c", "firstName",
        "first_name", "hidden", "name", "role", "limit", "n", "label", "v", "w", "o", "type", "size", "\\u0069d", "i\\u0064",
        "", "ID", "unknown"]
WS = [" ", "\t", "\r", "  "]


def num(r):
    if r.random() < 0.3:
        return r.choice(EDGE_INTS)
    if r.random() < 0.5:
        return str(r.randint(-10**6, 10**6))
    return repr(r.uniform(-1e6, 1e6))


def string(r):
    if r.random() < 0.3:
        return r.choice(EDGE_STRINGS)
    alphabet = "abcXYZ019 _-é日\\\"/"
    out = []
    for _ in range(r.randint(0, 8)):
        c = r.choice(alphabet)
        out.append("\\" + c if c in '\\"' else c)
    return '"' + "".join(out) + '"'


def any_value(r, depth=0):
    k = r.randint(0, 7 if depth < 3 else 4)
    if k == 0:
        return "null"
    if k == 1:
        return r.choice(["true", "false"])
    if k in (2, 3):
        return num(r)
    if k == 4:
        return string(r)
    if k == 5:
        return "[" + ",".join(any_value(r, depth + 1) for _ in range(r.randint(0, 3))) + "]"
    return "{" + ",".join(f'"{r.choice(KEYS)}":{any_value(r, depth + 1)}' for _ in range(r.randint(0, 3))) + "}"


def obj(r, members):
    """An object of `members` (key, text), sometimes shuffled."""
    members = list(members)
    if r.random() < 0.5:
        r.shuffle(members)
    return "{" + ",".join(f'"{k}":{v}' for k, v in members) + "}"


def item(r):
    m = [("sku", string(r)), ("qty", num(r) if r.random() < 0.2 else str(r.randint(0, 99))),
         ("price", num(r) if r.random() < 0.2 else f"{r.randint(0, 999)}.{r.randint(0, 99)}")]
    if r.random() < 0.5:
        m.append(("tags", "[" + ",".join(string(r) for _ in range(r.randint(0, 3))) + "]"))
    return obj(r, m)


def order(r):
    m = [("id", str(r.randint(0, 10**9))), ("customer", string(r)), ("paid", r.choice(["true", "false"])),
         ("note", r.choice(["null", string(r)])), ("items", "[" + ",".join(item(r) for _ in range(r.randint(0, 4))) + "]"),
         ("total", num(r))]
    optional = [("kind", r.choice(['"Small"', '{"type":"Large","size":3}', '{"size":2,"type":"Large"}', '"Huge"', '{"type":"Small"}'])),
                ("small", r.choice(EDGE_INTS[:20])), ("big", r.choice(EDGE_INTS)),
                ("extra", obj(r, [(r.choice(KEYS), str(r.randint(0, 9))) for _ in range(r.randint(0, 3))])),
                ("pair", r.choice(["null", '[1,"x"]', '[1]', '[1,"x",2]'])), ("maybe", r.choice(["null", "5", '"5"'])),
                ("level", num(r))]
    m += [x for x in optional if r.random() < 0.4]
    return obj(r, m)


def nest(r):
    m = [("v", "[" + ",".join("[" + ",".join(num(r) for _ in range(r.randint(0, 3))) + "]" for _ in range(r.randint(0, 3))) + "]")]
    if r.random() < 0.5:
        m.append(("w", "[[" + ",".join(item(r) for _ in range(r.randint(0, 2))) + "]]"))
    if r.random() < 0.5:
        m.append(("o", "[" + ",".join(r.choice(["null", "1", "-0", "1.5"]) for _ in range(r.randint(0, 3))) + "]"))
    return obj(r, m)


def update(r):
    m = [x for x in [("name", r.choice(["null", string(r)])), ("role", r.choice(["null", string(r)])), ("limit", num(r))] if r.random() < 0.6]
    return obj(r, m)


def deep(r):
    n = r.choice([3, 100, 510, 511, 512, 513, 600])
    kind = r.choice("NI")
    if kind == "N":
        return "N", '{"v":' + "[" * n + "]" * n + "}"
    return "I", "[" * n + "]" * n


GENERATORS = {
    "O": order,
    "I": lambda r: "[" + ",".join(item(r) for _ in range(r.randint(0, 4))) + "]",
    "S": lambda r: obj(r, [("a", num(r)), ("b", r.choice(["null", string(r)]))] + ([("c", "1")] if r.random() < 0.3 else [])),
    "R": lambda r: obj(r, [(r.choice(["firstName", "first_name", "firstName"]), string(r))] + ([("hidden", "1")] if r.random() < 0.3 else [])),
    "P": lambda r: obj(r, [("n", num(r))] + ([("label", string(r))] if r.random() < 0.5 else [])),
    "N": nest,
    "M": lambda r: update(r),
    "A": lambda r: update(r),
    "F": num,
    "Z": num,
    "T": string,
}

MUTATION_CHARS = '{}[]:,"\\ 0123456789-.eEtrufalsn' + "é"


def mutate(r, text):
    s = list(text)
    for _ in range(r.randint(1, 3)):
        op = r.randint(0, 9)
        p = r.randrange(len(s) + 1)
        if op == 0 and s:
            del s[min(p, len(s) - 1)]
        elif op == 1:
            s.insert(p, r.choice(MUTATION_CHARS))
        elif op == 2 and s:
            s[min(p, len(s) - 1)] = r.choice(MUTATION_CHARS)
        elif op == 3:
            s.insert(p, r.choice(WS))
        elif op == 4:  # a duplicate or unknown member after the first `{`
            joined = "".join(s)
            at = joined.find("{")
            if at >= 0:
                key = r.choice(KEYS)
                joined = joined[:at + 1] + f'"{key}":{any_value(r)},' + joined[at + 1:]
                s = list(joined)
        elif op == 5:  # drop a member
            joined = "".join(s)
            at = joined.find(",", p)
            if at >= 0:
                end = joined.find(",", at + 1)
                if end > 0:
                    s = list(joined[:at] + joined[end:])
        elif op == 6:  # truncate
            s = s[:p]
        elif op == 7:  # an escape in a key
            joined = "".join(s)
            joined = joined.replace('"id"', '"\\u0069d"', 1).replace('"sku"', '"s\\u006bu"', 1)
            s = list(joined)
        elif op == 8:  # replace a number
            joined = "".join(s)
            digits = [i for i, c in enumerate(joined) if c.isdigit()]
            if digits:
                i = r.choice(digits)
                j = i
                while j < len(joined) and (joined[j].isdigit() or joined[j] in ".eE+-"):
                    j += 1
                joined = joined[:i] + r.choice(EDGE_INTS) + joined[j:]
                s = list(joined)
        else:  # trailing text
            s.append(r.choice([" ", "x", ",", "}", "]", " null", "\t"]))
    return "".join(s).replace("\n", "")


def cases(seed, count):
    r = random.Random(seed)
    out = []
    kinds = list(GENERATORS)
    for _ in range(count):
        if r.random() < 0.02:
            kind, text = deep(r)
        else:
            kind = r.choice(kinds)
            text = GENERATORS[kind](r)
        if r.random() < 0.15:
            text = r.choice(WS) + text + r.choice(WS)
        if r.random() < 0.6:
            text = mutate(r, text)
        out.append(f"{kind} {text}")
    return out


def build(compiler, out, debug):
    cmd = [compiler, "build", PROGRAM, "-o", out] + (["--debug"] if debug else [])
    subprocess.run(cmd, check=True, cwd=ROOT)


def run(binary, lines):
    """Each line's output, fed in chunks under read_stdin_text's limit."""
    results = []
    chunk, size = [], 0
    def flush():
        if not chunk:
            return
        data = ("\n".join(chunk)).encode()
        p = subprocess.run([binary], input=data, capture_output=True, timeout=600)
        if p.returncode != 0:
            sys.exit(f"{binary} exited {p.returncode}: {p.stderr.decode(errors='replace')[-2000:]}")
        got = p.stdout.decode().split("\n")
        if got and got[-1] == "":
            got.pop()
        if len(got) != len(chunk):
            sys.exit(f"{binary}: {len(got)} lines for {len(chunk)} cases")
        results.extend(got)
    for line in lines:
        n = len(line.encode()) + 1
        if size + n > CHUNK:
            flush()
            chunk, size = [], 0
        chunk.append(line)
        size += n
    flush()
    return results


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--baseline", required=True, help="the trusted compiler")
    ap.add_argument("--compiler", default=os.path.join(ROOT, "target", "release", "fastc"))
    ap.add_argument("--cases", type=int, default=50_000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--program", default="json_decode.fc",
                    help="json_select.fc shows a few fields of each value, so the rest are skipped")
    ap.add_argument("--debug", action="store_true", help="a sanitized debug build of the compiler under test")
    a = ap.parse_args()
    global PROGRAM
    PROGRAM = os.path.join(HERE, a.program)
    lines = cases(a.seed, a.cases)
    with tempfile.TemporaryDirectory() as tmp:
        old, new = os.path.join(tmp, "old"), os.path.join(tmp, "new")
        build(a.baseline, old, False)
        build(a.compiler, new, a.debug)
        want, got = run(old, lines), run(new, lines)
    oks = sum(1 for w in want if w.startswith("ok"))
    diffs = [(l, w, g) for l, w, g in zip(lines, want, got) if w != g]
    print(f"{len(lines)} cases (seed {a.seed}): {oks} decoded, {len(lines) - oks} refused; {len(diffs)} differ")
    for l, w, g in diffs[:20]:
        print(f"input:    {l[:300]}\nbaseline: {w[:300]}\ncompiler: {g[:300]}\n")
    sys.exit(1 if diffs else 0)


if __name__ == "__main__":
    main()
