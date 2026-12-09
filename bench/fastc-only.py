#!/usr/bin/env python3
"""Measure automatic vs canonical Fastc, without compiling other languages."""
import hashlib
import json
import os
import pathlib
import platform
import statistics
import subprocess
import time

root = pathlib.Path(__file__).resolve().parents[1]
os.chdir(root)
def run(args, **kwargs):
    return subprocess.check_output(args, **kwargs)
def timed(args, **kwargs):
    start = time.perf_counter_ns()
    output = run(args, **kwargs)
    return (time.perf_counter_ns() - start) / 1e6, output

runs = int(os.environ.get("BENCH_RUNS", "30"))
if not 1 <= runs <= 999:
    raise SystemExit("BENCH_RUNS must be 1..999")
revision = run(["git", "rev-parse", "HEAD"]).decode().strip()
kernels = os.environ.get("KERNELS", "fib loop sieve errors k1_dot k2_mandelbrot k3_basel k4_allpairs k5_montecarlo k7_wordcount k9_matmul_naive").split()
env = {k: v for k, v in os.environ.items() if not k.startswith("FASTC_")}
subprocess.run(["cargo", "build", "--release", "--quiet"], check=True, env=env)
compiler = root / "target/release/fastc"
out = root / "target/fastc-only" / revision / str(time.time_ns())
out.mkdir(parents=True)
report = {"revision": revision, "dirty": run(["git", "status", "--porcelain"]).decode(),
          "platform": platform.platform(), "cpu": platform.processor(),
          "cc": run([env.get("CC", "cc"), "--version"]).decode(),
          "rustc": run(["rustc", "-Vv"]).decode(), "runs": runs, "kernels": {}}
if pathlib.Path("/proc/cpuinfo").exists():
    (out / "cpuinfo.txt").write_text(pathlib.Path("/proc/cpuinfo").read_text())
for k in kernels:
    if not k.isidentifier():
        raise SystemExit("invalid kernel name")
    src = root / "bench" / (k + ".fc")
    data = {"source_sha256": hashlib.sha256(src.read_bytes()).hexdigest(), "profiles": {}}
    outputs = {}
    binaries = {}
    for profile in ("auto", "canonical"):
        binary = out / (k + "-" + profile)
        build_env = dict(env, FASTC_OPT_PROFILE=profile, FASTC_CACHE=str(out / "cache"))
        args = [str(compiler), "build", str(src), "-o", str(binary)]
        build_ms, _ = timed(args, env=build_env)
        warm_ms, _ = timed(args, env=build_env)
        outputs[profile] = run([str(binary)], cwd=root / "bench", env=env)
        binaries[profile] = binary
        data["profiles"][profile] = {"first_build_ms": build_ms, "warm_build_ms": warm_ms,
                                      "binary_bytes": binary.stat().st_size, "samples_ms": []}
    if outputs["auto"] != outputs["canonical"]:
        raise SystemExit("output mismatch: " + k)
    data["output_sha256"] = hashlib.sha256(outputs["auto"]).hexdigest()
    for i in range(runs):
        for profile in (("auto", "canonical") if i % 2 == 0 else ("canonical", "auto")):
            ms, result = timed([str(binaries[profile])], cwd=root / "bench", env=env)
            if result != outputs[profile]:
                raise SystemExit("unstable output: " + k)
            data["profiles"][profile]["samples_ms"].append(ms)
    for p in data["profiles"].values():
        s = sorted(p["samples_ms"])
        p.update(median_ms=statistics.median(s), min_ms=s[0], max_ms=s[-1],
                 p95_ms=s[(95 * len(s) + 99) // 100 - 1])
    a, c = (data["profiles"][p]["median_ms"] for p in ("auto", "canonical"))
    report["kernels"][k] = data
    (out / "results.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"{k:20} auto {a:10.3f} ms canonical {c:10.3f} ms speedup {c/a:.3f}x", flush=True)
print(out / "results.json")
