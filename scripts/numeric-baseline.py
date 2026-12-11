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

def affine_fixture(n):
    a = [Fraction((i % 17) - 8, 8) for i in range(n)]
    b = [Fraction((i % 11) - 5, 4) for i in range(n)]
    bias = Fraction(1, 8)
    expected = sum((max(Fraction(), x * y + bias)
                    for x, y in zip(a, b)), Fraction())
    source = (
        "fn main() {\n"
        "    a = [" + ", ".join(str(float(x)) for x in a) + "]\n"
        "    b = [" + ", ".join(str(float(x)) for x in b) + "]\n"
        "    mut total = 0.0\n"
        f"    for i in 0..{n} {{\n"
        "        z = a[i] * b[i] + 0.125\n"
        "        if z > 0.0 {\n"
        "            total += z\n"
        "        }\n"
        "    }\n"
        "    print(total)\n"
        "}\n"
    )
    return source, expected

def gemm_fixture(m, k, n):
    a = [Fraction((i % 13) - 6, 8) for i in range(m * k)]
    b = [Fraction((i % 7) - 3, 4) for i in range(k * n)]
    expected = [sum((a[i*k+t] * b[t*n+j] for t in range(k)), Fraction())
                for i in range(m) for j in range(n)]
    source = (
        "fn main() {\n"
        "    a = [" + ", ".join(str(float(x)) for x in a) + "]\n"
        "    b = [" + ", ".join(str(float(x)) for x in b) + "]\n"
        f"    for i in 0..{m} {{\n"
        f"        for j in 0..{n} {{\n"
        "            mut total = 0.0\n"
        f"            for t in 0..{k} {{\n"
        f"                total += a[i * {k} + t] * b[t * {n} + j]\n"
        "            }\n"
        "            print(total)\n"
        "        }\n"
        "    }\n"
        "}\n"
    )
    return source, expected

def edge_fixture():
    # Exact binary fractions, cancellation, and rounding boundaries.
    # Avoid nonfinite output until its public formatting contract is audited.
    source = """fn main() {
    print(0.0 - 0.0)
    print(0.125 + 0.375)
    print(1.0 / 8.0)
    print(1024.0 * 0.125)
    print((1024.0 + 0.125) - 1024.0)
    print(2.5.round())
    print((-2.5).round())
    print((-2.5).floor())
    print((-2.5).ceil())
    print((-2.5).trunc())
}
"""
    return source, [Fraction(x) for x in
                    ("0", "1/2", "1/8", "128", "1/8", "3", "-3", "-3", "-2", "-2")]

def ieee_fixture():
    # Use numeric flags rather than relying on nonfinite formatting.
    source = """fn zero() -> float = 0.0

fn main() {
    z = zero()
    pos = 1.0 / z
    neg = -1.0 / z
    nan = z / z
    print(if pos > 1.0 then 1 else 0)
    print(if neg < -1.0 then 1 else 0)
    print(if nan != nan then 1 else 0)
    print(if nan == nan then 1 else 0)
    print(if 1.0 / (-z) == neg then 1 else 0)
    print(if pos + neg != pos + neg then 1 else 0)
    print(if z * pos != z * pos then 1 else 0)
    print(if (9007199254740992.0 + 1.0) == 9007199254740992.0 then 1 else 0)
    print(if (9007199254740992.0 + 2.0) > 9007199254740992.0 then 1 else 0)
}
"""
    return source, [Fraction(x) for x in (1, 1, 1, 0, 1, 1, 1, 1, 1)]

def underflow_fixture():
    source = """fn main() {
    mut x = 1.0
    for _ in 0..1022 do x = x / 2.0
    print(if x > 0.0 then 1 else 0)
    for _ in 0..52 do x = x / 2.0
    print(if x > 0.0 then 1 else 0)
    print(if x / 2.0 == 0.0 then 1 else 0)
    print(if 1.0 / (-x / 2.0) == -1.0 / 0.0 then 1 else 0)
}
"""
    return source, [Fraction(1)] * 4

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
        cases = [(name, [n], factory(n))
                 for name, factory in (("dot", fixture), ("affine_relu", affine_fixture))
                 for n in (1, 7, 31, 128, 257, 1024)]
        cases += [("gemm", list(shape), gemm_fixture(*shape))
                  for shape in ((1, 1, 1), (2, 3, 4), (7, 5, 3), (16, 17, 8))]
        cases.append(("scalar_edges", [], edge_fixture()))
        cases.append(("ieee_edges", [], ieee_fixture()))
        cases.append(("underflow", [], underflow_fixture()))
        for name, shape, (source, expected) in cases:
            expected = expected if isinstance(expected, list) else [expected]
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
                actual = [Fraction(line) for line in output.splitlines()]
                if actual != expected:
                    raise AssertionError(f"{name} {shape}: {actual} != {expected}")
                if i:
                    samples.append(elapsed)
            report["workloads"].append({
                "name": name, "shape": shape, "expected": [str(x) for x in expected],
                "compile_ns": compile_ns, "samples_ns": samples,
                "median_ns": statistics.median(samples)})
    print(json.dumps(report, indent=2))

if __name__ == "__main__":
    run()
