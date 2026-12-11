#!/usr/bin/env python3
"""Matched single-thread dot workloads; amortized process timings, not isolated kernels."""
import argparse
import hashlib
import json
import os
import pathlib
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from fractions import Fraction

def measure(command, expected, samples):
    times = []
    for i in range(samples + 1):
        start = time.perf_counter_ns()
        output = subprocess.check_output(command, text=True, timeout=120)
        elapsed = time.perf_counter_ns() - start
        if Fraction(output.strip()) != expected:
            raise AssertionError(f"{command[0]}: {output.strip()} != {expected}")
        if i:
            times.append(elapsed)
    return {"samples_ns": times, "median_ns": statistics.median(times)}

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--fastc", default="target/release/fastc")
    p.add_argument("--samples", type=int, default=5)
    p.add_argument("--repeats", type=int, default=2000)
    args = p.parse_args()
    if not 1 <= args.samples <= 30 or not 1 <= args.repeats <= 10000:
        p.error("samples 1..30; repeats 1..10000")
    compiler = pathlib.Path(args.fastc).resolve(strict=True)
    cc = shutil.which(os.environ.get("CC", "cc"))
    report = {"schema": 1, "platform": platform.platform(),
              "cpu": platform.processor(), "python": sys.version,
              "revision": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
              "compiler_sha256": hashlib.sha256(compiler.read_bytes()).hexdigest(),
              "cc": subprocess.check_output([cc, "--version"], text=True).splitlines()[0] if cc else None,
              "timing": "process startup, initialization, repeated dot and output",
              "threads": 1, "repeats": args.repeats, "cases": []}
    with tempfile.TemporaryDirectory(prefix="fastc-throughput-") as tmp:
        root = pathlib.Path(tmp)
        for n in (127, 1024, 4093):
            a = [((i % 17) - 8) / 8 for i in range(n)]
            b = [((i % 11) - 5) / 4 for i in range(n)]
            # Shift the right operand each iteration to prevent invariant dot hoisting.
            # Compute only distinct shifts actually used; exact integer numerator.
            numerators = [sum(int(a[i]*8)*int(b[(i+r)%n]*4) for i in range(n))
                          for r in range(min(n, args.repeats))]
            expected = Fraction(sum(numerators[r % n] for r in range(args.repeats)), 32)
            av = ", ".join(map(str, a))
            bv = ", ".join(map(str, b))
            fc = root / "dot.fc"
            fc.write_text(f"""fn main() {{
    a = [{av}]
    b = [{bv}]
    mut total = 0.0
    for r in 0..{args.repeats} {{
        for i in 0..{n} {{
            total += a[i] * b[(i + r) % {n}]
        }}
    }}
    print(total)
}}
""", encoding="utf-8")
            exe = root / "fastc-dot"
            subprocess.run([str(compiler), "build", str(fc), "-o", str(exe)], check=True, timeout=120, stdout=subprocess.PIPE)
            py = root / "dot.py"
            py.write_text(f"a=[{av}]\nb=[{bv}]\ntotal=0.0\nfor r in range({args.repeats}):\n    for i in range({n}):\n        total += a[i]*b[(i+r)%{n}]\nprint(total)\n", encoding="utf-8")
            case = {"elements": n, "multiply_adds": n*args.repeats,
                    "expected": str(expected), "fastc": measure([str(exe)], expected, args.samples),
                    "cpython": measure([sys.executable, str(py)], expected, args.samples)}
            if cc:
                c = root / "dot.c"
                c.write_text(f"""#include <stdio.h>
int main(void) {{
    double a[] = {{{av}}}, b[] = {{{bv}}};
    double total = 0;
    for (int r=0; r<{args.repeats}; ++r)
        for (int i=0; i<{n}; ++i)
            total += a[i]*b[(i+r)%{n}];
    printf("%.17g\\n", total);
    return 0;
}}
""", encoding="utf-8")
                native = root / "c-dot"
                flags = ["-O3", "-ffp-contract=off", "-fno-fast-math"]
                subprocess.run([cc, *flags, str(c), "-o", str(native)], check=True, timeout=120)
                case["c"] = measure([str(native)], expected, args.samples)
                case["c"]["flags"] = flags
            else:
                case["c"] = {"status": "unavailable"}
            report["cases"].append(case)
    print(json.dumps(report, indent=2))

if __name__ == "__main__":
    main()
