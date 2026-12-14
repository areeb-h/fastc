#!/usr/bin/env python3
"""std.json against serde_json (Rust) and encoding/json (Go): see README.md.

Builds the three programs, checks that their encodings of the same orders
are byte-identical, then times each mode (`gen`, `encode`, `decode`) --runs
times per program and writes results.md. Per-operation times subtract the
`gen` run (building the orders) and, for decoding, one encoding; they are
medians of wall-clock time on an otherwise idle machine.

A second fastc build with FC_RESOURCE_METRICS counts, per operation,
allocations, bytes allocated, retains, releases and copy-on-write clones.
With --instructions, each program also runs once under callgrind at a
smaller size, for instructions per operation (where `perf` is missing).

Usage: python3 bench/json/run.py [--runs N] [--n ORDERS] [--repeat R] [--instructions]
"""
import argparse
import importlib.util
import platform
import statistics
import subprocess
import tempfile
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

spec = importlib.util.spec_from_file_location("resources", ROOT / "bench" / "resources.py")
resources = importlib.util.module_from_spec(spec)
spec.loader.exec_module(resources)


def sh(*cmd, cwd=None):
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


def build(out):
    sh("cargo", "build", "-q", "--release", "-p", "fastc", cwd=ROOT)
    metered_cc = out / "metered-cc"
    metered_cc.write_text('#!/bin/sh\nexec cc -DFC_RESOURCE_METRICS "$@"\n')
    metered_cc.chmod(0o755)
    for name, extra in (("fastc", {}), ("fastc-metered", {"CC": str(metered_cc), "FASTC_CACHE": str(out / "cache-metered")})):
        env = dict(resources.clean_env(), **extra)
        done = subprocess.run([str(ROOT / "target/release/fastc"), "build", str(HERE / "orders.fc"), "-o", str(out / name)],
                              env=env, capture_output=True, text=True)
        if done.returncode != 0:
            raise SystemExit(done.stderr)
    sh("cargo", "build", "-q", "--release", cwd=HERE / "rust")
    (out / "rust").write_bytes((HERE / "rust/target/release/json-bench").read_bytes())
    (out / "rust").chmod(0o755)
    sh("go", "build", "-o", str(out / "go"), ".", cwd=HERE / "go")
    measure = out / "measure"
    (out / "measure.c").write_text(resources.MEASURE_C)
    sh("cc", "-O2", "-o", str(measure), str(out / "measure.c"))
    return measure


def run(measure, program, mode, n, repeat):
    """(stdout, wall seconds, user seconds, peak RSS KiB) of one run."""
    env = {"BENCH_MODE": mode, "BENCH_N": str(n), "BENCH_REPEAT": str(repeat), "PATH": "/usr/bin:/bin"}
    with tempfile.NamedTemporaryFile() as usage:
        done = subprocess.run([str(measure), usage.name, str(program)], env=env, capture_output=True)
        if done.returncode != 0:
            raise SystemExit(f"{program} {mode} failed: {done.stderr.decode()}")
        f = Path(usage.name).read_text().split()
    return done.stdout, int(f[0]) / 1e9, float(f[1]), int(f[3])


def metered(program, mode, n, repeat):
    """The runtime's counters for one run of the metered build."""
    env = {"BENCH_MODE": mode, "BENCH_N": str(n), "BENCH_REPEAT": str(repeat), "PATH": "/usr/bin:/bin"}
    done = subprocess.run([str(program)], env=env, capture_output=True, text=True, check=True)
    return resources.counts(done.stderr, f"{program} {mode}")


def instructions(program, mode, n, repeat):
    """Instructions callgrind counts for one run."""
    env = {"BENCH_MODE": mode, "BENCH_N": str(n), "BENCH_REPEAT": str(repeat), "PATH": "/usr/bin:/bin"}
    with tempfile.NamedTemporaryFile() as f:
        done = subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={f.name}", str(program)],
                              env=env, capture_output=True, text=True)
        if done.returncode != 0:
            return None  # Valgrind can't run Go's runtime, for one.
        for line in Path(f.name).read_text().splitlines():
            if line.startswith("summary:") or line.startswith("totals:"):
                return int(line.split()[1])
    raise SystemExit("callgrind wrote no totals")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--n", type=int, default=20000)
    ap.add_argument("--repeat", type=int, default=10)
    ap.add_argument("--instructions", action="store_true")
    args = ap.parse_args()
    out = Path(tempfile.mkdtemp(prefix="fastc-json-bench-"))
    measure = build(out)
    names = ["fastc", "rust", "go"]
    dumps = {p: run(measure, out / p, "dump", args.n, 1)[0] for p in names}
    if len(set(dumps.values())) != 1:
        raise SystemExit("the encodings differ: " + ", ".join(f"{p} {len(d)} bytes" for p, d in dumps.items()))
    size = len(dumps["fastc"]) - 1
    rows = {}
    for p in names:
        stats = {}
        for mode in ("gen", "encode", "decode"):
            samples = [run(measure, out / p, mode, args.n, args.repeat) for _ in range(args.runs)]
            if len({s[0] for s in samples}) != 1:
                raise SystemExit(f"{p} {mode} printed different results")
            stats[mode] = (samples[0][0].decode().strip(), statistics.median(s[1] for s in samples),
                           max(s[3] for s in samples), [s[1] for s in samples])
        rows[p] = stats
    answers = {mode: {rows[p][mode][0] for p in names} for mode in ("gen", "encode", "decode")}
    for mode, seen in answers.items():
        if len(seen) != 1:
            raise SystemExit(f"{mode}: the programs disagree: {seen}")

    def per_op(p):
        gen, enc, dec = (rows[p][m][1] for m in ("gen", "encode", "decode"))
        encode = (enc - gen) / args.repeat
        decode = (dec - gen - encode) / args.repeat
        return encode, decode

    lines = [
        "# std.json benchmark results",
        "",
        f"Generated by `bench/json/run.py` on {datetime.now(timezone.utc):%Y-%m-%d}. Do not edit by hand.",
        "",
        f"- Machine: {resources.os.cpu_count()} CPUs, {platform.platform()}",
        f"- Workload: {args.n} orders, {size} bytes of JSON; each mode repeats {args.repeat} times; median of {args.runs} runs",
        f"- fastc {sh('git', 'rev-parse', '--short', 'HEAD', cwd=ROOT)} (plus working tree), {sh('rustc', '--version')} with serde_json"
        f" {sh('cargo', 'pkgid', '-p', 'serde_json', cwd=HERE / 'rust').split('@')[-1]}, {sh('go', 'version')}",
        "- The three encodings were checked byte-identical before timing.",
        "",
        "| Program | encode ms | encode MB/s | decode ms | decode MB/s | peak RSS, decode run (MiB) | runs (s): gen / encode / decode |",
        "|---|---:|---:|---:|---:|---:|---|",
    ]
    for p in names:
        e, d = per_op(p)
        spread = " / ".join(f"{min(rows[p][m][3]):.3f}-{max(rows[p][m][3]):.3f}" for m in ("gen", "encode", "decode"))
        lines.append(f"| {p} | {e * 1000:.2f} | {size / e / 1e6:.0f} | {d * 1000:.2f} | {size / d / 1e6:.0f} | "
                     f"{rows[p]['decode'][2] / 1024:.1f} | {spread} |")
    # The metered build: counters per operation, the same subtraction.
    c = {m: metered(out / "fastc-metered", m, args.n, args.repeat) for m in ("gen", "encode", "decode")}
    one = metered(out / "fastc-metered", "encode", args.n, 1)
    lines += ["", f"fastc's runtime counters per operation (FC_RESOURCE_METRICS build, {args.n} orders):", "",
              "| Operation | allocations | bytes allocated | peak live bytes, whole run | retains | releases | array/map clones |",
              "|---|---:|---:|---:|---:|---:|---:|"]
    for op, run_, base in (("encode", c["encode"], [c["gen"]]), ("decode", c["decode"], [c["gen"], one, c["gen"]])):
        def per(k):
            # decode: (decode run - gen - (one encode run - gen)) / repeat
            v = run_[k] - base[0][k] - (base[1][k] - base[2][k] if len(base) > 1 else 0)
            return v / args.repeat
        lines.append(f"| {op} | {per('allocations'):,.0f} | {per('bytes_allocated'):,.0f} | {run_['peak_live_bytes']:,} | "
                     f"{per('retains'):,.0f} | {per('releases'):,.0f} | {per('array_clones') + per('map_clones'):,.0f} |")
    if args.instructions:
        small = max(args.n // 10, 1)
        lines += ["", f"Instructions per operation (callgrind, {small} orders, 2 repetitions minus 1):", "",
                  "| Program | encode | decode |", "|---|---:|---:|"]
        for p in names:
            ir = {m: {r: instructions(out / p, m, small, r) for r in (1, 2)} for m in ("encode", "decode")}
            cell = lambda m: "unavailable" if None in ir[m].values() else f"{ir[m][2] - ir[m][1]:,}"
            lines.append(f"| {p} | {cell('encode')} | {cell('decode')} |")
    (HERE / "results.md").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
