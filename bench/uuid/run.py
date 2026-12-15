#!/usr/bin/env python3
"""std.uuid against Rust's `uuid`, Go's google/uuid and C's libuuid: see
README.md.

Builds the four programs, checks that v5 (the one deterministic mode)
prints the same checksum in all of them, then measures each mode: --runs
pairs of runs at N and 2N operations, interleaved, each pair giving
(t(2N) - t(N)) / N, so process start-up and the 1024 inputs made before the
loop cancel out. Reports the median and the interquartile range in
nanoseconds per operation. Then v7 under --workers processes at once, each
making N: UUIDs per second across them all (median of --runs).

Usage: python3 bench/uuid/run.py [--runs 30] [--workers 4] [--out FILE]
"""
import argparse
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

# Operations per run (the 2N run does twice as many). libuuid's v1 and v4
# make a system call each, so they get fewer.
N = {"v4": 2_000_000, "v7": 2_000_000, "v1": 2_000_000, "v6": 2_000_000, "v5": 1_000_000,
     "format": 2_000_000, "format_buf": 2_000_000, "parse": 2_000_000}
SLOW = {("libuuid", "v4"): 200_000, ("libuuid", "v1"): 200_000}

MODES = {
    "fastc": ["v4", "v7", "v1", "v6", "v5", "format", "parse"],
    "rust": ["v4", "v7", "v1", "v6", "v5", "format", "format_buf", "parse"],
    "go": ["v4", "v7", "v1", "v6", "v5", "format", "parse"],
    "libuuid": ["v4", "v1", "v5", "format", "parse"],
}


def sh(*cmd, cwd=None, env=None):
    done = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"{' '.join(map(str, cmd))} failed:\n{done.stdout}{done.stderr}")
    return done.stdout.strip()


def build(out, fastc=None):
    if fastc is None:
        sh("cargo", "build", "-q", "--release", "-p", "fastc", cwd=ROOT)
        fastc = ROOT / "target/release/fastc"
    env = dict(os.environ, FASTC_CACHE=str(out / "cache"))
    sh(str(fastc), "build", str(HERE / "uuid.fc"), "-o", str(out / "fastc"), env=env)
    sh("cargo", "build", "-q", "--release", cwd=HERE / "rust")
    shutil.copy(HERE / "rust/target/release/uuid-bench", out / "rust")
    sh("go", "build", "-o", str(out / "go"), ".", cwd=HERE / "go")
    sh("cc", "-O2", "-o", str(out / "libuuid"), str(HERE / "libuuid.c"), "-luuid")
    return {
        "fastc": sh(str(fastc), "--version") + " (C by " + sh("cc", "--version").splitlines()[0] + ", -O3)",
        "rust": "uuid 1.26.1, " + sh("rustc", "--version") + " (opt-level 3, LTO, one codegen unit)",
        "go": "google/uuid v1.6.0, " + sh("go", "version"),
        "libuuid": "libuuid " + sh("dpkg-query", "-W", "-f=${Version}", "uuid-dev") + ", " + sh("cc", "--version").splitlines()[0] + " -O2",
    }


def timed(program, mode, n):
    start = time.perf_counter_ns()
    done = subprocess.run([str(program), mode, str(n)], capture_output=True, text=True)
    elapsed = time.perf_counter_ns() - start
    if done.returncode != 0:
        raise SystemExit(f"{program} {mode} failed: {done.stderr}")
    return elapsed, done.stdout.strip()


def per_op(program, mode, n, runs):
    """Median and quartiles of (t(2N) - t(N)) / N, in nanoseconds."""
    timed(program, mode, n)  # warm the page cache and the CPU
    samples = []
    for _ in range(runs):
        one, _ = timed(program, mode, n)
        two, _ = timed(program, mode, 2 * n)
        samples.append((two - one) / n)
    q = statistics.quantiles(samples, n=4)
    return statistics.median(samples), q[0], q[2]


def workers(program, n, k, runs):
    """UUIDs per second with `k` processes making `n` v7 each at once."""
    rates = []
    for _ in range(runs):
        start = time.perf_counter_ns()
        procs = [subprocess.Popen([str(program), "v7", str(n)], stdout=subprocess.DEVNULL) for _ in range(k)]
        if any(p.wait() != 0 for p in procs):
            raise SystemExit(f"{program} v7 failed under workers")
        rates.append(k * n / ((time.perf_counter_ns() - start) / 1e9))
    return statistics.median(rates)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=30)
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--out", default=str(HERE / "results.md"))
    ap.add_argument("--fastc", help="a fastc compiler to use instead of building this checkout's")
    ap.add_argument("--only", help="measure only this program (fastc, rust, go or libuuid)")
    args = ap.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        versions = build(out, args.fastc)
        sums = {name: timed(out / name, "v5", 1000)[1] for name in MODES}
        if len(set(sums.values())) != 1:
            raise SystemExit(f"v5 checksums differ: {sums}")
        rows = {}
        for name, modes in MODES.items():
            if args.only and name != args.only:
                continue
            for mode in modes:
                n = SLOW.get((name, mode), N[mode])
                rows[(name, mode)] = per_op(out / name, mode, n, args.runs)
                print(f"{name:8} {mode:10} {rows[(name, mode)][0]:8.1f} ns", flush=True)
        if args.only:
            return
        rates = {name: workers(out / name, 2_000_000, args.workers, args.runs) for name in ("fastc", "rust", "go")}
        single = {name: 1e9 / rows[(name, "v7")][0] for name in rates}
    write(args, versions, rows, rates, single)


def write(args, versions, rows, rates, single):
    cpu = next((l.split(":", 1)[1].strip() for l in Path("/proc/cpuinfo").read_text().splitlines() if l.startswith("model name")), platform.processor())
    lines = [
        "# std.uuid benchmark results",
        "",
        f"Generated {datetime.now(timezone.utc):%Y-%m-%d %H:%M} UTC by `python3 bench/uuid/run.py --runs {args.runs} --workers {args.workers}`.",
        f"Machine: {cpu}, {os.cpu_count()} CPUs, {platform.system()} {platform.release()}.",
        "",
        "Nanoseconds per operation: the median of the runs' (t(2N) − t(N)) / N, with the",
        "interquartile range. Lower is better. A dash is a mode the library doesn't have.",
        "",
        "| Operation | Fastc std.uuid | Rust uuid | Go google/uuid | C libuuid |",
        "|---|---|---|---|---|",
    ]
    labels = {"v4": "v4", "v7": "v7", "v1": "v1", "v6": "v6", "v5": "v5 (36-byte name)",
              "format": "format to a new string", "format_buf": "format into a buffer", "parse": "parse canonical text"}
    for mode, label in labels.items():
        cells = []
        for name in ("fastc", "rust", "go", "libuuid"):
            r = rows.get((name, mode))
            # libuuid only formats into a buffer the caller gives.
            if name == "libuuid" and mode.startswith("format"):
                r = rows.get((name, "format")) if mode == "format_buf" else None
            cells.append("–" if r is None else f"{r[0]:.1f} ({r[1]:.1f}–{r[2]:.1f})")
        lines.append(f"| {label} | " + " | ".join(cells) + " |")
    lines += [
        "",
        f"v7 with {args.workers} processes at once, each making 2,000,000 (median UUIDs per second, all processes together):",
        "",
        "| | Fastc | Rust | Go |",
        "|---|---|---|---|",
        "| one process | " + " | ".join(f"{single[n] / 1e6:.1f} M/s" for n in ("fastc", "rust", "go")) + " |",
        f"| {args.workers} processes | " + " | ".join(f"{rates[n] / 1e6:.1f} M/s" for n in ("fastc", "rust", "go")) + " |",
        "",
        "Versions:",
        "",
    ] + [f"- {name}: {v}" for name, v in versions.items()] + [""]
    Path(args.out).write_text("\n".join(lines))
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
