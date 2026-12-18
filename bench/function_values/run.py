#!/usr/bin/env python3
"""ADR 0008's exit check: function values against direct calls. See README.md.

Builds every program with each C compiler (CC=gcc, CC=clang, through
`fastc build`, the release profile), checks that the programs of a group
print the same answer, then times them: --runs rounds, each running every
program of the group once in turn, pinned to one CPU with taskset when it
is available. Each round gives each candidate a ratio to the baseline run
in the same round, so slow drift of the machine affects both sides.

Verdict per candidate, compiler and measure (wall time and CPU time),
against ADR 0008's 1.2x:
- met: the 95th percentile of the round ratios is at most 1.20;
- missed: the 5th percentile is above 1.20;
- inconclusive: anything else (the distribution straddles 1.20).

Writes results.md and the raw samples (samples.json) to --out-dir.

Usage: python3 bench/function_values/run.py [--runs 20] [--cc gcc,clang]
       [--fastc PATH] [--out-dir DIR] [--cpu N] [--only kernel|router]
"""
import argparse
import json
import os
import platform
import resource
import shutil
import statistics
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
LIMIT = 1.20

# (group, baseline, candidates)
GROUPS = [
    ("kernel", "kernel_direct", ["kernel_value"]),
    ("router", "router_match", ["router_value", "router_table", "router_map", "router_ints"]),
]


def sh(*cmd, cwd=None, env=None):
    done = subprocess.run([str(c) for c in cmd], cwd=cwd, env=env, capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"{' '.join(map(str, cmd))} failed:\n{done.stdout}{done.stderr}")
    return done.stdout.strip()


def build(out, fastc, ccs, groups):
    for cc in ccs:
        env = dict(os.environ, CC=cc, FASTC_CACHE=str(out / f"cache-{cc}"))
        for _, base, cands in groups:
            for name in [base] + cands:
                sh(fastc, "build", HERE / f"{name}.fc", "-o", out / f"{name}.{cc}", env=env)


def answer(program, n=None):
    args = [str(program)] + ([str(n)] if n is not None else [])
    return sh(*args)


def perf_works():
    if not shutil.which("perf"):
        return False
    done = subprocess.run(["perf", "stat", "-x,", "-e", "cycles,instructions", "true"],
                          capture_output=True, text=True)
    return done.returncode == 0 and "<not supported>" not in done.stderr


def one_run(program, pin, perf):
    cmd = [str(program)]
    if perf:
        cmd = ["perf", "stat", "-x,", "-e", "cycles,instructions", "--"] + cmd
    if pin is not None:
        cmd = ["taskset", "-c", str(pin)] + cmd
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    start = time.perf_counter_ns()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    stdout, stderr = proc.communicate()
    elapsed = (time.perf_counter_ns() - start) / 1e9
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    if proc.returncode != 0:
        raise SystemExit(f"{program} failed: {stderr}")
    # CPU seconds (user + system) of the run alone: the growth of the
    # children's total, as each run is reaped before the next starts.
    cpu = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
    sample = {"wall": elapsed, "cpu": cpu, "load": os.getloadavg()[0], "out": stdout.strip()}
    if perf:
        for line in stderr.splitlines():
            f = line.split(",")
            if len(f) > 2 and f[2] in ("cycles", "instructions") and f[0].isdigit():
                sample[f[2]] = int(f[0])
    return sample


def pct(xs, p):
    xs = sorted(xs)
    k = (len(xs) - 1) * p
    lo = int(k)
    hi = min(lo + 1, len(xs) - 1)
    return xs[lo] + (xs[hi] - xs[lo]) * (k - lo)


METRICS = ("wall", "cpu")


def paired(cand, base, metric):
    """Each round's candidate over the baseline of the same round."""
    return [c[metric] / b[metric] for c, b in zip(cand, base)]


def verdict(ratios):
    if pct(ratios, 0.95) <= LIMIT:
        return "met"
    if pct(ratios, 0.05) > LIMIT:
        return "missed"
    return "inconclusive"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=20)
    ap.add_argument("--cc", default="gcc,clang")
    ap.add_argument("--fastc", help="a fastc compiler to use instead of building this checkout's")
    ap.add_argument("--out-dir", default=str(HERE))
    ap.add_argument("--cpu", type=int, default=None, help="CPU to pin to (default: the last one)")
    ap.add_argument("--only", choices=["kernel", "router"])
    args = ap.parse_args()
    ccs = args.cc.split(",")
    groups = [g for g in GROUPS if args.only in (None, g[0])]
    fastc = args.fastc
    if fastc is None:
        sh("cargo", "build", "-q", "--release", "-p", "fastc", cwd=ROOT)
        fastc = ROOT / "target/release/fastc"
    pin = None
    if shutil.which("taskset"):
        pin = args.cpu if args.cpu is not None else os.cpu_count() - 1
    perf = perf_works()
    results = {"runs": args.runs, "pin": pin, "perf": perf, "groups": {}}
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        build(out, fastc, ccs, groups)
        # Same answers, at a small count and at the timed one, before timing.
        for _, base, cands in groups:
            for n in (1000, 12345, None):
                got = {f"{p}.{cc}": answer(out / f"{p}.{cc}", n) for p in [base] + cands for cc in ccs}
                if len(set(got.values())) != 1:
                    raise SystemExit(f"answers differ at n={n}: {got}")
        for group, base, cands in groups:
            for cc in ccs:
                progs = [base] + cands
                for p in progs:  # warm the page cache
                    one_run(out / f"{p}.{cc}", pin, False)
                samples = {p: [] for p in progs}
                for r in range(args.runs):
                    # Rotate the order each round, so no program always runs first.
                    order = progs[r % len(progs):] + progs[:r % len(progs)]
                    for p in order:
                        samples[p].append(one_run(out / f"{p}.{cc}", pin, perf))
                results["groups"][f"{group}.{cc}"] = {"baseline": base, "samples": samples}
                line = [f"{group:6} {cc:5}"]
                for p in cands:
                    for metric in METRICS:
                        ratios = paired(samples[p], samples[base], metric)
                        line.append(f"{p} {metric} {statistics.median(ratios):.3f}x ({verdict(ratios)})")
                print("  ".join(line), flush=True)
        versions = {cc: sh(cc, "--version").splitlines()[0] for cc in ccs}
        versions["fastc"] = sh(fastc, "--version")
    results["versions"] = versions
    try:
        results["revision"] = sh("git", "rev-parse", "--short", "HEAD", cwd=ROOT)
        results["dirty"] = bool(sh("git", "status", "--porcelain", "--", "crates", "runtime", "std", cwd=ROOT))
    except SystemExit:
        results["revision"], results["dirty"] = "unknown", False
    results["machine"] = machine()
    results["generated"] = f"{datetime.now(timezone.utc):%Y-%m-%d %H:%M} UTC"
    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "samples.json").write_text(json.dumps(results, indent=1) + "\n")
    (out_dir / "results.md").write_text(report(results, args))
    print(f"wrote {out_dir / 'results.md'} and samples.json")


def machine():
    info = {"system": f"{platform.system()} {platform.release()}", "cpus": os.cpu_count()}
    try:
        lscpu = sh("lscpu")
        for line in lscpu.splitlines():
            key, _, value = line.partition(":")
            if key.strip() in ("Model name", "Hypervisor vendor", "L2 cache", "L3 cache"):
                info[key.strip()] = value.strip()
    except (SystemExit, FileNotFoundError):
        pass
    return info


def report(res, args):
    m = res["machine"]
    loads = [s["load"] for g in res["groups"].values() for ss in g["samples"].values() for s in ss]
    lines = [
        "# Function values against direct calls (ADR 0008's exit check)",
        "",
        f"Generated {res['generated']} by `python3 bench/function_values/run.py --runs {res['runs']}`"
        f" at revision {res['revision']}{' (with uncommitted compiler changes)' if res['dirty'] else ''}.",
        f"Machine: {m.get('Model name', '?')}, {m['cpus']} CPUs, {m['system']}"
        + (f", {m['Hypervisor vendor']} guest" if "Hypervisor vendor" in m else "") + ".",
        "Pinned to CPU " + (str(res["pin"]) if res["pin"] is not None else "none (no taskset)")
        + "; " + ("perf counters recorded." if res["perf"] else "perf counters not available here.")
        + f" One-minute load average during the runs: median {statistics.median(loads):.1f}, max {max(loads):.1f}.",
        "",
        "Seconds per run (median, 95th percentile), as wall time and as CPU time (user +",
        "system). Ratio: candidate over the baseline run in the same round (median, 5th–95th",
        "percentile). Verdict against 1.20×: met when the 95th percentile is at most 1.20,",
        "missed when the 5th is above it, otherwise inconclusive. On a machine shared with",
        "other work, CPU time is the steadier measure; wall time is the one on a quiet machine.",
        "",
        "| Group | CC | Program | Wall median s | Wall p95 s | Wall ratio | Verdict | CPU median s | CPU p95 s | CPU ratio | Verdict |",
        "|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for key, g in res["groups"].items():
        group, cc = key.split(".")
        base = g["baseline"]
        for p, ss in g["samples"].items():
            cells = [group, cc, p + (" (baseline)" if p == base else "")]
            for metric in METRICS:
                xs = [s[metric] for s in ss]
                cells += [f"{statistics.median(xs):.3f}", f"{pct(xs, 0.95):.3f}"]
                if p == base:
                    cells += ["1", ""]
                else:
                    r = paired(ss, g["samples"][base], metric)
                    cells += [f"{statistics.median(r):.3f} ({pct(r, 0.05):.3f}–{pct(r, 0.95):.3f})", verdict(r)]
            lines.append("| " + " | ".join(cells) + " |")
    if res["perf"]:
        lines += ["", "| Group | CC | Program | Median cycles | Median instructions |", "|---|---|---|---|---|"]
        for key, g in res["groups"].items():
            group, cc = key.split(".")
            for p, ss in g["samples"].items():
                cyc = statistics.median(s.get("cycles", 0) for s in ss)
                ins = statistics.median(s.get("instructions", 0) for s in ss)
                lines.append(f"| {group} | {cc} | {p} | {cyc:.4g} | {ins:.4g} |")
    lines += ["", "Versions:", ""] + [f"- {k}: {v}" for k, v in res["versions"].items()]
    lines += ["", "Raw samples: `samples.json` beside this file.", ""]
    return "\n".join(lines)


if __name__ == "__main__":
    main()
