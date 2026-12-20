#!/usr/bin/env python3
"""ADR 0058's exit check: the compile time of a program with 200
instantiations against the same program written out by hand. See
README.md.

Writes both programs with gen.py, checks that they print the same answer,
then times --runs rounds. Each round runs, for each program in an order
rotated each round:
- `fastc check` (parse, load, check: the front end), best of 5 calls;
- `fastc explain-c` (the front end, generic copies, lowering and the C
  emitter, no C compiler), best of 5 calls;
- `fastc build` with an empty cache, once per C compiler (CC=gcc,
  CC=clang; the release profile), which is what a user waits for.
Each round gives the generic program's time over the hand-written one's
in the same round, in wall time.

Verdict per measure, against the bound of 1.5x fixed before measuring
(ADR 0119): met when the 95th percentile of the round ratios is at most
1.5, missed when the 5th is above it, inconclusive otherwise.

Writes results.md and samples.json to --out-dir.

Usage: python3 bench/generics/run.py [--runs 10] [--n 200] [--cc gcc,clang]
       [--fastc PATH] [--out-dir DIR]
"""
import argparse
import json
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
LIMIT = 1.5
PROGRAMS = ("generic", "by_hand")


def sh(*cmd, cwd=None, env=None):
    done = subprocess.run([str(c) for c in cmd], cwd=cwd, env=env, capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"{' '.join(map(str, cmd))} failed:\n{done.stdout}{done.stderr}")
    return done.stdout.strip()


def timed(cmd, env=None):
    start = time.perf_counter_ns()
    done = subprocess.run([str(c) for c in cmd], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    elapsed = (time.perf_counter_ns() - start) / 1e9
    if done.returncode != 0:
        raise SystemExit(f"{' '.join(map(str, cmd))} failed:\n{done.stderr}")
    return elapsed


def pct(xs, p):
    xs = sorted(xs)
    k = (len(xs) - 1) * p
    lo = int(k)
    hi = min(lo + 1, len(xs) - 1)
    return xs[lo] + (xs[hi] - xs[lo]) * (k - lo)


def verdict(ratios):
    if pct(ratios, 0.95) <= LIMIT:
        return "met"
    if pct(ratios, 0.05) > LIMIT:
        return "missed"
    return "inconclusive"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--n", type=int, default=200)
    ap.add_argument("--cc", default="gcc,clang")
    ap.add_argument("--fastc", help="a fastc compiler to use instead of building this checkout's")
    ap.add_argument("--out-dir", default=str(HERE))
    args = ap.parse_args()
    ccs = args.cc.split(",")
    fastc = args.fastc
    if fastc is None:
        sh("cargo", "build", "-q", "--release", "-p", "fastc", cwd=ROOT)
        fastc = ROOT / "target/release/fastc"
    measures = ["check", "explain-c"] + [f"build {cc}" for cc in ccs]
    samples = {m: {p: [] for p in PROGRAMS} for m in measures}
    sizes = {}
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        sh("python3", HERE / "gen.py", out, args.n)
        answers = {p: sh(fastc, "run", out / f"{p}.fc") for p in PROGRAMS}
        if len(set(answers.values())) != 1:
            raise SystemExit(f"answers differ: {answers}")
        for p in PROGRAMS:
            src = out / f"{p}.fc"
            c = sh(fastc, "explain-c", src)
            sizes[p] = {"source_bytes": src.stat().st_size, "c_bytes": len(c.encode())}
        for r in range(args.runs):
            order = list(PROGRAMS) if r % 2 == 0 else list(reversed(PROGRAMS))
            for p in order:
                src = out / f"{p}.fc"
                samples["check"][p].append(min(timed([fastc, "check", src]) for _ in range(5)))
                samples["explain-c"][p].append(min(timed([fastc, "explain-c", src]) for _ in range(5)))
                for cc in ccs:
                    cache = out / f"cache-{p}-{cc}-{r}"
                    env = dict(os.environ, CC=cc, FASTC_CACHE=str(cache))
                    samples[f"build {cc}"][p].append(timed([fastc, "build", src, "-o", out / f"{p}.{cc}"], env=env))
                    shutil.rmtree(cache, ignore_errors=True)
            print(f"round {r + 1}/{args.runs} done", flush=True)
        versions = {cc: sh(cc, "--version").splitlines()[0] for cc in ccs}
        versions["fastc"] = sh(fastc, "--version")
    res = {"runs": args.runs, "n": args.n, "answer": answers["generic"], "sizes": sizes,
           "samples": samples, "versions": versions, "load": os.getloadavg()[0]}
    try:
        res["revision"] = sh("git", "rev-parse", "--short", "HEAD", cwd=ROOT)
        res["dirty"] = bool(sh("git", "status", "--porcelain", "--", "crates", "runtime", "std", cwd=ROOT))
    except SystemExit:
        res["revision"], res["dirty"] = "unknown", False
    res["machine"] = machine()
    res["generated"] = f"{datetime.now(timezone.utc):%Y-%m-%d %H:%M} UTC"
    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "samples.json").write_text(json.dumps(res, indent=1) + "\n")
    (out_dir / "results.md").write_text(report(res))
    print(report(res))


def machine():
    info = {"system": f"{platform.system()} {platform.release()}", "cpus": os.cpu_count()}
    try:
        for line in sh("lscpu").splitlines():
            key, _, value = line.partition(":")
            if key.strip() in ("Model name", "Hypervisor vendor"):
                info[key.strip()] = value.strip()
    except (SystemExit, FileNotFoundError):
        pass
    return info


def report(res):
    m = res["machine"]
    lines = [
        "# Generic code against code written out by hand (ADR 0058's exit check)",
        "",
        f"Generated {res['generated']} by `python3 bench/generics/run.py --runs {res['runs']} --n {res['n']}`"
        f" at revision {res['revision']}{' (with uncommitted compiler changes)' if res['dirty'] else ''}.",
        f"Machine: {m.get('Model name', '?')}, {m['cpus']} CPUs, {m['system']}"
        + (f", {m['Hypervisor vendor']} guest" if "Hypervisor vendor" in m else "")
        + f". One-minute load average at the end: {res['load']:.1f}.",
        "",
        f"{res['n']} types, each one instantiation of `Box[T]`, `boxed`, `count_of` and `total`"
        f" ({4 * res['n']} copies); both programs print {res['answer']}.",
        "",
        "| Program | Source bytes | Generated C bytes |",
        "|---|---|---|",
    ]
    for p, s in res["sizes"].items():
        lines.append(f"| {p} | {s['source_bytes']} | {s['c_bytes']} |")
    lines += [
        "",
        "Wall seconds (median); ratio: generic over by hand in the same round (median, 5th–95th",
        f"percentile). Verdict against {LIMIT}×: met when the 95th percentile is at most {LIMIT},",
        "missed when the 5th is above it, otherwise inconclusive.",
        "",
        "| Measure | Generic s | By hand s | Ratio | Verdict |",
        "|---|---|---|---|---|",
    ]
    for measure, by in res["samples"].items():
        g, h = by["generic"], by["by_hand"]
        r = [a / b for a, b in zip(g, h)]
        lines.append(f"| {measure} | {statistics.median(g):.3f} | {statistics.median(h):.3f} | "
                     f"{statistics.median(r):.3f} ({pct(r, 0.05):.3f}–{pct(r, 0.95):.3f}) | {verdict(r)} |")
    lines += ["", "Versions:", ""] + [f"- {k}: {v}" for k, v in res["versions"].items()]
    lines += ["", "Raw samples: `samples.json` beside this file.", ""]
    return "\n".join(lines)


if __name__ == "__main__":
    main()
