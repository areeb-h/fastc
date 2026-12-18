#!/usr/bin/env python3
"""Writes the router programs of ADR 0008's exit check: 20 handlers, the
same in every program, and a loop dispatching 100M requests over a fixed
4096-entry key sequence. Run from anywhere; the .fc files are checked in,
so this only needs running again when the handlers change.

- router_match.fc: the baseline, a plain `match` on the key calling the
  handlers by name, as a programmer would write it without function values.
- router_value.fc: the handlers in a `[fn(int) -> int]`, indexed by key.
- router_table.fc: the 4096 requests resolved to their handler values first,
  a `[fn(int) -> int]` read in the loop (no key at all).
- router_map.fc: the handlers in a `{str: fn(int) -> int}` looked up once
  each into the array the loop indexes, as a routing table built from names.
- router_ints.fc: no function values; the key goes through a `[int]` table
  of handler numbers, then the plain `match`. It reads memory as
  router_value does, so the two differ only in how the call is made.
"""
from pathlib import Path

HERE = Path(__file__).resolve().parent
OPS = [
    "(x ^ {a}) + {b}",
    "(x * {c}) & 1048575",
    "(x >> {s}) + {a}",
    "((x + {b}) * {c}) & 524287",
    "(x ^ (x >> {s})) + {b}",
]


def handlers():
    out = []
    for j in range(20):
        op = OPS[j % len(OPS)].format(a=1000 + 37 * j, b=11 * j + 1, c=3 + 2 * j, s=1 + j % 7)
        out.append(f"fn h{j}(x: int) -> int = {op}")
    return "\n".join(out)


HEAD = """\
# ADR 0008 exit check, router: {what}
# Written by gen_router.py; see bench/function_values/README.md.
import std.process

{handlers}

# 4096 keys in 0..20 from a fixed-seed linear congruential generator.
fn keys() -> [int] {{
    mut s = 20261218
    mut out: [int] = []
    for _ in 0..4096 {{
        s = (s * 1103515245 + 12345) % 2147483648
        out.push((s >> 16) % 20)
    }}
    out
}}

fn requests() -> int {{
    argv = process.args() catch []
    if argv.count() > 0 then argv[0].to_int() catch 0 else 100000000
}}
"""

MATCH = """
fn route(keys: [int], n: int) -> int {
    mut acc = 0
    for i in 0..n {
        x = i & 65535
        acc += match keys[i & 4095] {
""" + "".join(f"            {j} => h{j}(x)\n" for j in range(19)) + """\
            _ => h19(x)
        }
    }
    acc
}

fn main() {
    print(route(keys(), requests()))
}
"""

LIST = "\n" + "".join(f"        h{j},\n" for j in range(19)) + "        h19\n    "

VALUE = f"""
fn route(handlers: [fn(int) -> int], keys: [int], n: int) -> int {{
    mut acc = 0
    for i in 0..n {{
        handler = handlers[keys[i & 4095]]
        acc += handler(i & 65535)
    }}
    acc
}}

fn main() {{
    handlers: [fn(int) -> int] = [{LIST}]
    print(route(handlers, keys(), requests()))
}}
"""

TABLE = f"""
fn route(table: [fn(int) -> int], n: int) -> int {{
    mut acc = 0
    for i in 0..n {{
        handler = table[i & 4095]
        acc += handler(i & 65535)
    }}
    acc
}}

fn main() {{
    handlers: [fn(int) -> int] = [{LIST}]
    mut table: [fn(int) -> int] = []
    for k in keys() {{
        table.push(handlers[k])
    }}
    print(route(table, requests()))
}}
"""

NAMES = ", ".join(f'"/h{j}": h{j}' for j in range(20))

MAP = f"""
fn route(handlers: [fn(int) -> int], keys: [int], n: int) -> int {{
    mut acc = 0
    for i in 0..n {{
        handler = handlers[keys[i & 4095]]
        acc += handler(i & 65535)
    }}
    acc
}}

fn main() {{
    by_path: {{str: fn(int) -> int}} = {{{NAMES}}}
    mut handlers: [fn(int) -> int] = []
    for j in 0..20 {{
        handlers.push(by_path["/h{{j}}"])
    }}
    print(route(handlers, keys(), requests()))
}}
"""

INTS = """
fn route(ids: [int], keys: [int], n: int) -> int {
    mut acc = 0
    for i in 0..n {
        x = i & 65535
        acc += match ids[keys[i & 4095]] {
""" + "".join(f"            {j} => h{j}(x)\n" for j in range(19)) + """\
            _ => h19(x)
        }
    }
    acc
}

fn main() {
    mut ids: [int] = []
    for j in 0..20 {
        ids.push(j)
    }
    print(route(ids, keys(), requests()))
}
"""

PROGRAMS = {
    "router_match": ("a plain `match` on the key calling\n# the 20 handlers by name. The baseline.", MATCH),
    "router_value": ("the 20 handlers in a\n# `[fn(int) -> int]`, indexed by the key.", VALUE),
    "router_table": ("each of the 4096 requests resolved\n# to its handler value first; the loop reads a `[fn(int) -> int]`.", TABLE),
    "router_map": ("the handlers looked up by path in a\n# `{str: fn(int) -> int}` into the array the loop indexes.", MAP),
    "router_ints": ("no function values: the key goes\n# through a `[int]` of handler numbers, then a plain `match`.", INTS),
}

for name, (what, body) in PROGRAMS.items():
    text = HEAD.format(what=what, handlers=handlers()) + body
    (HERE / f"{name}.fc").write_text(text)
    print(f"wrote {name}.fc")
