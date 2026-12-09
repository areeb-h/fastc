#!/usr/bin/env python3
"""Measure end-to-end module runs with isolated caches; no speed claims."""
import os
import pathlib
import statistics
import subprocess
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]
subprocess.run(["cargo", "build", "--release", "-p", "fastc", "--no-default-features"], cwd=ROOT, check=True)
fastc = ROOT / "target/release/fastc"
with tempfile.TemporaryDirectory(prefix="fastc-module-bench-") as tmp:
    root = pathlib.Path(tmp)
    main = root / "main.fc"
    dep = root / "math.fc"
    main.write_text('import math\nfn main() { print(math.value()) }\n')
    dep.write_text('export fn value() -> int = 42\n')
    env = dict(os.environ, FASTC_CACHE=str(root / "cache"))
    def run(expected):
        start = time.perf_counter_ns()
        result = subprocess.run([str(fastc), "run", str(main)], env=env, capture_output=True, check=True)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        assert result.stdout.strip() == str(expected).encode(), result.stdout
        return elapsed
    cold = run(42)
    warm = [run(42) for _ in range(30)]
    dep.write_text('export fn value() -> int = 43\n')
    edited = run(43)
    warm_edited = [run(43) for _ in range(30)]
    print(f"cold: {cold:.3f} ms; warm median: {statistics.median(warm):.3f} ms")
    print(f"edited: {edited:.3f} ms; edited warm median: {statistics.median(warm_edited):.3f} ms")
    print("warm samples (ms):", warm)
    print("edited warm samples (ms):", warm_edited)
