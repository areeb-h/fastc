#!/usr/bin/env python3
"""bench/par: ADR 0117's K3 (sums) and K4 (maps), Fastc's std.par against
OpenMP C and plain pthreads C. See README.md for the method.

    python3 bench/par/run.py [--n 10000000] [--samples 15] [--threads 1,2,4]

Every program prints its results on stdout; they must agree (as floats,
bit for bit) before any time counts. Each kernel's wall time comes from the
program's own monotonic clock around the kernel alone; CPU time is the
whole process's user + system time. Runs are interleaved (one sample of
every program, then the next), after one warm-up round.
"""
import argparse
import os
import random
import resource
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
KERNELS = {"k3_sum": ["sum", "squares"], "k4_map": ["poly", "square"]}
VARIANTS = ["fastc", "omp", "pthreads"]
C_FLAGS = ["-O3", "-ffp-contract=off"]


def build(out, fastc, cc):
    bins = {}
    for k in KERNELS:
        exe = os.path.join(out, k)
        subprocess.run([fastc, "build", os.path.join(HERE, k + ".fc"), "-o", exe], check=True)
        bins[(k, "fastc")] = exe
        for v, flag in (("omp", "-fopenmp"), ("pthreads", "-pthread")):
            exe = os.path.join(out, f"{k}_{v}")
            subprocess.run([cc, *C_FLAGS, flag, os.path.join(HERE, f"{k}_{v}.c"), "-o", exe], check=True)
            bins[(k, v)] = exe
    control = os.path.join(out, "control")
    src = os.path.join(out, "control.c")
    with open(src, "w") as f:
        f.write("#include <stdio.h>\nint main(void){volatile double s=0;"
                "for(long i=0;i<200000000;i++)s+=1.0/(double)(i+1);printf(\"%g\\n\",s);return 0;}\n")
    subprocess.run([cc, *C_FLAGS, src, "-o", control], check=True)
    return bins, control


def env_for(variant, threads):
    e = dict(os.environ)
    for name in ("FASTC_THREADS", "OMP_NUM_THREADS", "THREADS", "FASTC_PAR_CUTOFF"):
        e.pop(name, None)
    e[{"fastc": "FASTC_THREADS", "omp": "OMP_NUM_THREADS", "pthreads": "THREADS"}[variant]] = str(threads)
    if variant == "omp":
        e["OMP_PROC_BIND"] = "false"
        e["OMP_WAIT_POLICY"] = "passive"
    return e


def run(exe, n, env):
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    p = subprocess.run([exe, str(n)], env=env, capture_output=True, text=True, check=True)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
    times = {}
    for line in p.stderr.splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[0] == "time":
            times[parts[1]] = float(parts[2])
    values = [float(x) for x in p.stdout.split()]
    return values, times, cpu


def pressure():
    try:
        with open("/proc/pressure/cpu") as f:
            return f.readline().split()[1]
    except OSError:
        return "unavailable"


def control_ms(control):
    t = time.monotonic()
    subprocess.run([control], capture_output=True, check=True)
    return (time.monotonic() - t) * 1000


def interval(xs, rng):
    """95% bootstrap interval of the median."""
    meds = sorted(statistics.median(rng.choices(xs, k=len(xs))) for _ in range(2000))
    return meds[49], meds[1949]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=10_000_000)
    ap.add_argument("--samples", type=int, default=15)
    ap.add_argument("--threads", default=f"1,2,4,{os.cpu_count()}")
    ap.add_argument("--fastc", default=os.environ.get("FASTC", os.path.join(ROOT, "target/release/fastc")))
    ap.add_argument("--cc", default=os.environ.get("CC", "cc"))
    a = ap.parse_args()
    threads = sorted({int(t) for t in a.threads.split(",")})
    if not (1 <= a.samples <= 1000) or a.n < 0 or any(not 1 <= t <= 1024 for t in threads):
        sys.exit("bad arguments")
    out = tempfile.mkdtemp(prefix="bench-par-")
    try:
        bins, control = build(out, a.fastc, a.cc)
        cpus = os.cpu_count()
        print(f"# n={a.n} samples={a.samples} threads={threads} cpus={cpus} affinity={len(os.sched_getaffinity(0))}")
        print(f"# cc={a.cc} {' '.join(C_FLAGS)}; {subprocess.run([a.cc, '--version'], capture_output=True, text=True).stdout.splitlines()[0]}")
        print(f"# fastc={a.fastc}; {subprocess.run([a.fastc, '--version'], capture_output=True, text=True).stdout.strip()}")
        load0, psi0, ctl0 = os.getloadavg()[0], pressure(), control_ms(control)
        samples = {}
        reference = {}
        for rnd in range(a.samples + 1):
            for t in threads:
                order = [(k, v) for k in KERNELS for v in VARIANTS]
                random.Random(rnd * 1000 + t).shuffle(order)
                for k, v in order:
                    values, times, cpu = run(bins[(k, v)], a.n, env_for(v, t))
                    ref = reference.setdefault(k, values)
                    if values != ref:
                        sys.exit(f"{k} {v} at {t} threads printed {values}, expected {ref}")
                    if rnd == 0:
                        continue  # warm-up
                    for name in KERNELS[k]:
                        samples.setdefault((k, name, v, t), []).append(times[name])
                    samples.setdefault((k, "cpu", v, t), []).append(cpu * 1000)
        load1, psi1, ctl1 = os.getloadavg()[0], pressure(), control_ms(control)
        rng = random.Random(1)
        print(f"# load1 {load0:.2f} -> {load1:.2f}; cpu pressure avg10 {psi0} -> {psi1}; "
              f"control {ctl0:.0f} ms -> {ctl1:.0f} ms")
        print(f"{'kernel':<16}{'threads':>8}{'fastc ms':>24}{'omp ms':>24}{'pthreads ms':>24}{'fastc/omp':>11}{'speedup':>9}")
        for k, names in KERNELS.items():
            for name in names + ["cpu"]:
                base = statistics.median(samples[(k, name, "fastc", threads[0])])
                for t in threads:
                    cells = []
                    for v in VARIANTS:
                        xs = samples[(k, name, v, t)]
                        lo, hi = interval(xs, rng)
                        cells.append(f"{statistics.median(xs):8.1f} [{lo:.1f},{hi:.1f}]")
                    f = statistics.median(samples[(k, name, "fastc", t)])
                    o = statistics.median(samples[(k, name, "omp", t)])
                    label = f"{k}.{name}" if name != "cpu" else f"{k} cpu(all)"
                    print(f"{label:<16}{t:>8}{cells[0]:>24}{cells[1]:>24}{cells[2]:>24}{f / o:>11.2f}{base / f:>9.2f}")
        drift = abs(ctl1 - ctl0) / ctl0
        busy = max(load0, load1) > 0.5 * cpus
        if busy or drift > 0.10:
            why = []
            if busy:
                why.append(f"load average above {0.5 * cpus:.1f}")
            if drift > 0.10:
                why.append(f"control drifted {drift:.0%}")
            print("# result: INCONCLUSIVE (" + "; ".join(why) + ")")
        else:
            print("# result: measured (no target is checked here; compare with ADR 0117's slice table)")
    finally:
        shutil.rmtree(out, ignore_errors=True)


if __name__ == "__main__":
    main()
