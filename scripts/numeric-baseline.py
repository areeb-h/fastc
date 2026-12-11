#!/usr/bin/env python3
"""Independent exact dyadic oracle; process-level timings, not kernel timings."""
import argparse
import json
import pathlib
import platform
import statistics
import subprocess
import tempfile
import time
from fractions import Fraction

def fixture(n):
    a = [Fraction((i % 17) - 8, 8) for i in range(n)]
    b = [Fraction((i % 11) - 5, 4) for i in range(n)]
    expected = sum((x * y for x, y in zip(a, b)), Fraction())
    def literal(x):
        return str(float(x))
    source = (
        "fn main() {\n"
        "    a = [" + ", ".join(map(literal, a)) + "]\n"
        "    b = [" + ", ".join(map(literal, b)) + "]\n"
        "    mut total = 0.0\n"
        f"    for i in 0..{n} {{\n"
        "        total += a[i] * b[i]\n"
        "    }\n"
        "    print(total)\n"
        "}\n"
    )
    return source, expected

def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fastc", default="target/release/fastc")
    parser.add_argument("--samples", type=int, default=7)
    args = parser.parse_args()
    if not 1 <= args.samples <= 100:
        parser.error("samples must be in 1..100")
    compiler = str(pathlib.Path(args.fastc).resolve(strict=True))
    report = {"schema": 1, "platform": platform.platform(),
              "machine": platform.machine(), "compiler": compiler,
              "timing": "process startup plus execution and stdout",
              "revision": subprocess.check_output(
                  ["git", "rev-parse", "HEAD"], text=True).strip(),
              "workloads": []}
    with tempfile.TemporaryDirectory(prefix="fastc-numeric-") as tmp:
        root = pathlib.Path(tmp)
        for n in (1, 7, 31, 128, 257, 1024):
            source, expected = fixture(n)
            path = root / "dot.fc"
            exe = root / ("dot.exe" if platform.system() == "Windows" else "dot")
            path.write_text(source, encoding="utf-8")
            start = time.perf_counter_ns()
            subprocess.run([compiler, "build", str(path), "-o", str(exe)],
                           check=True, timeout=120, stdout=subprocess.PIPE)
            compile_ns = time.perf_counter_ns() - start
            samples = []
            for i in range(args.samples + 1):
                start = time.perf_counter_ns()
                output = subprocess.check_output([str(exe)], text=True, timeout=30)
                elapsed = time.perf_counter_ns() - start
                actual = Fraction(output.strip())
                if actual != expected:
                    raise AssertionError(f"dot {n}: {actual} != {expected}")
                if i:
                    samples.append(elapsed)
            report["workloads"].append({
                "name": "dot", "elements": n, "expected": str(expected),
                "compile_ns": compile_ns, "samples_ns": samples,
                "median_ns": statistics.median(samples)})
    print(json.dumps(report, indent=2))

if __name__ == "__main__":
    run()
