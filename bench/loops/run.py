#!/usr/bin/env python3
"""Loop kernels (ADR 0118): Fastc against Rust and C, under GCC and Clang.

Builds every kernel in this folder as
  - Fastc release (`fastc build`), once with CC=gcc and once with CC=clang;
  - C with `gcc -O2` and `clang -O2` (and -ffp-contract=off, Fastc's float
    contract, so float results agree bit for bit);
  - Rust with `rustc -O` (std only).
Every binary's output must equal the first build's output before any time
counts. The C versions are hand-written ports (tql2.c and givens4.c with
`restrict` parameters, as a performance-minded C programmer would write).
The binaries are then run round-robin (one run of each binary per round,
in a shuffled order) for --runs rounds, so slow phases of a noisy machine
spread over all of them, and each binary's wall times are summarised as
median, min, max and the interquartile range relative to the median.

Usage: python3 bench/loops/run.py [--runs 15] [--only sum_int,dot]
         [--fastc target/release/fastc] [--before OTHER_FASTC]
         [--env NAME=VALUE ...] [--rustc-flag FLAG ...] [--json out.json]
--cflag adds a flag to the C builds (for example -O3, Fastc's level).
--rustc-flag adds a flag to the Rust builds (for example
-Ctarget-cpu=native; pair it with --env FASTC_TARGET_CPU=x86-64-v3,
Fastc's closest setting: it has no native target).
--before adds builds by another compiler (say, the parent revision's), run
in the same rounds, so before and after see the same machine noise.
--before-env sets a variable for those builds only: `--before
target/release/fastc --before-env FASTC_NOALIAS=0` measures one switch.
--env sets an environment variable for the Fastc builds only (for example
FASTC_BOUNDS_AFFINE=0, to measure a build without that optimization).
--callgrind counts each binary's instructions once under
`valgrind --tool=callgrind` instead of timing rounds: independent of the
machine's load (ADR 0124 reports these), blind to branch mispredictions
and cache misses.
"""
import argparse
import json
import os
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
KERNELS = ["sum_int", "sum_float", "dot", "prefix", "stencil", "kmer", "mix4", "givens4", "tql2", "eigrow"]


def run(cmd, env=None):
    return subprocess.run(cmd, check=True, capture_output=True, text=True, env=env).stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=15)
    ap.add_argument("--only", default="")
    ap.add_argument("--fastc", default=os.path.join(HERE, "..", "..", "target", "release", "fastc"))
    ap.add_argument("--before", default="")
    ap.add_argument("--env", action="append", default=[])
    ap.add_argument("--before-env", action="append", default=[])
    ap.add_argument("--rustc-flag", action="append", default=[])
    ap.add_argument("--cflag", action="append", default=[])
    ap.add_argument("--json", default="")
    ap.add_argument("--no-reference", action="store_true", help="time only the Fastc builds")
    ap.add_argument("--callgrind", action="store_true", help="count instructions instead of timing")
    a = ap.parse_args()
    if a.runs < 3:
        sys.exit("--runs must be at least 3")
    kernels = [k for k in a.only.split(",") if k] or KERNELS
    for k in kernels:
        if k not in KERNELS:
            sys.exit(f"unknown kernel {k}")
    fenv = dict(os.environ)
    for kv in a.env:
        name, _, value = kv.partition("=")
        fenv[name] = value
    benv = dict(fenv)
    for kv in a.before_env:
        name, _, value = kv.partition("=")
        benv[name] = value
    out = tempfile.mkdtemp(prefix="fastc-loops-")
    bins = {}  # (kernel, variant) -> path
    try:
        for k in kernels:
            src = os.path.join(HERE, k)
            want = None
            if not a.no_reference:
                for cc in ("gcc", "clang") if os.path.exists(src + ".c") else ():
                    b = os.path.join(out, f"{k}-c-{cc}")
                    run([cc, "-O2", "-ffp-contract=off", *a.cflag, src + ".c", "-o", b, "-lm"])
                    bins[(k, f"C {cc} " + (" ".join(a.cflag) or "-O2"))] = b
                if shutil.which("rustc"):
                    b = os.path.join(out, f"{k}-rs")
                    run(["rustc", "-O", *a.rustc_flag, src + ".rs", "-o", b])
                    bins[(k, " ".join(["Rust -O", *a.rustc_flag]))] = b
            compilers = [("Fastc", a.fastc)] + ([("before", a.before)] if a.before else [])
            for label, compiler in compilers:
                for cc in ("gcc", "clang"):
                    b = os.path.join(out, f"{k}-{label}-{cc}")
                    env = dict(benv if label == "before" else fenv, CC=cc, FASTC_CACHE=os.path.join(out, f"cache-{label}-{cc}"))
                    run([compiler, "build", src + ".fc", "-o", b], env=env)
                    bins[(k, f"{label} {cc}")] = b
            for (kk, v), b in bins.items():
                if kk != k:
                    continue
                got = run([b])
                if want is None:
                    want = got
                elif got != want:
                    sys.exit(f"{k}: {v} printed {got!r}, expected {want!r}")
        if a.callgrind:
            print(f"{'kernel':<10} {'build':<14} {'instructions (M)':>17}")
            counts = {}
            for (k, v), b in bins.items():
                r = subprocess.run(["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null", b],
                                   capture_output=True, text=True, check=True)
                n = int(r.stderr.split("Collected : ")[1].split()[0])
                counts.setdefault(k, {})[v] = n
                print(f"{k:<10} {v:<14} {n / 1e6:17.1f}")
            if a.json:
                with open(a.json, "w") as f:
                    json.dump({"callgrind": True, "env": a.env, "kernels": counts}, f, indent=1)
            return
        times = {key: [] for key in bins}
        order = list(bins)
        for _ in range(a.runs):
            random.shuffle(order)
            for key in order:
                s = time.perf_counter()
                subprocess.run([bins[key]], check=True, stdout=subprocess.DEVNULL)
                times[key].append(time.perf_counter() - s)
        summary = {}
        print(f"{'kernel':<10} {'build':<14} {'median s':>9} {'min':>7} {'max':>7} {'IQR/med':>8}")
        for k in kernels:
            for (kk, v), ts in times.items():
                if kk != k:
                    continue
                q = statistics.quantiles(ts, n=4)
                med = statistics.median(ts)
                summary.setdefault(k, {})[v] = {"median": med, "min": min(ts), "max": max(ts), "iqr_rel": (q[2] - q[0]) / med, "runs": ts}
                print(f"{k:<10} {v:<14} {med:9.4f} {min(ts):7.4f} {max(ts):7.4f} {100 * (q[2] - q[0]) / med:7.1f}%")
        if a.json:
            with open(a.json, "w") as f:
                json.dump({"runs": a.runs, "env": a.env, "kernels": summary}, f, indent=1)
    finally:
        shutil.rmtree(out, ignore_errors=True)


if __name__ == "__main__":
    main()
