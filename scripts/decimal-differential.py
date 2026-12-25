#!/usr/bin/env python3
"""Checks `decimal[P, S]` (ADR 0086) against Python's `decimal`.

Writes Fastc programs whose operations cover each type at its limits (0, one
unit, all nines, ties, random digits), runs each in a debug and in an
optimized build, and compares every printed result with the one Python computes at 200 digits:
literals, + - *, comparisons, sums, `.round` and `.div` in every mode,
`.fit`, `.to_decimal`, `.to_float` and `.abs`.

usage: scripts/decimal-differential.py [--fastc target/release/fastc]
                                       [--seed 1] [--programs 8] [--cases 60]
"""
import argparse, concurrent.futures, contextvars, os, random, subprocess, sys, tempfile
from decimal import Decimal as D, localcontext, ROUND_HALF_EVEN, ROUND_HALF_UP, ROUND_HALF_DOWN, ROUND_UP, ROUND_DOWN, ROUND_CEILING, ROUND_FLOOR

MODES = {"HalfEven": ROUND_HALF_EVEN, "HalfUp": ROUND_HALF_UP, "HalfDown": ROUND_HALF_DOWN, "Up": ROUND_UP,
         "Down": ROUND_DOWN, "Ceiling": ROUND_CEILING, "Floor": ROUND_FLOOR}
MAX = 38


def text(units, scale):
    s = str(abs(units)).rjust(scale + 1, "0")
    return ("-" if units < 0 else "") + (s[:-scale] + "." + s[-scale:] if scale else s)


def shown(v, scale):
    """v, exact at `scale`, as Fastc prints it."""
    u = v.scaleb(scale)
    assert u == u.to_integral_value(), (v, scale)
    return text(int(u), scale)


def value(r, p):
    top = 10 ** p - 1
    pick = r.randrange(8)
    u = (0 if pick == 0 else 1 if pick == 1 else top if pick == 2 else top // 2 + 1 if pick == 3
         else 5 * 10 ** r.randrange(p) if pick == 4 else r.randrange(10 ** r.randrange(1, p + 1)))
    return -u if r.random() < 0.5 else u


def a_type(r, most=MAX):
    p = r.choice([r.randrange(1, most + 1), min(18, most), min(19, most), most])
    return p, r.choice([0, p, r.randrange(p + 1)])


def program(r, cases):
    lines, want = [], []

    def out(expr, expected):
        lines.append(f"    print({expr})")
        want.append(expected)

    def var(n, p, s, u):
        # Through a function, so that nothing is folded when compiling.
        lines.append(f"    {n} = \"{text(u, s)}\".to_decimal({p}, {s}) catch panic(\"{n}\")")
        return D(u).scaleb(-s)

    for i in range(cases):
        (pa, sa), (pb, sb) = a_type(r), a_type(r)
        if r.random() < 0.5:  # narrow types, so that products and quotients compile
            (pa, sa), (pb, sb) = a_type(r, 19), a_type(r, 19)
        a, b = f"a{i}", f"b{i}"
        ua, ub = value(r, pa), value(r, pb)
        if r.random() < 0.2:
            ub, pb, sb = ua, pa, sa
        x, y = var(a, pa, sa, ua), var(b, pb, sb, ub)
        out(a, text(ua, sa))
        out(b, text(ub, sb))
        out(f"-{a}", shown(-x, sa))
        out(f"{a}.abs()", shown(abs(x), sa))
        out(f"{a}.to_float() == {text(ua, sa) if sa else text(ua, sa) + '.0'}", "true")
        lit = text(ua, sa) + "d"
        out(f"{lit} == {a}", "true")
        s = max(sa, sb)
        whole = max(pa - sa, pb - sb)
        if whole + s <= MAX:
            out(f"{a} < {b}", str(x < y).lower())
            out(f"{a} == {b}", str(x == y).lower())
        if whole + s + 1 <= MAX:
            out(f"{a} + {b}", shown(x + y, s))
            out(f"{a} - {b}", shown(x - y, s))
        if pa + pb <= MAX:
            out(f"{a} * {b}", shown(x * y, sa + sb))
        for mode in MODES:
            if sa and pa - sa + 1 <= MAX:
                to = r.randrange(sa)
                if pa - sa + 1 + to <= MAX:
                    out(f"{a}.round(scale: {to}, mode: {mode})", shown(x.quantize(D(1).scaleb(-to), MODES[mode]), to))
            room = MAX - (pa - sa + sb + 1)
            if room >= 0:
                to = r.choice([0, room, r.randrange(room + 1)])
                q = None if y == 0 else x / y
                if q is not None:
                    # Exactly, by integers: 200 digits could hide a tie.
                    n, d = ua * 10 ** (to + sb), ub * 10 ** sa
                    neg, (k, rest) = (n < 0) != (d < 0), divmod(abs(n), abs(d))
                    twice = 2 * rest - abs(d)
                    up = rest and {"HalfEven": twice > 0 or twice == 0 and k % 2 == 1, "HalfUp": twice >= 0, "HalfDown": twice > 0,
                                   "Up": True, "Down": False, "Ceiling": not neg, "Floor": neg}[mode]
                    k += 1 if up else 0
                    expected = text(-k if neg else k, to)
                    out(f"{a}.div({b}, scale: {to}, mode: {mode})", expected)
                    out(f"{a}.checked_div({b}, scale: {to}, mode: {mode})", expected)
                else:
                    out(f"{a}.checked_div({b}, scale: {to}, mode: {mode})", "none")
        p, s = a_type(r)
        fits = x.scaleb(s) == x.scaleb(s).to_integral_value() and abs(x.scaleb(s)) < 10 ** p
        got = shown(x, s) if fits else "none"
        out(f"{a}.checked_fit({p}, {s})", got)
        out(f"\"{text(ua, sa)}\".to_decimal({p}, {s})", got)
        xs = [value(r, pa) for _ in range(r.randrange(1, 9))]
        if r.random() < 0.3:
            xs = [10 ** pa - 1] * 3 + [1 - 10 ** pa] * 3 + xs[:1]
        p = min(pa + 19, MAX)
        if abs(sum(xs)) < 10 ** p:
            r.shuffle(xs)
            lines.append(f"    xs{i}: [decimal[{pa}, {sa}]] = [{', '.join(text(u, sa) + 'd' for u in xs)}]")
            out(f"xs{i}.sum()", text(sum(xs), sa))
    return "fn main() {\n" + "\n".join(lines) + "\n}\n", want


def run(args, seed, folder):
    src, want = program(random.Random(seed), args.cases)
    path = os.path.join(folder, f"d{seed}.fc")
    with open(path, "w") as f:
        f.write(src)
    prints = [l.strip() for l in src.splitlines() if l.startswith("    print(")]
    # A debug build (sanitizers) and an optimized one: the same results.
    for mode in (["--debug"], []):
        done = subprocess.run([args.fastc, "run", *mode, path], capture_output=True, text=True, timeout=600)
        got = done.stdout.splitlines()
        how = f"seed {seed} {' '.join(mode) or 'optimized'}"
        for line, g, w in zip(prints, got, want):
            if g != w:
                return 0, f"{how}: {line} gave {g}, not {w}"
        if done.returncode or len(got) != len(want):
            return 0, f"{how}: exit {done.returncode}, {len(got)} of {len(want)} lines\n{done.stderr[:2000]}"
    return len(want), None


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--fastc", default="target/release/fastc")
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--programs", type=int, default=8)
    p.add_argument("--cases", type=int, default=60)
    args = p.parse_args()
    args.fastc = os.path.abspath(args.fastc)
    with localcontext() as c, tempfile.TemporaryDirectory() as folder:
        c.prec = 200
        seeds = range(args.seed, args.seed + args.programs)
        with concurrent.futures.ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
            jobs = [pool.submit(contextvars.copy_context().run, run, args, s, folder) for s in seeds]
            results = [j.result() for j in jobs]
    bad = [why for _, why in results if why]
    print("\n".join(bad) or f"ok: {sum(n for n, _ in results)} results equal Python's decimal")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
